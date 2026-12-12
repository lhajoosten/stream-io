//! Exercise the same controller as the Windows dialog, with no GUI
//! automation, real profiles or LAN sockets.
use super::*;
use rustls::{
    ClientConfig, ClientConnection, RootCertStore, StreamOwned,
    pki_types::{PrivateKeyDer, ServerName},
};
use std::{
    io::{Read, Write},
    net::{SocketAddr, TcpStream},
};
use stream_io_native_session::HostStopped;
use stream_io_native_session::host::{HostPairing, HostSession, Outcome, Phase, Status};

const WAIT: Duration = Duration::from_secs(60);

fn endpoint(dir: &Path) -> SocketAddr {
    let addr: SocketAddr = fs::read_to_string(dir.join("host-address.txt"))
        .unwrap()
        .parse()
        .unwrap();
    assert_eq!(addr.ip(), Ipv4Addr::LOCALHOST);
    addr
}

fn expect(session: &mut HostSession, expected: Status) {
    let deadline = Instant::now() + Duration::from_secs(3);
    loop {
        let status = session.poll();
        if status == expected {
            return;
        }
        assert!(
            !matches!(status, Status::Finished(_)) && Instant::now() < deadline,
            "expected {expected:?}, saw {status:?}"
        );
        thread::sleep(Duration::from_millis(5));
    }
}

fn listen(dir: &Path) -> HostSession {
    let mut session = HostSession::default();
    assert_eq!(session.poll(), Status::Idle);
    session.start(dir.to_owned(), WAIT);
    expect(&mut session, Status::Running(Phase::Waiting));
    session
}

fn stop(session: &mut HostSession) {
    session.stop();
    session.stop();
    assert!(matches!(
        session.poll(),
        Status::Running(Phase::Stopping) | Status::Finished(Outcome::Stopped)
    ));
    expect(session, Status::Finished(Outcome::Stopped));
}

#[test]
#[ignore = "disposable loopback runner only"]
fn wait_stop_drop_and_fresh_window_require_new_action() {
    let (dir, _) = pair("host-wait");
    let policy = fs::read(dir.join("pair.policy")).unwrap();
    let mut session = HostSession::default();
    session.stop();
    assert_eq!(session.poll(), Status::Idle);
    assert!(TcpListener::bind(endpoint(&dir)).is_ok());
    session.start(dir.clone(), WAIT);
    session.start(dir.clone(), WAIT);
    expect(&mut session, Status::Running(Phase::Waiting));
    stop(&mut session);
    session.start(dir.clone(), WAIT);
    assert_eq!(session.poll(), Status::Finished(Outcome::Stopped));
    assert!(TcpListener::bind(endpoint(&dir)).is_ok());
    drop(listen(&dir));
    assert!(TcpListener::bind(endpoint(&dir)).is_ok());
    let mut reopened = HostSession::default();
    assert_eq!(reopened.poll(), Status::Idle);
    assert!(TcpListener::bind(endpoint(&dir)).is_ok());
    assert!(policy == fs::read(dir.join("pair.policy")).unwrap());
}

#[test]
#[ignore = "disposable loopback runner only"]
fn wait_again_needs_a_join_and_a_new_action_after_each_attempt() {
    let (dir, client) = pair("host-again");
    let policy = fs::read(dir.join("pair.policy")).unwrap();
    let mut host = HostSession::default();
    let reviewed = HostPairing::load(&dir);
    assert!(reviewed.checked_here(&dir));
    host.wait(dir.clone(), WAIT, &reviewed);
    expect(&mut host, Status::Running(Phase::Waiting));
    host.stop();
    // A worker might already have exited, but the window has not joined it.
    host.wait(dir.clone(), WAIT, &reviewed);
    expect(&mut host, Status::Finished(Outcome::Stopped));

    for _ in 0..2 {
        assert!(host.poll().can_wait());
        assert!(TcpListener::bind(endpoint(&dir)).is_ok());
        let current = HostPairing::load(&dir);
        assert!(current == reviewed && current.checked_here(&dir));
        host.wait(dir.clone(), WAIT, &current);
        expect(&mut host, Status::Running(Phase::Waiting));
        let disconnect = AtomicBool::new(false);
        connect(&client, &disconnect, || {
            expect(&mut host, Status::Running(Phase::Connected));
            host.wait(dir.clone(), WAIT, &current);
            assert_eq!(host.poll(), Status::Running(Phase::Connected));
            disconnect.store(true, Ordering::Release);
        })
        .unwrap();
        expect(&mut host, Status::Finished(Outcome::Disconnected));
    }
    assert!(TcpListener::bind(endpoint(&dir)).is_ok());
    assert!(policy == fs::read(dir.join("pair.policy")).unwrap());
}

