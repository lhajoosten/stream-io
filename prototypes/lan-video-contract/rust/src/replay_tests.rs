use std::{
    io,
    net::TcpListener,
    sync::{
        OnceLock,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};

use crate::{
    media::{self, HD, Profile, QHD},
    replay::{
        self, AU, END, MAX_BODY, SUBSCRIBE,
        stub::{self, STUB, Unit},
    },
    transport::{self, Identities, LOOPBACK, TIMEOUT, Tls, digest, reject},
};

fn identities() -> &'static Identities {
    static IDENTITIES: OnceLock<Identities> = OnceLock::new();
    IDENTITIES.get_or_init(|| Identities::generate().unwrap())
}

pub fn with_listener<H: Send, C>(
    host: impl FnOnce(&TcpListener) -> H + Send,
    client: impl FnOnce(u16) -> C,
) -> (H, C) {
    thread::scope(|scope| {
        let listener = transport::listen().unwrap();
        assert_eq!(listener.local_addr().unwrap().ip(), LOOPBACK);
        let port = transport::port(&listener).unwrap();
        let host = scope.spawn(move || host(&listener));
        let client_result = client(port);
        (host.join().unwrap(), client_result)
    })
}

pub fn error<T: std::fmt::Debug>(result: io::Result<T>, expected: &str) {
    let rejected = result.expect_err("fixture unexpectedly accepted");
    assert!(
        rejected.to_string().contains(expected),
        "expected {expected:?}, got {rejected}"
    );
}

pub fn tls_error(error: &io::Error) -> Option<&rustls::Error> {
    error.get_ref()?.downcast_ref()
}

fn await_gate(
    receiver: mpsc::Receiver<()>,
    timeout: Duration,
    message: &'static str,
) -> io::Result<()> {
    receiver.recv_timeout(timeout).map_err(|_| reject(message))
}

fn normal_connect(port: u16) -> io::Result<Tls> {
    let ids = identities();
    transport::connect(
        port,
        transport::client_config(ids.root.clone(), Some(&ids.laptop))?,
        &ids.host.pin(),
    )
}

fn normal_accept(listener: &TcpListener) -> io::Result<Tls> {
    let ids = identities();
    let config = transport::server_config(ids.root.clone(), &ids.host)?;
    transport::accept(listener, config, &ids.laptop.pin())
}

fn exchange<H: Send, C>(
    host: impl FnOnce(&mut Tls) -> io::Result<H> + Send,
    client: impl FnOnce(&mut Tls) -> io::Result<C>,
) -> (io::Result<H>, io::Result<C>) {
    with_listener(
        |listener| host(&mut normal_accept(listener)?),
        |port| client(&mut normal_connect(port)?),
    )
}

pub fn ragged_eof(tls: &mut Tls) -> io::Result<()> {
    match tls.read(&mut [0], Instant::now() + TIMEOUT) {
        Ok(0) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::UnexpectedEof => Ok(()),
        Err(error) => Err(error),
        Ok(_) => Err(reject("unexpected application data after rejection")),
    }
}

#[test]
fn test_verified_stub_sample_arrives_while_sender_is_open_before_end() {
    let (release, first_verified) = mpsc::sync_channel(1);
    let end_started = AtomicBool::new(false);
    let host_finished = AtomicBool::new(false);
    let mut verified = Vec::new();
    let (host, client) = exchange(
        |tls| {
            let result = stub::send_stub(
                tls,
                || await_gate(first_verified, TIMEOUT, "no verified client sample"),
                || end_started.store(true, Ordering::SeqCst),
            );
            host_finished.store(true, Ordering::SeqCst);
            result
        },
        |tls| {
            stub::receive_stub(tls, TIMEOUT, |unit| {
                if verified.is_empty() {
                    assert!(!end_started.load(Ordering::SeqCst));
                    assert!(!host_finished.load(Ordering::SeqCst));
                    release.send(()).unwrap();
                }
                verified.push((unit.0, unit.1, unit.2.to_vec()));
            })
        },
    );
    host.unwrap();
    assert_eq!(client.unwrap(), STUB.len());
    assert!(end_started.load(Ordering::SeqCst));
    assert!(host_finished.load(Ordering::SeqCst));
    assert_eq!(verified, STUB.map(|unit| (unit.0, unit.1, unit.2.to_vec())));
}

