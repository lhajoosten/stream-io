use super::*;

// Handwritten v1 records keep the input independent of the current serializer.
const LAPTOP_V1: &[u8] = include_bytes!("fixtures/v1-laptop.json");
const HOST_V1: &[u8] = include_bytes!("fixtures/v1-host.json");
const RUN: &str = "000102030405060708090a0b0c0d0e0f";
const RUN_ID: Id = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15];

fn v1_store(lab: &Lab) -> Store {
    for (role, bytes) in [("host", HOST_V1), ("laptop", LAPTOP_V1)] {
        fs::write(lab.0.join(format!("{RUN}-{role}.json")), bytes).unwrap();
    }
    Store(lab.0.clone())
}

#[test]
fn v1_reports_reopen_with_and_without_incident_details() {
    use stream_io_native_session::live::{Cause, Operation};

    let lab = Lab::new();
    let store = v1_store(&lab);
    let laptop = store.read(RUN_ID, false).unwrap().unwrap();
    let host = store.read(RUN_ID, true).unwrap().unwrap();
    assert!(laptop.incident.is_none());
    let (seconds, pictures, skipped, paints, elapsed, bytes, longest, metrics) =
        laptop.counts.unwrap();
    assert_eq!(
        (seconds, pictures, skipped, paints),
        (15, 1790, 10, Some(1788))
    );
    assert_eq!((elapsed, bytes, longest), (15321, 112500000, 3));
    assert_eq!(
        metrics.0,
        (
            1785,
            Some(1783),
            Some((1790, 1200, 1500, 2000, 42)),
            Some(73)
        )
    );
    assert_eq!((metrics.10, metrics.11), (Some(1100), Some(2048)));
    assert!(host.counts.is_none());
    let incident = host.incident.unwrap();
    assert_eq!(incident.operation, Operation::Close);
    assert_eq!(incident.cause, Cause::IdleDeadline);
    assert_eq!(incident.encoder_stage, None);
}

#[test]
fn v1_reader_rejects_wrong_role_version_and_incomplete_history() {
    assert!(Report::parse(HOST_V1, RUN_ID, false).is_err());
    for (field, value) in [("version", 2), ("observed", 3)] {
        let mut record: serde_json::Value = serde_json::from_slice(HOST_V1).unwrap();
        record[field] = value.into();
        let bytes = serde_json::to_vec(&record).unwrap();
        assert!(Report::parse(&bytes, RUN_ID, true).is_err(), "{field}");
    }
}

#[test]
fn v1_ticks_use_an_exclusive_frame_budget_without_rewriting_records() {
    let lab = Lab::new();
    let store = Store(lab.0.clone());
    let path = store.path(RUN_ID, true);
    for fps in [60, 120] {
        for seconds in [15, 60, 300, 900, 3600, 3900] {
            for field in ["events", "maxima"] {
                check_v1_ticks(&store, &path, fps, seconds, field);
            }
        }
    }
}

fn check_v1_ticks(store: &Store, path: &std::path::Path, fps: u32, seconds: u32, field: &str) {
    let budget = fps * seconds;
    for (tick, valid) in [
        (0, true),
        (budget - 1, true),
        (budget, false),
        (budget + 1, false),
    ] {
        let mut record: serde_json::Value = serde_json::from_slice(HOST_V1).unwrap();
        record["fps"] = fps.into();
        record["seconds"] = seconds.into();
        zero_v1_ticks(&mut record);
        record[field][0][1] = tick.into();
        let bytes = serde_json::to_vec(&record).unwrap();
        fs::write(path, &bytes).unwrap();
        let result = store.read(RUN_ID, true);
        assert_eq!(
            result.is_ok(),
            valid,
            "{field}, {fps} fps, {seconds}s, tick {tick}"
        );
        if !valid {
            assert_eq!(
                result.err().unwrap().to_string(),
                "invalid diagnostic record"
            );
        }
        assert_eq!(fs::read(path).unwrap(), bytes);
    }
}

fn zero_v1_ticks(record: &mut serde_json::Value) {
    for entries in ["events", "maxima"] {
        for entry in record[entries].as_array_mut().unwrap() {
            entry[1] = 0.into();
        }
    }
}