#[test]
#[ignore = "disposable loopback runner only"]
fn replacement_between_review_and_wait_cannot_inherit_the_previous_laptops_grant() {
    let (dir, client) = pair("host-replace");
    let mut host = HostSession::default();
    let original = HostPairing::load(&dir);
    assert!(original.checked_here(&dir));
    assert!(!HostPairing::load(&client).checked_here(&client));
    host.wait(dir.clone(), WAIT, &original);
    expect(&mut host, Status::Running(Phase::Waiting));
    stop(&mut host);

    assert!(matches!(
        review(&dir, Role::Host, |_| true),
        Ok(Change::Revoked)
    ));
    assert!(!original.checked_here(&dir));
    host.wait(dir.clone(), WAIT, &original);
    expect(&mut host, Status::Finished(Outcome::Unavailable));
    fs::copy(
        fixtures().join("alternate-laptop.der"),
        dir.join("peer.der"),
    )
    .unwrap();
    approve(&dir, Role::Host);
    let replacement = HostPairing::load(&dir);
    assert!(replacement != original && replacement.checked_here(&dir));
    assert!(!original.checked_here(&dir));
    // Both endpoints are valid again. Even a stale dispatch must fail
    // before bind, under the worker's own current approval check.
    host.wait(dir.clone(), WAIT, &original);
    expect(&mut host, Status::Finished(Outcome::Unavailable));
    assert!(TcpListener::bind(endpoint(&dir)).is_ok());
    host.wait(dir.clone(), WAIT, &replacement);
    expect(&mut host, Status::Running(Phase::Waiting));
    stop(&mut host);
    fs::write(dir.join("pair.next"), b"incomplete").unwrap();
    assert!(!replacement.checked_here(&dir));
    host.wait(dir.clone(), WAIT, &replacement);
    expect(&mut host, Status::Finished(Outcome::Unavailable));
    assert!(TcpListener::bind(endpoint(&dir)).is_ok());
}

#[test]
#[ignore = "disposable loopback runner only"]
fn stop_during_stalled_handshake() {
    let (dir, _) = pair("host-stalled");
    let mut host = listen(&dir);
    let stalled = TcpStream::connect_timeout(&endpoint(&dir), Duration::from_secs(2)).unwrap();
    expect(&mut host, Status::Running(Phase::Authenticating));
    // Allow time for the worker to enter the stalled read. Keep the peer
    // open. Stop must beat the five-second TLS I/O deadline.
    thread::sleep(Duration::from_millis(100));
    stop(&mut host);
    drop(stalled);
}

// A disposable approved client that can pause at precise protocol boundaries.
// Only the test peer delays its messages, never the production host.
pub(super) fn paused_client(dir: &Path) -> StreamOwned<ClientConnection, TcpStream> {
    let read = |file| fs::read(dir.join(file)).unwrap();
    let mut roots = RootCertStore::empty();
    roots.add(read("root.der").into()).unwrap();
    let config = ClientConfig::builder_with_protocol_versions(&[&rustls::version::TLS13])
        .with_root_certificates(roots)
        .with_client_auth_cert(
            vec![read("identity.der").into()],
            PrivateKeyDer::try_from(read("identity-key.der")).unwrap(),
        )
        .unwrap();
    let mut conn = ClientConnection::new(
        config.into(),
        ServerName::IpAddress(Ipv4Addr::LOCALHOST.into()),
    )
    .unwrap();
    let timeout = Duration::from_secs(3);
    let mut tcp = TcpStream::connect_timeout(&endpoint(dir), timeout).unwrap();
    tcp.set_read_timeout(Some(timeout)).unwrap();
    tcp.set_write_timeout(Some(timeout)).unwrap();
    while conn.is_handshaking() {
        conn.complete_io(&mut tcp).unwrap();
    }
    assert!(conn.peer_certificates().unwrap()[0].as_ref() == read("peer.der"));
    StreamOwned::new(conn, tcp)
}

#[test]
#[ignore = "disposable loopback runner only"]
fn stop_while_open_record_incomplete() {
    let (dir, client) = pair("host-partial-open");
    let mut host = listen(&dir);
    let mut tls = paused_client(&client);
    tls.write_all(b"OP").unwrap();
    tls.flush().unwrap();
    thread::sleep(Duration::from_millis(100));
    assert_eq!(host.poll(), Status::Running(Phase::Authenticating));
    stop(&mut host);
    drop(tls);
}

#[test]
#[ignore = "disposable loopback runner only"]
fn partial_progress_does_not_restart_the_opening_deadline() {
    let (dir, client) = pair("host-open-expiry");
    let mut host = listen(&dir);
    let mut tls = paused_client(&client);
    let start = Instant::now();
    for byte in b"OPEN" {
        tls.write_all(&[*byte]).unwrap();
        tls.flush().unwrap();
        thread::sleep(Duration::from_millis(900));
    }
    // Still missing the 16-byte session ID. At 3.6 s a fresh five-second
    // timeout on the last fragment would exceed the three-second assertion.
    assert_eq!(host.poll(), Status::Running(Phase::Authenticating));
    expect(&mut host, Status::Finished(Outcome::Rejected));
    assert!(start.elapsed() >= Duration::from_secs(4));
    drop(tls);
}

