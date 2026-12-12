//! Use only the disposable loopback runner. Script local choices at the
//! owner-prompt boundary, including replacement during a modal review.
use super::{Host, approve, denied_client, fixtures, pair, port, profile};
use std::{
    fs,
    io::ErrorKind,
    net::TcpListener,
    sync::atomic::{AtomicBool, Ordering},
};
use stream_io_native_session::{Change, LaptopPairing, Role, SavedPc, guided_review, review};

#[test]
#[ignore = "disposable loopback runner only"]
fn playback_history_is_advisory_for_one_saved_approval() {
    use ring::digest::{SHA256, digest};
    use stream_io_native_session::Preset;

    let dir = profile("pc-playback", "laptop", "host", port());
    let load = || SavedPc::load(&dir);
    let history = dir.join("live.quality");
    let stage = dir.join("live.quality.next");
    let missing = load();
    assert_eq!(missing.saved_playback(&dir), None);
    approve(&dir, Role::Laptop);
    let pc = load();
    let binding = fs::read(dir.join("pair.lock")).unwrap();
    let record = |tag: &[u8]| {
        let mut bytes = [tag, &binding].concat();
        bytes.extend(digest(&SHA256, &bytes).as_ref());
        bytes
    };
    let saved = record(b"L008");
    fs::write(&stage, &saved).unwrap();
    assert_eq!(pc.saved_playback(&dir), None);
    let mut damaged = saved.clone();
    damaged[67] ^= 1;
    for bad in [vec![], vec![0; 16385], record(b"OPEN"), damaged] {
        fs::write(&history, bad).unwrap();
        assert_eq!(load().saved_playback(&dir), None);
        assert!(pc == load() && pc.checked_here(&dir));
    }
    fs::write(&history, &saved).unwrap();
    assert_eq!(missing.saved_playback(&dir), None);
    assert_eq!(load().saved_playback(&dir), Some(Preset::Balanced));
    assert!(!dir.join("laptop.lock").exists());
    let busy = fs::File::options()
        .read(true)
        .write(true)
        .open(dir.join("pair.lock"))
        .unwrap();
    busy.lock().unwrap();
    assert_eq!(pc.saved_playback(&dir), None);
    drop(busy);
    assert!(!pc.forget(&dir, |_| false).unwrap());
    assert_eq!(load().saved_playback(&dir), Some(Preset::Balanced));
    assert!(pc.forget(&dir, |_| true).unwrap());
    assert!(!history.exists() && !stage.exists());
    fs::write(&history, saved).unwrap();
    assert_eq!(load().saved_playback(&dir), None);
    assert_eq!(pc.saved_playback(&dir), None);
    assert!(pc.begin_connection(&dir).is_err());
    fs::copy(fixtures().join("alternate-host.der"), dir.join("peer.der")).unwrap();
    approve(&dir, Role::Laptop);
    assert_eq!(load().saved_playback(&dir), None);
    assert_eq!(pc.saved_playback(&dir), None);
}

