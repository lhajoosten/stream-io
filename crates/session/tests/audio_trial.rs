//! Run with the fixture runner in tests/runner and --audio. Never uses WASAPI or a real profile.
#![cfg(feature = "loopback-fixture")]

use std::{
    fs, io,
    net::{Ipv4Addr, TcpListener},
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
    time::Duration,
};
use stream_io_native_session::{
    Change, Result, Role,
    audio_trial::{BLOCKS, CONTENT, Host, Laptop, Preferences, Source, tone},
    connect, review,
};

fn pair(label: &str, peer: &str) -> (PathBuf, PathBuf) {
    let root = PathBuf::from(std::env::var_os("STREAM_IO_FIXTURE_ROOT").unwrap());
    let addr = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
        .unwrap()
        .local_addr()
        .unwrap();
    let profile = |local: &str, peer: &str, role| {
        let path = root.join(format!("{label}-{local}"));
        fs::create_dir(&path).unwrap();
        for (from, to) in [
            ("root".to_owned(), "root.der"),
            (local.to_owned(), "identity.der"),
            (format!("{local}-key"), "identity-key.der"),
            (peer.to_owned(), "peer.der"),
        ] {
            fs::copy(root.join(format!("{from}.der")), path.join(to)).unwrap();
        }
        fs::write(path.join("host-address.txt"), addr.to_string()).unwrap();
        fs::write(path.join("client-ip.txt"), "127.0.0.1").unwrap();
        assert!(matches!(
            review(&path, role, |_| true),
            Ok(Change::Approved)
        ));
        path
    };
    (
        profile("host", peer, Role::Host),
        profile("laptop", "host", Role::Laptop),
    )
}

struct Ready(Option<mpsc::Sender<()>>);

impl io::Write for Ready {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        Ok(data.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        if let Some(tx) = self.0.take() {
            tx.send(()).unwrap();
        }
        Ok(())
    }
}

fn start(
    host: impl FnOnce(Ready) -> Result<()> + Send + 'static,
) -> thread::JoinHandle<Result<()>> {
    let (tx, rx) = mpsc::channel();
    let handle = thread::spawn(move || host(Ready(Some(tx))));
    rx.recv_timeout(Duration::from_secs(5)).unwrap();
    handle
}

#[test]
#[ignore]
fn full_tone_and_system_playback_only_with_matching_grants() {
    for source in [Source::Tone, Source::SystemPlayback] {
        let (host, laptop) = pair(&format!("{source:?}"), "laptop");
        let sender = start(move |mut ready| {
            let host = Host::enrolled(&host)?;
            let cancel = AtomicBool::new(false);
            if source == Source::Tone {
                return host.serve_tone(&cancel, &mut ready);
            }
            let mut count = 0;
            host.serve_system_playback(&cancel, &mut ready, || {
                Ok(|| {
                    count += 1;
                    Ok([-16384; 480])
                })
            })?;
            assert_eq!(count, CONTENT.len());
            Ok(())
        });
        let cancel = AtomicBool::new(false);
        let mut receiver = Laptop::enrolled(&laptop)
            .unwrap()
            .connect(source, &cancel)
            .unwrap();
        for index in 0..BLOCKS {
            let pcm = receiver.pull().unwrap();
            if source == Source::Tone {
                assert_eq!(pcm, tone(index));
            } else if !CONTENT.contains(&index) {
                assert_eq!(pcm, [0; 480]);
            } else if (11..69).contains(&index) {
                assert_eq!(pcm, [-5000; 480]);
            }
        }
        receiver.finish().unwrap();
        sender.join().unwrap().unwrap();
    }
}

#[test]
#[ignore]
fn wrong_mode_normal_session_and_wrong_pin_never_open_capture() {
    for case in ["tone", "normal", "pin"] {
        let (host, laptop) = pair(
            case,
            if case == "pin" {
                "alternate-laptop"
            } else {
                "laptop"
            },
        );
        let sender = start(move |mut ready| {
            Host::enrolled(&host)?.serve_system_playback(
                &AtomicBool::new(false),
                &mut ready,
                || -> Result<fn() -> Result<[i16; 480]>> {
                    panic!("unexpected capture initialization");
                },
            )
        });
        let cancel = AtomicBool::new(false);
        if case == "normal" {
            assert!(connect(&laptop, &cancel, || panic!("normal session acknowledged")).is_err());
        } else {
            let source = if case == "tone" {
                Source::Tone
            } else {
                Source::SystemPlayback
            };
            assert!(
                Laptop::enrolled(&laptop)
                    .unwrap()
                    .connect(source, &cancel)
                    .is_err()
            );
        }
        assert!(sender.join().unwrap().is_err());
    }
}

