//! Exercise the same single-use controller as the Windows dialog, with no GUI
//! automation, real profiles or LAN sockets.
use super::*;
use std::net::{SocketAddr, TcpStream};
use stream_io_native_session::host::{HostSession, Outcome, Phase, Status};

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
fn stop_during_stalled_handshake() {
    let (dir, _) = pair("host-stalled");
    let mut host = listen(&dir);
    let stalled = TcpStream::connect_timeout(&endpoint(&dir), Duration::from_secs(2)).unwrap();
    expect(&mut host, Status::Running(Phase::Authenticating));
    // Keep the peer open. Stop must beat the five-second TLS I/O deadline.
    stop(&mut host);
    drop(stalled);
}

#[test]
#[ignore = "disposable loopback runner only"]
fn stop_connected_interrupts_laptop_without_clean_close() {
    let (dir, client) = pair("host-stop");
    let mut host = listen(&dir);
    let mut admitted = false;
    let result = connect(&client, &AtomicBool::new(false), || {
        expect(&mut host, Status::Running(Phase::Connected));
        admitted = true;
        stop(&mut host);
    });
    assert!(admitted && result.is_err());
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
    assert!(revoked && result.is_err());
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
