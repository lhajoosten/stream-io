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
    let client_dir = std::env::var("STREAM_IO_TEST_CLIENT").unwrap();
    let host = Profile::load(Path::new(&host_dir)).unwrap();
    let client = Profile::load(Path::new(&client_dir)).unwrap();
    let server = std::thread::spawn(move || serve(&host, Duration::from_secs(10)).unwrap());
    std::thread::sleep(Duration::from_millis(250));
    let cancel = AtomicBool::new(false);
    let seen = AtomicBool::new(false);
    connect(&client, &cancel, |id| {
        assert_eq!(id.len(), 32);
        assert!(id.bytes().all(|b| b.is_ascii_hexdigit()));
        seen.store(true, Ordering::SeqCst);
        cancel.store(true, Ordering::SeqCst);
    })
    .unwrap();
    assert!(seen.load(Ordering::SeqCst));
    server.join().unwrap();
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