#[test]
#[ignore = "disposable loopback runner only"]
fn local_name_survives_reload_without_changing_trust_or_contacting_the_pc() {
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    listener.set_nonblocking(true).unwrap();
    let dir = profile(
        "pc-name",
        "laptop",
        "host",
        listener.local_addr().unwrap().port(),
    );
    let missing = SavedPc::load(&dir);
    assert!(missing.name().is_none());
    assert!(missing.rename(&dir, |_| panic!()).is_err());
    assert!(missing.forget(&dir, |_| panic!()).is_err());
    approve(&dir, Role::Laptop);
    let load = || SavedPc::load(&dir);
    let trust = || {
        ["pair.lock", "pair.policy", "host-address.txt", "peer.der"]
            .map(|p| fs::read(dir.join(p)).unwrap())
    };
    let original = trust();
    let pc = load();
    assert_eq!(pc.name(), Some("Gaming PC"));
    let name = dir.join("pc.name");
    assert!(!pc.rename(&dir, |_| None).unwrap());
    assert!(
        !pc.forget(&dir, |question| {
            assert!(question.contains("Gaming PC"));
            assert!(question.contains("revokes local approval"));
            assert!(question.contains("Choose No"));
            assert!(!question.contains("127.0.0.1"));
            false
        })
        .unwrap()
    );
    for bad in [
        "",
        " ",
        "---",
        " PC",
        "PC ",
        "&Exit",
        "Tab\t",
        "PC\n",
        "PC\0",
        "127.0.0.1",
        "../PC",
        "PC\\share",
        "⚠",
        "PC\u{202e}",
        "1234567890123456789012345",
    ] {
        assert!(pc.rename(&dir, |_| Some(bad.into())).is_err());
    }
    assert!(
        !name.exists() && !dir.join("pc.name.next").exists() && !dir.join("laptop.lock").exists()
    );
    let longest = "123456789012345678901234";
    assert!(pc.rename(&dir, |_| Some(longest.into())).unwrap());
    assert_eq!(load().name(), Some(longest));
    assert!(load().rename(&dir, |_| Some("Office PC-2".into())).unwrap());
    assert_eq!(load().name(), Some("Office PC-2"));
    let bytes = fs::read(&name).unwrap();
    assert!(!load().rename(&dir, |_| None).unwrap());
    assert!(fs::read(&name).unwrap() == bytes);
    let stage = dir.join("pc.name.next");
    fs::write(&stage, b"partial").unwrap();
    assert!(load().rename(&dir, |_| Some("Other".into())).is_err());
    assert_eq!(load().name(), Some("Office PC-2"));
    assert!(fs::read(&stage).unwrap() == b"partial");
    let mut broken = bytes.clone();
    broken[36] ^= 1;
    for damaged in [vec![], vec![0; 16385], broken] {
        fs::write(&name, damaged).unwrap();
        assert_eq!(load().name(), Some("Gaming PC"));
        assert_eq!(load().status(), LaptopPairing::Approved);
    }
    assert!(trust() == original);
    assert_eq!(listener.accept().unwrap_err().kind(), ErrorKind::WouldBlock);
    fs::write(&name, bytes).unwrap();
    fs::remove_file(dir.join("identity-key.der")).unwrap();
    assert!(load().forget(&dir, |_| true).unwrap());
    assert!(!name.exists() && !stage.exists());
    assert_eq!(load().status(), LaptopPairing::Revoked);
    assert!(load().name().is_none());
    denied_client(&dir);
    assert_eq!(listener.accept().unwrap_err().kind(), ErrorKind::WouldBlock);
}

#[test]
#[ignore = "disposable loopback runner only"]
fn stale_actions_and_replayed_names_cannot_follow_a_rotation() {
    let dir = profile("pc-rotation", "laptop", "host", port());
    let load = || SavedPc::load(&dir);
    approve(&dir, Role::Laptop);
    let first = load();
    assert!(
        first
            .rename(&dir, |_| {
                first.rename(&dir, |_| Some("Office".into())).unwrap();
                Some("Stale".into())
            })
            .is_err()
    );
    let old = load();
    assert_eq!(old.name(), Some("Office"));
    let name = dir.join("pc.name");
    let bytes = fs::read(&name).unwrap();
    assert!(
        old.forget(&dir, |_| {
            assert_eq!(
                review(&dir, Role::Laptop, |_| true).unwrap(),
                Change::Revoked
            );
            assert!(!name.exists());
            fs::copy(fixtures().join("alternate-host.der"), dir.join("peer.der")).unwrap();
            approve(&dir, Role::Laptop);
            true
        })
        .is_err()
    );
    fs::write(&name, bytes).unwrap();
    assert_eq!(load().name(), Some("Gaming PC"));
    assert!(old.begin_connection(&dir).is_err());
    assert!(old.rename(&dir, |_| Some("Wrong".into())).is_err());
    assert!(load().forget(&dir, |_| true).unwrap());
    assert_eq!(load().status(), LaptopPairing::Revoked);
    denied_client(&dir);
    for peer in ["host.der", "alternate-host.der"] {
        fs::copy(fixtures().join(peer), dir.join("peer.der")).unwrap();
        assert!(review(&dir, Role::Laptop, |_| true).is_err());
        assert_eq!(load().status(), LaptopPairing::Revoked);
        denied_client(&dir);
    }
}