#[test]
#[ignore = "disposable loopback runner only"]
fn stop_while_waiting_for_peer_close() {
    let (dir, client) = pair("host-pending-close");
    let mut host = listen(&dir);
    let mut tls = paused_client(&client);
    let mut message = [0; 20];
    for (send, expected) in [(b"OPEN", b"ACK!"), (b"CLOS", b"DONE")] {
        message[..4].copy_from_slice(send);
        tls.write_all(&message).unwrap();
        tls.flush().unwrap();
        let mut response = [0; 20];
        tls.read_exact(&mut response).unwrap();
        message[..4].copy_from_slice(expected);
        assert!(response == message);
    }
    // Withhold both close_notify and TCP FIN so the worker must cancel.
    assert_eq!(host.poll(), Status::Running(Phase::Stopping));
    stop(&mut host);
    drop(tls);
}

#[test]
#[ignore = "disposable loopback runner only"]
fn stop_connected_proves_host_end_and_releases_the_laptop_reservation() {
    let (dir, client) = pair("host-stop");
    let mut host = listen(&dir);
    let mut admitted = false;
    let pc = stream_io_native_session::SavedPc::load(&client);
    let attempt = pc.begin_connection(&client).unwrap();
    let result = attempt.connect(&AtomicBool::new(false), || {
        expect(&mut host, Status::Running(Phase::Connected));
        admitted = true;
        stop(&mut host);
        assert!(pc.begin_connection(&client).is_err());
    });
    assert!(admitted && result.unwrap_err().is::<HostStopped>());
    assert!(pc.begin_connection(&client).is_ok());
    assert_eq!(host.poll(), Status::Finished(Outcome::Stopped));
}

#[test]
#[ignore = "disposable loopback runner only"]
fn normal_disconnect_and_expired_wait_have_distinct_results() {
    let (dir, client) = pair("host-normal");
    let mut host = listen(&dir);
    let disconnect = AtomicBool::new(false);
    connect(&client, &disconnect, || {
        expect(&mut host, Status::Running(Phase::Connected));
        disconnect.store(true, Ordering::Release);
    })
    .unwrap();
    expect(&mut host, Status::Finished(Outcome::Disconnected));
    let mut fresh = HostSession::default();
    fresh.start(dir.clone(), Duration::from_secs(1));
    expect(&mut fresh, Status::Running(Phase::Waiting));
    expect(&mut fresh, Status::Finished(Outcome::Expired));
    assert!(TcpListener::bind(endpoint(&dir)).is_ok());
}

#[test]
#[ignore = "disposable loopback runner only"]
fn alternate_certificate_is_rejected_and_old_approval_cannot_return() {
    let (dir, _) = pair("host-reject");
    let other = profile(
        "host-alternate",
        "alternate-laptop",
        "host",
        endpoint(&dir).port(),
    );
    approve(&other, Role::Laptop);
    let mut host = listen(&dir);
    denied_client(&other);
    expect(&mut host, Status::Finished(Outcome::Rejected));

    assert!(matches!(
        review(&dir, Role::Host, |_| true),
        Ok(Change::Revoked)
    ));
    let mut fresh = HostSession::default();
    fresh.start(dir, WAIT);
    expect(&mut fresh, Status::Finished(Outcome::Unavailable));
}

#[test]
#[ignore = "disposable loopback runner only"]
fn revocation_and_lock_contention_fail_closed() {
    let (dir, client) = pair("host-revoke");
    let lock = fs::File::options()
        .read(true)
        .write(true)
        .open(dir.join("pair.lock"))
        .unwrap();
    lock.lock().unwrap();
    let mut blocked = HostSession::default();
    blocked.start(dir.clone(), WAIT);
    expect(&mut blocked, Status::Finished(Outcome::Unavailable));
    drop(lock);

    let mut host = listen(&dir);
    let mut revoked = false;
    let result = connect(&client, &AtomicBool::new(false), || {
        expect(&mut host, Status::Running(Phase::Connected));
        revoked = matches!(review(&dir, Role::Host, |_| true), Ok(Change::Revoked));
    });
    assert!(revoked && !result.unwrap_err().is::<HostStopped>());
    expect(&mut host, Status::Finished(Outcome::Interrupted));
}