#[test]
#[ignore]
fn revocation_during_capture_denies_that_block_and_cannot_resume() {
    for role in [Role::Host, Role::Laptop] {
        let (host, laptop) = pair(
            if role == Role::Host {
                "revokeh"
            } else {
                "revokel"
            },
            "laptop",
        );
        let revoke = if role == Role::Host {
            host.clone()
        } else {
            laptop.clone()
        };
        let sender = start(move |mut ready| {
            Host::enrolled(&host)?.serve_system_playback(
                &AtomicBool::new(false),
                &mut ready,
                || {
                    Ok(move || {
                        assert!(matches!(
                            review(&revoke, role, |_| true),
                            Ok(Change::Revoked)
                        ));
                        Ok([2000; 480])
                    })
                },
            )
        });
        let cancel = AtomicBool::new(false);
        let mut receiver = Laptop::enrolled(&laptop)
            .unwrap()
            .connect(Source::SystemPlayback, &cancel)
            .unwrap();
        for _ in 0..CONTENT.start {
            assert_eq!(receiver.pull().unwrap(), [0; 480]);
        }
        assert!(receiver.pull().is_err());
        assert!(receiver.pull().is_err());
        drop(receiver);
        assert!(sender.join().unwrap().is_err());
    }
}

#[test]
#[ignore]
fn loss_and_cancellation_stop_both_sides_and_release_the_source() {
    for case in ["capture", "disconnect", "cancel"] {
        let (host, laptop) = pair(case, "laptop");
        let sender = start(move |mut ready| {
            let (tx, rx) = mpsc::channel::<()>();
            let result = Host::enrolled(&host)?.serve_system_playback(
                &AtomicBool::new(false),
                &mut ready,
                || {
                    Ok(move || {
                        let _guard = &tx;
                        if case == "capture" {
                            Err("lost".into())
                        } else {
                            Ok([1; 480])
                        }
                    })
                },
            );
            assert_eq!(rx.try_recv(), Err(mpsc::TryRecvError::Disconnected));
            result
        });
        let cancel = AtomicBool::new(false);
        let mut receiver = Laptop::enrolled(&laptop)
            .unwrap()
            .connect(Source::SystemPlayback, &cancel)
            .unwrap();
        for _ in 0..CONTENT.start {
            receiver.pull().unwrap();
        }
        if case == "capture" {
            assert!(receiver.pull().is_err());
        } else {
            receiver.pull().unwrap();
            if case == "cancel" {
                cancel.store(true, Ordering::Release);
                assert!(receiver.pull().is_err());
            }
        }
        assert!(receiver.finish().is_err());
        assert!(sender.join().unwrap().is_err());
    }
}

#[test]
#[ignore]
fn laptop_preferences_survive_relaunch_and_handle_unavailable_storage() {
    let (host, laptop) = pair("storage", "laptop");
    let app = Laptop::enrolled(&laptop).unwrap();
    assert_eq!(app.preferences().unwrap(), Preferences::default());
    let saved = Preferences {
        level: 4,
        muted: true,
    };
    app.save_preferences(saved).unwrap();
    assert!(!host.join("audio.level").exists());
    let app = Laptop::enrolled(&laptop).unwrap();
    assert_eq!(app.preferences().unwrap(), saved);
    fs::write(laptop.join("audio.next"), b"occupied").unwrap();
    assert!(app.save_preferences(Preferences::default()).is_err());
    assert_eq!(app.preferences().unwrap(), saved);
    fs::write(laptop.join("audio.level"), b"damaged").unwrap();
    assert!(app.preferences().is_err());
    assert!(matches!(
        review(&laptop, Role::Laptop, |_| true),
        Ok(Change::Revoked)
    ));
    assert!(app.preferences().is_err());
    assert!(Laptop::enrolled(&laptop).is_err());
}

#[test]
#[ignore]
fn a_stalled_request_expires_without_more_samples() {
    let (host, laptop) = pair("stall", "laptop");
    let sender = start(move |mut ready| {
        Host::enrolled(&host)?.serve_tone(&AtomicBool::new(false), &mut ready)
    });
    let cancel = AtomicBool::new(false);
    let mut receiver = Laptop::enrolled(&laptop)
        .unwrap()
        .connect(Source::Tone, &cancel)
        .unwrap();
    receiver.pull().unwrap();
    // The host expires the next request while the laptop still holds its end.
    assert!(sender.join().unwrap().is_err());
    assert!(receiver.pull().is_err());
}
