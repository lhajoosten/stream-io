use super::*;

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