#[test]
#[ignore = "disposable loopback runner only"]
fn confirmation_cannot_remove_a_connecting_or_connected_pc_in_another_window() {
    let (host, dir) = pair("pc-in-use");
    let pc = SavedPc::load(&dir);
    pc.rename(&dir, |_| Some("Den".into())).unwrap();
    let pc = SavedPc::load(&dir);
    let mut pending = None;
    assert!(
        pc.forget(&dir, |_| {
            pending = Some(pc.begin_connection(&dir).unwrap());
            true
        })
        .is_err()
    );
    assert!(pc.begin_connection(&dir).is_err());
    assert!(review(&dir, Role::Laptop, |_| true).is_err());
    let server = Host::start(&host);
    let cancel = AtomicBool::new(false);
    pending
        .unwrap()
        .connect(&cancel, || {
            assert!(
                pc.forget(&dir, |_| panic!("busy PC offered for removal"))
                    .is_err()
            );
            assert_eq!(SavedPc::load(&dir).name(), Some("Den"));
            cancel.store(true, Ordering::Release);
            assert!(
                pc.forget(&dir, |_| panic!("busy PC offered for removal"))
                    .is_err()
            );
        })
        .unwrap();
    server.finish(true);
    assert!(pc.forget(&dir, |_| true).unwrap());
    assert!(pc.begin_connection(&dir).is_err());
    denied_client(&dir);
}

#[test]
#[ignore = "disposable loopback runner only"]
fn interrupted_cleanup_withdraws_admission_and_allows_owner_retry() {
    let dir = profile("pc-retry", "laptop", "host", port());
    approve(&dir, Role::Laptop);
    let pc = SavedPc::load(&dir);
    pc.rename(&dir, |_| Some("Den".into())).unwrap();
    let pc = SavedPc::load(&dir);
    let stage = dir.join("pc.name.next");
    fs::create_dir(&stage).unwrap();
    assert!(pc.forget(&dir, |_| true).is_err());
    assert_eq!(SavedPc::load(&dir).status(), LaptopPairing::Unreadable);
    assert!(SavedPc::load(&dir).name().is_none());
    assert!(pc.begin_connection(&dir).is_err());
    denied_client(&dir);
    fs::remove_dir(&stage).unwrap();
    assert_eq!(
        guided_review(&dir, Role::Laptop, |_| true, |_| true).unwrap(),
        Change::Revoked
    );
    assert_eq!(SavedPc::load(&dir).status(), LaptopPairing::Revoked);
    assert!(review(&dir, Role::Laptop, |_| true).is_err());
    denied_client(&dir);
}

#[test]
#[ignore = "disposable loopback runner only"]
fn forgotten_pc_requires_a_fresh_key_and_explicit_reenrollment() {
    // Keep a listener on the enrolled port to distinguish local rejection
    // from a TCP failure. No application connection should reach it.
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    listener.set_nonblocking(true).unwrap();
    let port = listener.local_addr().unwrap().port();
    let dir = profile("pc-replace", "laptop", "host", port);
    approve(&dir, Role::Laptop);
    SavedPc::load(&dir)
        .rename(&dir, |_| Some("Old PC".into()))
        .unwrap();
    let pc = SavedPc::load(&dir);
    assert!(pc.forget(&dir, |_| true).unwrap());
    denied_client(&dir);
    assert!(review(&dir, Role::Laptop, |_| true).is_err());
    fs::copy(fixtures().join("alternate-host.der"), dir.join("peer.der")).unwrap();
    denied_client(&dir);
    assert_eq!(listener.accept().unwrap_err().kind(), ErrorKind::WouldBlock);
    drop(listener);
    let replacement = profile("pc-replacement", "alternate-host", "laptop", port);
    approve(&replacement, Role::Host);
    approve(&dir, Role::Laptop);
    assert_eq!(SavedPc::load(&dir).name(), Some("Gaming PC"));
    assert!(pc.begin_connection(&dir).is_err());
    super::session(&replacement, &dir);
}
