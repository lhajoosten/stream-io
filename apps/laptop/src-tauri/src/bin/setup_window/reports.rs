//! Numeric diagnostics only. A peer can request retained IDs but never paths.
use super::{Counts, DesktopReply, History, Role};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::{Read, Write},
    path::PathBuf,
    time::SystemTime,
};
use stream_io_native_session::{
    Result,
    live::{
        DesktopTrace,
        collection::{Id, LIMIT, MAX_BYTES, Pair, Reports, random_id},
    },
};

#[path = "archive.rs"]
mod archive;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Report {
    version: u8,
    run: Id,
    paired: bool,
    host: bool,
    recorded_unix_ms: u64,
    height: u32,
    fps: u32,
    mbps: u32,
    seconds: u32,
    outcome: String,
    detail: Option<String>,
    streaming: Option<bool>,
    counts: Option<Counts>,
    observed: u32,
    summary: (u32, u64, u32, u32, u32, u32, u32),
    capture_gap: super::metrics::Stage,
    paint_span_us: Option<u64>,
    maxima: Vec<(u8, u32, u32, u32)>,
    events: Vec<(u8, u32, u32, u32)>,
}

impl Report {
    fn parse(bytes: &[u8], id: Id, host: bool) -> Result<Self> {
        if bytes.len() > MAX_BYTES {
            return Err("oversized diagnostics".into());
        }
        let r: Self = serde_json::from_slice(bytes)?;
        let valid_status = matches!(
            r.outcome.as_str(),
            "complete" | "failed" | "timeout" | "cancelled" | "viewer" | "cleanup" | "unavailable"
        );
        let valid_detail = r.detail.as_deref().is_none_or(|d| {
            matches!(
                d,
                "approval"
                    | "setup"
                    | "connection"
                    | "encode"
                    | "transfer"
                    | "decode"
                    | "completion"
                    | "save"
                    | "host_discovery_port_in_use"
                    | "exit_error"
                    | "exit_usage"
                    | "exit_unsupported"
                    | "exit_mismatch"
                    | "exit_other"
                    | "interrupted"
                    | "inactivity"
                    | "total"
                    | "socket"
            )
        });
        if r.version != 1
            || r.run != id
            || r.host != host
            || !valid_status
            || !valid_detail
            || (r.outcome == "complete") != r.counts.is_some()
            || !matches!(
                (r.height, r.fps),
                (1080 | 1440, 60) | (1440 | 1600 | 1800, 120)
            )
            || !matches!(r.mbps, 8 | 60 | 120 | 240)
            || !matches!(r.seconds, 15 | 3900)
            || r.events.len() != (r.observed as usize).min(32768)
            || r.maxima.len() > 21
            || r.events.iter().chain(&r.maxima).any(|&(code, tick, _, _)| {
                tick > r.seconds * r.fps
                    || !(if host {
                        matches!(code,1..=4|11|12|16..=18|20)
                    } else {
                        matches!(code,5..=10|13..=15|19|21)
                    })
            })
        {
            return Err("invalid diagnostic record".into());
        }
        Ok(r)
    }

    fn settings(&self) -> (u32, u32, u32, u32) {
        (self.height, self.fps, self.mbps, self.seconds)
    }
}

fn hex(id: Id) -> String {
    id.iter().map(|b| format!("{b:02x}")).collect()
}
fn timestamp() -> Result<u64> {
    Ok(SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)?
        .as_millis()
        .try_into()?)
}

struct Store(PathBuf);

impl Store {
    fn path(&self, id: Id, host: bool) -> PathBuf {
        let role = if host { "host" } else { "laptop" };
        self.0.join(format!("{}-{role}.json", hex(id)))
    }
    fn read(&self, id: Id, host: bool) -> Result<Option<Report>> {
        let path = self.path(id, host);
        if !path.try_exists()? {
            return Ok(None);
        }
        let meta = path.symlink_metadata()?;
        if !meta.is_file() || meta.len() > MAX_BYTES as u64 {
            return Err("invalid diagnostic file".into());
        }
        let mut bytes = Vec::new();
        fs::File::open(path)?
            .take(MAX_BYTES as u64 + 1)
            .read_to_end(&mut bytes)?;
        Ok(Some(Report::parse(&bytes, id, host)?))
    }
    fn save(&self, r: &Report) -> Result<()> {
        let path = self.path(r.run, r.host);
        let bytes = serde_json::to_vec(r)?;
        Report::parse(&bytes, r.run, r.host)?;
        let tmp = self.0.join(format!("{}.tmp", hex(random_id()?)));
        let mut out = fs::File::create_new(&tmp)?;
        let result = (|| {
            out.write_all(&bytes)?;
            out.sync_all()?;
            drop(out);
            fs::rename(&tmp, path)
        })();
        if result.is_err() {
            let _ = fs::remove_file(tmp);
        }
        Ok(result?)
    }
    fn recent(&self, host: bool) -> Result<Vec<Id>> {
        let suffix = if host { "-host.json" } else { "-laptop.json" };
        let mut ids = Vec::new();
        for entry in fs::read_dir(&self.0)? {
            let item = entry?;
            let name = item.file_name();
            let Some(raw) = name.to_str().and_then(|s| s.strip_suffix(suffix)) else {
                continue;
            };
            if raw.len() != 32
                || !raw.bytes().all(|b| b.is_ascii_hexdigit())
                || !item.file_type()?.is_file()
            {
                continue;
            }
            let mut id = [0; 16];
            for (i, b) in id.iter_mut().enumerate() {
                *b = u8::from_str_radix(&raw[2 * i..2 * i + 2], 16)?;
            }
            if hex(id) == raw {
                ids.push((item.metadata()?.modified()?, id));
            }
        }
        ids.sort_unstable_by(|a, b| b.cmp(a));
        Ok(ids.into_iter().map(|(_, id)| id).collect())
    }

