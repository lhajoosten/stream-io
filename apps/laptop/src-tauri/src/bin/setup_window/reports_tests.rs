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
    assert_eq!(archive::export(&store, &lab.0).unwrap(), (0, 0, 0));
    for n in 0..3 {
        store.save(&fixture(n, false)).unwrap();
        if n != 2 {
            store.save(&fixture(n, true)).unwrap();
        }
    }
    let (total, paired, stamp) = archive::export(&store, &lab.0).unwrap();
    assert_eq!((total, paired), (3, 2));
    let path = lab.0.join(format!("Stream-IO-{stamp}.zip"));
    let bytes = fs::read(&path).unwrap();
    assert!(bytes.windows(15).any(|s| s == b"timeout,missing"));
    assert_eq!(bytes.windows(4).filter(|s| *s == b"PK\x01\x02").count(), 7);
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