#[cfg(target_os = "linux")]
#[test]
fn v1_zip_preserves_paired_json_and_csv_columns() {
    use serde_json::Value;
    let lab = Lab::new();
    let store = v1_store(&lab);
    let (total, paired, stamp, separate) = archive::export(&store, &lab.0).unwrap();
    assert_eq!((total, paired, separate), (1, 1, 0));
    let path = lab.0.join(format!("Stream-IO-{stamp}.zip"));
    let extract = |name: &str| {
        let output = std::process::Command::new("/usr/bin/unzip")
            .arg("-p")
            .arg(&path)
            .arg(name)
            .output()
            .expect("unzip required on Linux");
        assert!(
            output.status.success(),
            "{name}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8(output.stdout).unwrap()
    };
    for (role, expected) in [("host", HOST_V1), ("laptop", LAPTOP_V1)] {
        let json = extract(&format!("{RUN}/{role}.json"));
        assert_eq!(
            serde_json::from_str::<Value>(&json).unwrap(),
            serde_json::from_slice::<Value>(expected).unwrap()
        );
    }
    assert_eq!(
        extract("runs.csv"),
        format!(
            "run,laptop_unix_ms,height,fps,mbps,seconds,laptop,host,\
             observed_laptop,retained_laptop,observed_host,retained_host\n\
             {RUN},1700000000001,1440,120,60,15,complete,timeout,3,3,2,2\n"
        )
    );
    assert_eq!(
        extract("interruptions.csv"),
        format!(
            "run,role,operation,cause,os_error,operation_us,helper_exit,last_sent,last_ack,\
             last_received,last_reply,tcp_rtt_us,tcp_retransmitted_bytes,encoder_category,encoder_stage\n\
             {RUN},host,close,idle_deadline,,5000000,,1799,1799,,,840,1440,,\n"
        )
    );
}

struct Lab(PathBuf);
impl Lab {
    fn new() -> Self {
        let dir = std::env::temp_dir().join(hex(random_id().unwrap()));
        fs::create_dir(&dir).unwrap();
        Self(dir)
    }
}
impl Drop for Lab {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}
fn fixture(n: u8, host: bool) -> Report {
    Report {
        incident: None,
        version: 1,
        run: [n; 16],
        paired: true,
        host,
        recorded_unix_ms: 999,
        height: 1440,
        fps: 120,
        mbps: 60,
        seconds: 15,
        outcome: "timeout".into(),
        detail: Some("transfer".into()),
        streaming: None,
        counts: None,
        observed: 1,
        summary: (0, 0, 0, 0, 0, 0, 0),
        capture_gap: None,
        paint_span_us: None,
        maxima: vec![],
        events: vec![(if host { 1 } else { 5 }, 0, 50, 0)],
    }
}

#[test]
fn interrupted_reports_survive_restart_and_only_matching_reports_join() {
    let lab = Lab::new();
    let mut store = Store(lab.0.clone());
    store.save(&fixture(1, false)).unwrap();
    let mut host = fixture(1, true);
    let bytes = serde_json::to_vec(&host).unwrap();
    assert!(store.accept([2; 16], &bytes).is_err());
    host.mbps = 120;
    assert!(
        store
            .accept([1; 16], &serde_json::to_vec(&host).unwrap())
            .is_err()
    );
    assert_eq!(store.missing().unwrap(), vec![[1; 16]]);
    store.accept([1; 16], &bytes).unwrap();
    assert!(store.accept([1; 16], &bytes).is_err());
    assert!(Store(lab.0.clone()).missing().unwrap().is_empty());
    assert_eq!(store.host_report([1; 16]).unwrap().unwrap(), bytes);
    host.outcome = "private text".into();
    assert!(store.save(&host).is_err());
}

#[test]
fn retention_expires_both_halves_and_ignores_unrelated_files() {
    let lab = Lab::new();
    let store = Store(lab.0.clone());
    fs::write(lab.0.join("other.txt"), "untouched").unwrap();
    for n in 0..22 {
        store.save(&fixture(n, false)).unwrap();
        store.save(&fixture(n, true)).unwrap();
    }
    store.retain(false).unwrap();
    assert_eq!(store.recent(false).unwrap().len(), LIMIT);
    assert_eq!(store.recent(true).unwrap().len(), LIMIT);
    assert!(store.missing().unwrap().is_empty());
    assert!(lab.0.join("other.txt").exists());
}

#[test]
fn export_includes_all_three_trials_and_marks_missing_partners() {
    let lab = Lab::new();
    let store = Store(lab.0.clone());
    assert_eq!(archive::export(&store, &lab.0).unwrap(), (0, 0, 0, 0));
    for n in 0..3 {
        store.save(&fixture(n, false)).unwrap();
        if n != 2 {
            store.save(&fixture(n, true)).unwrap();
        }
    }
    let (total, paired, stamp, separate) = archive::export(&store, &lab.0).unwrap();
    assert_eq!((total, paired, separate), (3, 2, 0));
    let path = lab.0.join(format!("Stream-IO-{stamp}.zip"));
    let bytes = fs::read(&path).unwrap();
    assert!(bytes.windows(15).any(|s| s == b"timeout,missing"));
    assert_eq!(bytes.windows(4).filter(|s| *s == b"PK\x01\x02").count(), 8);
    #[cfg(target_os = "linux")]
    if PathBuf::from("/usr/bin/unzip").is_file() {
        assert!(
            std::process::Command::new("/usr/bin/unzip")
                .arg("-tqq")
                .arg(&path)
                .status()
                .unwrap()
                .success()
        );
    }
}

#[test]
fn recover_legacy_pair_and_export_unmatched_failure_separately() {
    use stream_io_native_session::live::{
        Cause, EncoderCategory, EncoderStage, Incident, Operation,
    };
    let laptop = Lab::new();
    let host = Lab::new();
    let mut store = Store(laptop.0.clone());
    let source = Store(host.0.clone());
    store.save(&fixture(1, false)).unwrap();
    let mut matched = fixture(1, true);
    matched.outcome = "failed".into();
    matched.detail = Some("exit_error".into());
    matched.incident = Some(Incident {
        encoder_category: Some(EncoderCategory::Error),
        encoder_stage: Some(EncoderStage::ProcessDxgiInput),
        operation: Operation::EncoderRead,
        cause: Cause::UnexpectedEof,
        os_error: None,
        operation_us: 25173,
        helper_exit: Some(1),
        last_sent: Some(1796),
        last_ack: Some(1796),
        last_received: None,
        last_reply: None,
        tcp_rtt_us: None,
        tcp_retransmitted_bytes: None,
    });
    source.save(&matched).unwrap();
    let mut early = fixture(2, true);
    early.paired = false;
    early.incident = Some(Incident {
        operation: Operation::Connect,
        cause: Cause::ConnectionReset,
        os_error: Some(10054),
        operation_us: 10,
        helper_exit: None,
        encoder_category: None,
        encoder_stage: None,
        last_ack: None,
        last_sent: None,
        last_reply: None,
        last_received: None,
        tcp_rtt_us: None,
        tcp_retransmitted_bytes: None,
    });
    source.save(&early).unwrap();
    assert!(source.host_report([2; 16]).unwrap().is_none());
    let offered = source.offered().unwrap();
    let wanted = store.wanted(&offered).unwrap();
    assert_eq!(wanted, vec![[1; 16], [2; 16]]);
    for id in wanted {
        store.recovered(id, &source.retained(id).unwrap()).unwrap();
    }
    assert!(store.wanted(&offered).unwrap().is_empty());
    assert!(store.missing().unwrap().is_empty());
    assert_eq!(
        store.read([1; 16], true).unwrap().unwrap().incident,
        matched.incident
    );
    assert_eq!(
        store.read([2; 16], true).unwrap().unwrap().incident,
        early.incident
    );
    let (total, paired, stamp, separate) = archive::export(&store, &laptop.0).unwrap();
    assert_eq!((total, paired, separate), (1, 1, 1));
    let bytes = fs::read(laptop.0.join(format!("Stream-IO-{stamp}.zip"))).unwrap();
    let text = String::from_utf8_lossy(&bytes);
    assert!(text.contains("host,connect,connection_reset,10054,10,"));
    assert!(text.contains(
        "host,encoder_read,unexpected_eof,,25173,1,1796,1796,,,,,error,process-dxgi-input\n"
    ));
    assert!(text.contains("host-only/02020202020202020202020202020202/host.json"));
    let (total, paired, _, separate) = archive::export(&source, &host.0).unwrap();
    assert_eq!((total, paired, separate), (0, 0, 2));
}