    fn retain(&self, host: bool) -> Result<()> {
        for id in self.recent(host)?.into_iter().skip(LIMIT) {
            let partner = self.path(id, true);
            if !host && partner.try_exists()? {
                fs::remove_file(partner)?;
            }
            fs::remove_file(self.path(id, host))?;
        }
        Ok(())
    }
}

impl Reports for Store {
    fn missing(&self) -> Result<Vec<Id>> {
        let mut missing = Vec::new();
        for id in self.recent(false)?.into_iter().take(LIMIT) {
            if !self.path(id, true).try_exists()? && self.read(id, false)?.is_some_and(|r| r.paired)
            {
                missing.push(id);
            }
        }
        Ok(missing)
    }
    fn host_report(&self, id: Id) -> Result<Option<Vec<u8>>> {
        self.read(id, true)?
            .filter(|r| r.paired)
            .map(|r| serde_json::to_vec(&r))
            .transpose()
            .map_err(Into::into)
    }
    fn accept(&mut self, id: Id, bytes: &[u8]) -> Result<()> {
        let r = Report::parse(bytes, id, true)?;
        let viewer = self.read(id, false)?.ok_or("no matching viewer attempt")?;
        if !viewer.paired
            || !r.paired
            || viewer.settings() != r.settings()
            || self.path(id, true).try_exists()?
        {
            return Err("unmatched diagnostic report".into());
        }
        self.save(&r)
    }
}

pub(super) fn collect(
    pair: &Pair,
    role: Role,
    settings: (u32, u32, u32, u32),
    reply: &DesktopReply,
    history: &History,
    trace: &DesktopTrace,
    stopped: impl Fn() -> bool + Sync,
) -> Result<&'static str> {
    let id = pair.attempt(trace)?;
    let (height, fps, mbps, seconds) = settings;
    let (outcome, detail, streaming, counts) = match reply {
        DesktopReply::State(label) => (*label, None, None, None),
        DesktopReply::Failed(label, stage) => (*label, Some(stage.to_string()), None, None),
        DesktopReply::Encode(label, active, detail) => {
            (*label, Some(detail.to_string()), Some(*active), None)
        }
        DesktopReply::Complete(counts) => ("complete", None, None, Some(**counts)),
        DesktopReply::Listed(_) => return Err("no attempt".into()),
    };
    let run = match id {
        Some(id) => id,
        None => random_id()?,
    };
    let host = role == Role::Host;
    let mut store = Store(pair.directories()?.0);
    store.save(&Report {
        version: 1,
        run,
        paired: id.is_some(),
        host,
        recorded_unix_ms: timestamp()?,
        height,
        fps,
        mbps,
        seconds,
        outcome: outcome.to_owned(),
        detail,
        streaming,
        counts,
        observed: history.0,
        summary: history.1,
        capture_gap: history.3,
        paint_span_us: history.4,
        maxima: history.5.clone(),
        events: trace.events().collect(),
    })?;
    store.retain(host)?;
    if id.is_none() {
        return Ok("local");
    }
    if stopped() || outcome == "cleanup" || pair.sync(&mut store, stopped).is_err() {
        return Ok("pending");
    }
    if !host && !store.path(run, true).try_exists()? {
        return Ok("pending");
    }
    Ok(if host { "saved" } else { "paired" })
}

pub(crate) fn export() -> Result<(usize, usize, u64)> {
    static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _guard = LOCK.try_lock().map_err(|_| "export busy")?;
    let (cache, exports) = Pair::installed(Role::Laptop)?.directories()?;
    archive::export(&Store(cache), &exports)
}

#[cfg(test)]
#[path = "reports_tests.rs"]
mod tests;