#[test]
#[ignore = "disposable loopback runner only"]
fn invalid_window_and_immediate_stop_leave_no_listener() {
    let (dir, _) = pair("host-bounds");
    for invalid in [Duration::ZERO, Duration::from_secs(301)] {
        let mut host = HostSession::default();
        host.start(dir.clone(), invalid);
        expect(&mut host, Status::Finished(Outcome::Unavailable));
    }
    for _ in 0..3 {
        let mut host = HostSession::default();
        host.start(dir.clone(), WAIT);
        stop(&mut host);
        assert!(TcpListener::bind(endpoint(&dir)).is_ok());
    }
}

#[test]
#[ignore = "disposable loopback runner only"]
fn abrupt_host_exit_cannot_prove_stop() {
    let (dir, client) = pair("host-exit");
    let server = Host::start(&dir);
    let mut admitted = false;
    let result = connect(&client, &AtomicBool::new(false), || {
        admitted = true;
        drop(server); // Kill the disposable host without a protocol close.
    });
    assert!(admitted && !result.unwrap_err().is::<HostStopped>());
}

#[test]
#[ignore = "disposable loopback runner only"]
fn stop_cannot_wait_for_or_bypass_a_busy_enrollment_lock() {
    let (dir, client) = pair("host-stop-lock");
    let mut host = listen(&dir);
    let lock = fs::File::options()
        .read(true)
        .write(true)
        .open(dir.join("pair.lock"))
        .unwrap();
    let mut admitted = false;
    let result = connect(&client, &AtomicBool::new(false), || {
        expect(&mut host, Status::Running(Phase::Connected));
        admitted = true;
        lock.lock().unwrap();
        host.stop();
        // Contention can also end the session just before Stop takes effect.
        let deadline = Instant::now() + Duration::from_secs(3);
        while !matches!(
            host.poll(),
            Status::Finished(Outcome::Stopped | Outcome::Interrupted)
        ) {
            assert!(Instant::now() < deadline);
            thread::sleep(Duration::from_millis(5));
        }
    });
    assert!(admitted && !result.unwrap_err().is::<HostStopped>());
}

#[test]
#[ignore = "disposable loopback runner only"]
fn only_a_complete_current_stop_record_proves_the_reason() {
    use rustls::{ServerConfig, ServerConnection, server::WebPkiClientVerifier};
    // A disposable, pinned TLS host with scripted terminal records.
    for case in ["wrong-tag", "wrong-id", "short", "extra", "fragmented"] {
        let (dir, client) = pair(&format!("host-marker-{case}"));
        let read = |file| fs::read(dir.join(file)).unwrap();
        let mut roots = RootCertStore::empty();
        roots.add(read("root.der").into()).unwrap();
        let verifier = WebPkiClientVerifier::builder(roots.into()).build().unwrap();
        let config = ServerConfig::builder_with_protocol_versions(&[&rustls::version::TLS13])
            .with_client_cert_verifier(verifier)
            .with_single_cert(
                vec![read("identity.der").into()],
                PrivateKeyDer::try_from(read("identity-key.der")).unwrap(),
            )
            .unwrap();
        let listener = TcpListener::bind(endpoint(&dir)).unwrap();
        listener.set_nonblocking(true).unwrap();
        let server = thread::spawn(move || {
            let timeout = Duration::from_secs(3);
            let deadline = Instant::now() + timeout;
            let tcp = loop {
                match listener.accept() {
                    Ok((socket, _)) => break socket,
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        assert!(Instant::now() < deadline);
                        thread::sleep(Duration::from_millis(5));
                    }
                    Err(_) => panic!("fixture accept failed"),
                }
            };
            tcp.set_nonblocking(false).unwrap();
            tcp.set_read_timeout(Some(timeout)).unwrap();
            tcp.set_write_timeout(Some(timeout)).unwrap();
            let conn = ServerConnection::new(config.into()).unwrap();
            let mut tls = StreamOwned::new(conn, tcp);
            let mut message = [0; 21];
            tls.read_exact(&mut message[..20]).unwrap();
            assert_eq!(&message[..4], b"OPEN");
            message[..4].copy_from_slice(b"ACK!");
            tls.write_all(&message[..20]).unwrap();
            message[..4].copy_from_slice(b"STOP");
            let mut ending = &mut message[..20];
            match case {
                "wrong-tag" => ending[0] ^= 1,
                "wrong-id" => ending[19] ^= 1,
                "short" => ending = &mut ending[..19],
                "extra" => ending = &mut message[..],
                "fragmented" => {
                    tls.write_all(&ending[..7]).unwrap();
                    ending = &mut ending[7..];
                }
                _ => unreachable!(),
            }
            tls.write_all(ending).unwrap();
            tls.flush().unwrap();
        });
        let mut admitted = false;
        let result = connect(&client, &AtomicBool::new(false), || admitted = true);
        server.join().unwrap();
        assert!(admitted);
        assert_eq!(
            result.unwrap_err().is::<HostStopped>(),
            case == "fragmented",
            "{case}"
        );
    }
}
