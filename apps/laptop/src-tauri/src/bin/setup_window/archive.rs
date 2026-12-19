//! Classic ZIP, stored entries only. Fixed ASCII names, sizes and CRC known
//! before each write. At most 20 pairs and 20 separate host reports.
use super::{LIMIT, Store, hex, random_id, timestamp};
use std::{
    fs,
    io::{Seek, Write},
    path::Path,
};
use stream_io_native_session::Result;

struct Archive {
    file: fs::File,
    directory: Vec<u8>,
    count: u16,
}

impl Archive {
    fn add(&mut self, name: &str, data: &[u8]) -> Result<()> {
        let offset = u32::try_from(self.file.stream_position()?)?;
        let size = u32::try_from(data.len())?;
        let mut common = Vec::new();
        // Version needed, flags, store, midnight on 1980-01-01.
        for value in [20u16, 0, 0, 0, 33] {
            common.extend(value.to_le_bytes());
        }
        for value in [crc32fast::hash(data), size, size] {
            common.extend(value.to_le_bytes());
        }
        common.extend(u16::try_from(name.len())?.to_le_bytes());
        common.extend(0u16.to_le_bytes());
        self.file.write_all(b"PK\x03\x04")?;
        self.file.write_all(&common)?;
        self.file.write_all(name.as_bytes())?;
        self.file.write_all(data)?;
        self.directory.extend(b"PK\x01\x02");
        self.directory.extend(20u16.to_le_bytes());
        self.directory.extend(common);
        self.directory.extend([0; 10]);
        self.directory.extend(offset.to_le_bytes());
        self.directory.extend(name.as_bytes());
        self.count += 1;
        Ok(())
    }

    fn finish(mut self) -> Result<()> {
        let offset = u32::try_from(self.file.stream_position()?)?;
        self.file.write_all(&self.directory)?;
        self.file.write_all(b"PK\x05\x06\0\0\0\0")?;
        for n in [self.count, self.count] {
            self.file.write_all(&n.to_le_bytes())?;
        }
        self.file
            .write_all(&u32::try_from(self.directory.len())?.to_le_bytes())?;
        self.file.write_all(&offset.to_le_bytes())?;
        self.file.write_all(&[0, 0])?;
        self.file.sync_all()?;
        Ok(())
    }
}

fn write(store: &Store, mut zip: Archive) -> Result<(usize, usize, usize)> {
    let mut incidents = String::from(
        "run,role,operation,cause,os_error,operation_us,helper_exit,last_sent,last_ack,last_received,last_reply,tcp_rtt_us,tcp_retransmitted_bytes,encoder_category,encoder_stage\n",
    );
    let ids = store.recent(false)?;
    let total = ids.len().min(LIMIT);
    let mut paired = 0;
    let mut index = String::from(
        "run,laptop_unix_ms,height,fps,mbps,seconds,laptop,host,observed_laptop,retained_laptop,observed_host,retained_host\n",
    );
    for id in ids.into_iter().take(LIMIT) {
        if write_pair(store, &mut zip, id, &mut incidents, &mut index)? {
            paired += 1;
        }
    }
    let separate = write_host_only(store, &mut zip, &mut incidents)?;
    zip.add("interruptions.csv", incidents.as_bytes())?;
    zip.add("runs.csv", index.as_bytes())?;
    zip.add("README.md", include_bytes!("report-format.md"))?;
    zip.finish()?;
    Ok((total, paired, separate))
}

fn write_host_only(store: &Store, zip: &mut Archive, incidents: &mut String) -> Result<usize> {
    let mut separate = 0;
    for id in store.extras()?.into_iter().take(LIMIT) {
        let report = store.read(id, true)?.ok_or("missing host report")?;
        incident_row(incidents, &report)?;
        zip.add(
            &format!("host-only/{}/host.json", hex(id)),
            &serde_json::to_vec(&report)?,
        )?;
        separate += 1;
    }
    Ok(separate)
}

fn write_pair(
    store: &Store,
    zip: &mut Archive,
    id: super::Id,
    incidents: &mut String,
    index: &mut String,
) -> Result<bool> {
    let laptop = store.read(id, false)?.ok_or("missing laptop record")?;
    let host = store.read(id, true)?;
    let name = hex(id);
    incident_row(incidents, &laptop)?;
    zip.add(
        &format!("{name}/laptop.json"),
        &serde_json::to_vec(&laptop)?,
    )?;
    let paired = host.is_some();
    let mut status = if laptop.paired {
        "missing"
    } else {
        "unmatched"
    };
    let mut observations = String::from(",");
    if let Some(report) = &host {
        write_paired_host(zip, incidents, &name, &laptop, report)?;
        status = &report.outcome;
        observations = format!("{},{}", report.observed, report.events.len());
    }
    index.push_str(&format!(
        "{name},{},{},{},{},{},{},{status},{},{},{observations}\n",
        laptop.recorded_unix_ms,
        laptop.height,
        laptop.fps,
        laptop.mbps,
        laptop.seconds,
        laptop.outcome,
        laptop.observed,
        laptop.events.len()
    ));
    Ok(paired)
}

fn write_paired_host(
    zip: &mut Archive,
    incidents: &mut String,
    name: &str,
    laptop: &super::Report,
    report: &super::Report,
) -> Result<()> {
    incident_row(incidents, report)?;
    if !laptop.paired || !report.paired || report.settings() != laptop.settings() {
        return Err("mismatched pair".into());
    }
    zip.add(&format!("{name}/host.json"), &serde_json::to_vec(report)?)
}

fn incident_row(csv: &mut String, report: &super::Report) -> Result<()> {
    let Some(incident) = report.incident else {
        return Ok(());
    };
    let role = if report.host { "host" } else { "laptop" };
    csv.push_str(&format!("{},{role}", hex(report.run)));
    let values = serde_json::to_value(incident)?;
    for field in [
        "operation",
        "cause",
        "os_error",
        "operation_us",
        "helper_exit",
        "last_sent",
        "last_ack",
        "last_received",
        "last_reply",
        "tcp_rtt_us",
        "tcp_retransmitted_bytes",
        "encoder_category",
        "encoder_stage",
    ] {
        csv.push(',');
        match &values[field] {
            serde_json::Value::String(s) => csv.push_str(s),
            serde_json::Value::Number(n) => csv.push_str(&n.to_string()),
            serde_json::Value::Null => (),
            _ => return Err("invalid incident field".into()),
        }
    }
    csv.push('\n');
    Ok(())
}

pub(super) fn export(store: &Store, root: &Path) -> Result<super::Export> {
    if store.recent(false)?.is_empty() && store.recent(true)?.is_empty() {
        return Ok((0, 0, 0, 0));
    }
    let stamp = timestamp()?;
    let tmp = root.join(format!("{}.tmp", hex(random_id()?)));
    let dest = root.join(format!("Stream-IO-{stamp}.zip"));
    if dest.try_exists()? {
        return Err("duplicate export".into());
    }
    let file = fs::File::create_new(&tmp)?;
    let result = write(
        store,
        Archive {
            file,
            directory: Vec::new(),
            count: 0,
        },
    )
    .and_then(|(total, paired, separate)| {
        fs::rename(&tmp, dest)?;
        Ok((total, paired, stamp, separate))
    });
    if result.is_err() {
        let _ = fs::remove_file(tmp);
    }
    result
}
