//! Opt-in local integration test; profiles are generated outside the repository.
use std::{
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};
use stream_io_native_session::{Profile, connect, serve};
#[test]
#[ignore = "requires two disposable owner-generated profiles and an approved local bind"]
fn authenticated_open_ack_close() {
    let host_dir = std::env::var("STREAM_IO_TEST_HOST").unwrap();
    let client =
        Profile::load(Path::new(&std::env::var("STREAM_IO_TEST_CLIENT").unwrap())).unwrap();
    let mut previous = String::new();
    for _ in 0..2 {
        let server = std::process::Command::new(env!("CARGO_BIN_EXE_stream-io-host"))
            .arg(&host_dir)
            .arg("10")
            .stdout(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        std::thread::sleep(Duration::from_millis(250));
        let cancel = AtomicBool::new(false);
        let mut handle = String::new();
        connect(&client, &cancel, |id| {
            assert_eq!(id.len(), 32);
            assert!(id.bytes().all(|b| b.is_ascii_hexdigit()));
            handle = id.to_owned();
            cancel.store(true, Ordering::SeqCst);
        })
        .unwrap();
        let output = server.wait_with_output().unwrap();
        assert!(output.status.success());
        let stdout = String::from_utf8(output.stdout).unwrap();
        assert!(
            stdout
                .lines()
                .any(|line| line == format!("connected session {handle}"))
        );
        assert!(
            stdout
                .lines()
                .any(|line| line == format!("closed session {handle}"))
        );
        assert_ne!(handle, previous);
        previous = handle;
    }
}

#[test]
#[ignore = "requires disposable profiles including a wrong client pin and an approved local bind"]
fn wrong_pin_never_acknowledges_to_client() {
    let host = Profile::load(Path::new(&std::env::var("STREAM_IO_TEST_HOST").unwrap())).unwrap();
    let client = Profile::load(Path::new(
        &std::env::var("STREAM_IO_TEST_BAD_CLIENT").unwrap(),
    ))
    .unwrap();
    let server = std::thread::spawn(move || serve(&host, Duration::from_secs(10)));
    std::thread::sleep(Duration::from_millis(250));
    let cancel = AtomicBool::new(false);
    let seen = AtomicBool::new(false);
    assert!(connect(&client, &cancel, |_| seen.store(true, Ordering::SeqCst)).is_err());
    assert!(!seen.load(Ordering::SeqCst));
    assert!(server.join().unwrap().is_err());
}

#[test]
#[ignore = "requires disposable profiles including a wrong host pin and an approved local bind"]
fn wrong_client_pin_never_reaches_connected() {
    let host = Profile::load(Path::new(
        &std::env::var("STREAM_IO_TEST_BAD_HOST").unwrap(),
    ))
    .unwrap();
    let client =
        Profile::load(Path::new(&std::env::var("STREAM_IO_TEST_CLIENT").unwrap())).unwrap();
    let server = std::thread::spawn(move || serve(&host, Duration::from_secs(10)));
    std::thread::sleep(Duration::from_millis(250));
    let cancel = AtomicBool::new(false);
    let seen = AtomicBool::new(false);
    assert!(connect(&client, &cancel, |_| seen.store(true, Ordering::SeqCst)).is_err());
    assert!(!seen.load(Ordering::SeqCst));
    assert!(server.join().unwrap().is_err());
}