#[test]
fn test_laptop_cleanly_closes_idle_subscription_and_reconnects() {
    let (notices, receive) = mpsc::channel();
    let (host, client) = with_listener(
        move |listener| -> io::Result<_> {
            let mut peers = Vec::new();
            for _ in 0..2 {
                let mut tls = normal_accept(listener)?;
                assert_eq!(tls.local_addr()?.ip(), LOOPBACK);
                assert_eq!(tls.peer_addr()?.ip(), LOOPBACK);
                peers.push(tls.peer_addr()?);
                stub::require_stub(&mut tls)?;
                notices.send("subscribed").unwrap();
                tls.wait_close_notify(Instant::now() + TIMEOUT)?;
                tls.close_notify(Instant::now() + TIMEOUT / 2)?;
                drop(tls);
                notices.send("closed").unwrap();
            }
            Ok(peers)
        },
        |port| -> io::Result<_> {
            let mut locals = Vec::new();
            for _ in 0..2 {
                let mut tls = normal_connect(port)?;
                locals.push(tls.local_addr()?);
                stub::send_subscription(&mut tls)?;
                assert_eq!(receive.recv_timeout(TIMEOUT).unwrap(), "subscribed");
                assert!(matches!(receive.try_recv(), Err(mpsc::TryRecvError::Empty)));
                let deadline = Instant::now() + TIMEOUT / 2;
                tls.close_notify(deadline)?;
                tls.wait_close_notify(deadline)?;
                drop(tls);
                assert_eq!(receive.recv_timeout(TIMEOUT / 2).unwrap(), "closed");
            }
            Ok(locals)
        },
    );
    assert_eq!(host.unwrap(), client.unwrap());
}

#[test]
fn test_abrupt_laptop_disconnect_is_not_a_clean_tls_close() {
    let (subscribed, ready) = mpsc::sync_channel(1);
    let (host, client) = exchange(
        |tls| {
            stub::require_stub(tls)?;
            subscribed.send(()).unwrap();
            tls.wait_close_notify(Instant::now() + TIMEOUT)
        },
        |tls| {
            stub::send_subscription(tls)?;
            ready.recv_timeout(TIMEOUT).unwrap();
            // The owned TCP stream drops without TLS close-notify.
            Ok(())
        },
    );
    client.unwrap();
    assert_eq!(host.unwrap_err().kind(), io::ErrorKind::UnexpectedEof);
}

#[test]
fn test_same_ca_but_unenrolled_client_is_rejected() {
    let ids = identities();
    let (host, client) = with_listener(
        |listener| normal_accept(listener).map(|_| ()),
        |port| {
            let config = transport::client_config(ids.root.clone(), Some(&ids.alternate))?;
            transport::connect(port, config, &ids.host.pin()).map(|_| ())
        },
    );
    client.unwrap();
    error(host, "peer certificate is not enrolled");
}

#[test]
fn test_missing_client_certificate_is_rejected_by_tls() {
    let ids = identities();
    let (host, client) = with_listener(
        |listener| normal_accept(listener).map(|_| ()),
        |port| {
            let config = transport::client_config(ids.root.clone(), None)?;
            let result = transport::connect(port, config, &ids.host.pin())
                .and_then(|mut tls| ragged_eof(&mut tls));
            if let Err(error) = result {
                assert!(
                    matches!(tls_error(&error), Some(rustls::Error::AlertReceived(_))),
                    "{error:?}"
                );
            }
            Ok::<_, io::Error>(())
        },
    );
    client.unwrap();
    assert_eq!(
        tls_error(&host.unwrap_err()),
        Some(&rustls::Error::NoCertificatesPresented)
    );
}

#[test]
fn test_host_certificate_must_match_exact_pin_before_subscribe() {
    let ids = identities();
    let (host, client) = with_listener(
        |listener| stub::require_stub(&mut normal_accept(listener)?),
        |port| {
            let config = transport::client_config(ids.root.clone(), Some(&ids.laptop))?;
            transport::connect(port, config, &[0; 32]).map(|_| ())
        },
    );
    error(client, "peer certificate is not enrolled");
    error(host, "unexpected transport EOF");
}

#[test]
fn test_paired_client_cannot_invoke_a_non_video_operation() {
    let cases: [(u8, &[u8]); 2] = [
        (0x40, b"not-a-video-request"),
        (SUBSCRIBE, b"unapproved-session"),
    ];
    for (kind, body) in cases {
        let (host, client) = exchange(
            |tls| stub::send_stub(tls, || Ok(()), || {}),
            |tls| {
                replay::send_frame(tls, kind, body)?;
                ragged_eof(tls)
            },
        );
        error(
            host,
            "only the fixed read-only video subscription is allowed",
        );
        client.unwrap();
    }
}

fn require_rejection(
    emit: impl FnOnce(&mut Tls) -> io::Result<()> + Send,
    expected_error: &str,
    expected: &[Unit<'_>],
    timeout: Duration,
) {
    let mut observed = Vec::new();
    let (host, client) = exchange(
        |tls| {
            stub::require_stub(tls)?;
            emit(tls)
        },
        |tls| {
            stub::receive_stub(tls, timeout, |unit| {
                observed.push((unit.0, unit.1, unit.2.to_vec()))
            })
        },
    );
    host.unwrap();
    error(client, expected_error);
    assert_eq!(
        observed,
        expected
            .iter()
            .map(|unit| (unit.0, unit.1, unit.2.to_vec()))
            .collect::<Vec<_>>()
    );
}

#[test]
fn test_tampered_timestamp_payload_or_order_is_not_delivered() {
    let wrong = [
        Unit(1, 1, STUB[0].2),
        Unit(1, 0, b"stub-picture-\x00\x01x"),
        Unit(2, 166_666, STUB[1].2),
    ];
    for unit in wrong {
        require_rejection(
            |tls| stub::send_unit(tls, &unit),
            "marker identity or digest mismatch",
            &[],
            TIMEOUT,
        );
    }
}

#[test]
fn test_duplicate_unit_is_not_redelivered() {
    require_rejection(
        |tls| {
            stub::send_unit(tls, &STUB[0])?;
            stub::send_unit(tls, &STUB[0])
        },
        "marker identity or digest mismatch",
        &STUB[..1],
        TIMEOUT,
    );
}

#[test]
fn test_rejects_oversize_truncated_and_premature_end_frames() {
    assert_eq!(MAX_BODY, 1024);
    let cases: [(&[u8], &str); 3] = [
        (&[AU, 0, 0, 4, 1], "frame length exceeds"),
        (b"\x02\x00\x00\x00\x11short", "unexpected transport EOF"),
        (&[END, 0, 0, 0, 0], "END arrived before the complete replay"),
    ];
    for (wire, expected) in cases {
        require_rejection(|tls| tls.send(wire), expected, &[], TIMEOUT);
    }
}

#[test]
fn test_shared_read_deadline_bounds_idle_peer() {
    require_rejection(
        |_| {
            thread::sleep(Duration::from_millis(500));
            Ok(())
        },
        "replay read deadline exceeded",
        &[],
        Duration::from_millis(100),
    );
}

#[test]
fn test_synthetic_fixture_rejects_bad_bytes_before_sink() {
    for incomplete in [true, false] {
        let (host, client) = exchange(
            |tls| {
                media::require_whole(tls)?;
                if incomplete {
                    media::send_chunks(tls, b"short")?;
                    replay::send_frame(tls, END, &[])
                } else {
                    media::send_chunks(tls, &vec![0; HD.size])
                }
            },
            |tls| {
                media::receive_whole(tls, |_| -> io::Result<()> {
                    panic!("unexpected decoder callback")
                })
            },
        );
        host.unwrap();
        error(
            client,
            if incomplete {
                "incomplete"
            } else {
                "digest mismatch"
            },
        );
    }
}

fn check_staged_rejection(profile: Profile) {
    let prefix = vec![0; profile.prefix_len()];
    let tail = vec![0; profile.size - prefix.len()];
    let mut wrong_prefix = prefix.clone();
    wrong_prefix[0] = b'x';
    for (send_tail, payload, expected) in [
        (false, &prefix[..prefix.len() - 1], "incomplete"),
        (false, wrong_prefix.as_slice(), "prefix digest mismatch"),
        (true, &tail[..tail.len() - 1], "incomplete"),
        (true, tail.as_slice(), "fixture size or digest mismatch"),
    ] {
        let (release, gate) = mpsc::sync_channel(1);
        let mut called = false;
        let mut released = false;
        let (host, client) = exchange(
            |tls| {
                media::require_staged(tls, profile)?;
                if send_tail {
                    media::send_chunks(tls, &prefix)?;
                    await_gate(
                        gate,
                        TIMEOUT,
                        "receiver did not release the verified prefix",
                    )?;
                }
                media::send_chunks(tls, payload)?;
                if expected == "incomplete" {
                    replay::send_frame(tls, END, &[])?;
                }
                Ok(())
            },
            |tls| {
                media::receive_staged(
                    tls,
                    profile,
                    digest(&prefix),
                    |authenticated, finish| -> io::Result<()> {
                        assert_eq!(authenticated, &prefix);
                        called = true;
                        finish()?;
                        panic!("invalid tail reached decoder")
                    },
                    || {
                        released = true;
                        release.send(()).unwrap();
                        Ok(())
                    },
                )
            },
        );
        host.unwrap();
        error(client, expected);
        assert_eq!((called, released), (send_tail, send_tail));
    }
}

#[test]
fn test_staged_fixture_rejects_bad_prefix_or_tail() {
    check_staged_rejection(HD);
}

#[test]
fn test_staged_qhd_fixture_rejects_bad_prefix_or_tail() {
    check_staged_rejection(QHD);
}

#[test]
fn test_staged_rejects_the_other_profile_subscription() {
    for (host_profile, laptop_profile) in [(HD, QHD), (QHD, HD)] {
        let (host, client) = exchange(
            |tls| media::require_staged(tls, host_profile),
            |tls| replay::subscribe(tls, laptop_profile.subscription),
        );
        error(host, "only the staged synthetic subscription is allowed");
        client.unwrap();
    }
}

#[cfg(target_os = "linux")]
mod optional {
    use super::*;
    use crate::{
        decoder,
        media::{DECODE_TIMEOUT, FRAME_COUNT},
    };
    use std::{env, path::Path};

    fn load(profile: Profile, variable: &str) -> Vec<u8> {
        let folder = env::var_os(variable)
            .unwrap_or_else(|| panic!("set {variable} to the verified offline fixture"));
        profile.load(Path::new(&folder)).unwrap()
    }

    #[test]
    #[ignore = "set STREAM_IO_TEST_SYNTHETIC_60_DIR to the verified offline fixture"]
    fn opt_1080p60_pinned_synthetic_media_decodes_before_transport_end() {
        let fixture = load(HD, "STREAM_IO_TEST_SYNTHETIC_60_DIR");
        let (release, gate) = mpsc::sync_channel(1);
        let end_started = AtomicBool::new(false);
        let host_finished = AtomicBool::new(false);
        let (host, client) = exchange(
            |tls| {
                let result = media::send_whole(tls, &fixture, || {
                    await_gate(
                        gate,
                        TIMEOUT + DECODE_TIMEOUT,
                        "client did not decode while transport END was held",
                    )?;
                    end_started.store(true, Ordering::SeqCst);
                    Ok(())
                });
                host_finished.store(true, Ordering::SeqCst);
                result
            },
            |tls| {
                media::receive_whole(tls, |bytes| {
                    assert_eq!(bytes, &fixture);
                    let frames = decoder::count_frames(bytes)?;
                    assert!(!end_started.load(Ordering::SeqCst));
                    assert!(!host_finished.load(Ordering::SeqCst));
                    release.send(()).unwrap();
                    Ok(frames)
                })
            },
        );
        host.unwrap();
        assert_eq!(client.unwrap(), FRAME_COUNT);
        assert!(end_started.load(Ordering::SeqCst));
        assert!(host_finished.load(Ordering::SeqCst));
    }

    #[test]
    #[ignore = "set STREAM_IO_TEST_SYNTHETIC_60_DIR to the verified offline fixture"]
    fn opt_1080p60_pinned_synthetic_media_yields_matching_frame_before_decoder_stdin_eof() {
        let fixture = load(HD, "STREAM_IO_TEST_SYNTHETIC_60_DIR");
        let reference = decoder::offline_hashes(HD, &fixture).unwrap();
        let (host, client) = exchange(
            |tls| media::send_whole(tls, &fixture, || Ok(())),
            |tls| {
                media::receive_whole(tls, |bytes| {
                    assert_eq!(bytes, &fixture);
                    let (prefix, tail) = bytes.split_at(HD.prefix_len());
                    decoder::verify_prefix(HD, prefix, &reference, || Ok(tail.to_vec()))
                })
            },
        );
        host.unwrap();
        assert!((1..=FRAME_COUNT).contains(&client.unwrap()));
    }

    fn check_staged(profile: Profile, variable: &str) {
        let fixture = load(profile, variable);
        let other = if profile.size == HD.size { QHD } else { HD };
        error(
            other.prefix_digest(&fixture),
            "fixture size or digest mismatch",
        );
        let reference = decoder::offline_hashes(profile, &fixture).unwrap();
        let prefix_pin = profile.prefix_digest(&fixture).unwrap();
        let (release, gate) = mpsc::sync_channel(1);
        let tail_started = AtomicBool::new(false);
        let host_finished = AtomicBool::new(false);
        let (host, client) = exchange(
            |tls| {
                let result = media::send_staged(tls, profile, &fixture, || {
                    await_gate(
                        gate,
                        TIMEOUT + DECODE_TIMEOUT,
                        "decoder did not release the host before the gate deadline",
                    )?;
                    tail_started.store(true, Ordering::SeqCst);
                    Ok(())
                });
                host_finished.store(true, Ordering::SeqCst);
                result
            },
            |tls| {
                media::receive_staged(
                    tls,
                    profile,
                    prefix_pin,
                    |prefix, finish| decoder::verify_prefix(profile, prefix, &reference, finish),
                    || {
                        assert!(!tail_started.load(Ordering::SeqCst));
                        assert!(!host_finished.load(Ordering::SeqCst));
                        release.send(()).unwrap();
                        Ok(())
                    },
                )
            },
        );
        host.unwrap();
        assert!((1..=FRAME_COUNT).contains(&client.unwrap()));
        assert!(tail_started.load(Ordering::SeqCst));
        assert!(host_finished.load(Ordering::SeqCst));
    }

    #[test]
    #[ignore = "set STREAM_IO_TEST_SYNTHETIC_60_DIR to the verified offline fixture"]
    fn opt_1080p60_staged_media_decodes_before_host_releases_tail_or_end() {
        check_staged(HD, "STREAM_IO_TEST_SYNTHETIC_60_DIR");
    }

    #[test]
    #[ignore = "set STREAM_IO_TEST_SYNTHETIC_1440P60_DIR to the verified QHD fixture"]
    fn opt_1440p60_staged_media_decodes_before_host_releases_tail_or_end() {
        check_staged(QHD, "STREAM_IO_TEST_SYNTHETIC_1440P60_DIR");
    }
}
