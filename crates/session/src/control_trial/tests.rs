//! Use the fixture runner's `--control` mode for disposable keys and exact loopback.
use super::{Action::*, PadEvent::*, Phase::*, *};
use crate::{Change, ClientStream, connect, open_client, review};
use std::{
    fs,
    io::{Read, Write},
    net::{Ipv4Addr, TcpListener},
    path::Path,
};

fn profile(folder: &Path, name: &str, local: &str, peer: &str, port: u16) -> PathBuf {
    let dir = folder.join(name);
    fs::create_dir(&dir).unwrap();
    let key = format!("{local}-key");
    for (from, to) in [
        ("root", "root.der"),
        (local, "identity.der"),
        (&key, "identity-key.der"),
        (peer, "peer.der"),
    ] {
        fs::copy(folder.join(format!("{from}.der")), dir.join(to)).unwrap();
    }
    fs::write(dir.join("host-address.txt"), format!("127.0.0.1:{port}")).unwrap();
    fs::write(dir.join("client-ip.txt"), "127.0.0.1").unwrap();
    dir
}

fn pair(case: &str, laptop: &str) -> (PathBuf, PathBuf) {
    let folder = PathBuf::from(std::env::var_os("STREAM_IO_FIXTURE_ROOT").unwrap());
    let port = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let server = profile(&folder, &format!("{case}-server"), "host", "laptop", port);
    let client = profile(&folder, &format!("{case}-client"), laptop, "host", port);
    for (dir, role) in [(&server, Role::Host), (&client, Role::Laptop)] {
        assert!(matches!(review(dir, role, |_| true), Ok(Change::Approved)));
    }
    (server, client)
}

fn until(trial: &Trial, phase: Phase, events: u32) -> Status {
    let start = Instant::now();
    loop {
        let status = trial.poll();
        if status.phase == phase && status.events == events {
            return status;
        }
        assert!(
            status.phase != Ended && start.elapsed() < Duration::from_secs(5),
            "expected {phase:?} and {events} events, got {status:?}"
        );
        thread::sleep(Duration::from_millis(5));
    }
}

fn listen(dir: &Path) -> Trial {
    let host = Trial::start(Role::Host, dir.to_owned()).unwrap();
    assert!(!host.approve());
    until(&host, Listening, 0);
    host
}

fn hold(server: &Path, client: &Path) -> (Trial, Trial) {
    let host = listen(server);
    let laptop = Trial::start(Role::Laptop, client.to_owned()).unwrap();
    until(&laptop, AwaitingApproval, 0);
    assert!(!laptop.approve());
    assert!(!laptop.pad_event(Focus));
    assert!(!laptop.pad_event(Input(Right)));
    assert!(!host.pad_event(Focus));
    assert!(!host.pad_event(Input(Right)));
    assert_eq!(host.poll().phase, AwaitingApproval);
    assert!(host.approve());
    assert!(!host.approve());
    until(&laptop, On, 0);
    assert!(!laptop.pad_event(Input(Right)));
    assert!(laptop.pad_event(Focus));
    for action in [Right, A(true), B(true)] {
        assert!(laptop.pad_event(Input(action)));
    }
    let status = until(&host, On, 3);
    assert!(status.a && status.b && status.position == 1);
    (host, laptop)
}

#[test]
#[ignore = "disposable loopback runner only"]
fn local_controls_or_pointer_loss_release_the_paired_target() {
    for (name, event) in [("tab-away", Blur), ("drag-out", PointerLeft)] {
        let (server, client) = pair(name, "laptop");
        let (host, laptop) = hold(&server, &client);
        assert!(laptop.pad_event(event));
        assert_eq!(laptop.poll().phase, Ended);
        assert!(!laptop.pad_event(Focus));
        assert!(!laptop.pad_event(Input(Left)));
        released(&host, 3);
        assert_eq!(host.poll().position, 1);
    }
}

fn released(host: &Trial, events: u32) {
    let status = until(host, Ended, events);
    assert!(!status.a && !status.b);
    assert!(!host.approve());
}

#[test]
#[ignore = "disposable loopback runner only"]
fn both_stops_release_and_reconnection_requires_another_grant() {
    let (server, client) = pair("again", "laptop");
    {
        let (host, laptop) = hold(&server, &client);
        laptop.stop();
        assert!(!laptop.pad_event(Focus));
        assert!(!laptop.pad_event(Input(Right)));
        released(&host, 3);
    }
    let (host, laptop) = hold(&server, &client);
    assert!(laptop.pad_event(Input(A(false))));
    let status = until(&host, On, 4);
    assert!(!status.a && status.b);
    host.stop();
    host.stop();
    let status = host.poll();
    assert_eq!(status.phase, Ended);
    assert!(!status.a && !status.b);
    until(&laptop, Ended, 0);
}

#[test]
#[ignore = "disposable loopback runner only"]
fn unpinned_and_revoked_laptops_cannot_obtain_control() {
    let (server, client) = pair("unpinned", "alternate-laptop");
    let host = listen(&server);
    let laptop = Trial::start(Role::Laptop, client).unwrap();
    released(&host, 0);
    until(&laptop, Ended, 0);
    let (server, client) = pair("revoked", "laptop");
    assert!(matches!(
        review(&client, Role::Laptop, |_| true),
        Ok(Change::Revoked)
    ));
    let host = listen(&server);
    let laptop = Trial::start(Role::Laptop, client).unwrap();
    until(&laptop, Ended, 0);
    assert_eq!(host.poll().phase, Listening);
    host.stop();
    released(&host, 0);
}

#[test]
#[ignore = "disposable loopback runner only"]
fn revocation_on_either_end_releases_while_holding() {
    for (name, role) in [("host-revoke", Role::Host), ("client-revoke", Role::Laptop)] {
        let (server, client) = pair(name, "laptop");
        let (host, laptop) = hold(&server, &client);
        let dir = if role == Role::Host { &server } else { &client };
        assert!(matches!(review(dir, role, |_| true), Ok(Change::Revoked)));
        released(&host, 3);
        until(&laptop, Ended, 0);
    }
}

#[test]
#[ignore = "disposable loopback runner only"]
fn default_and_control_openings_are_disjoint() {
    let (server, client) = pair("wrong-open", "laptop");
    let host = listen(&server);
    assert!(
        connect(&client, &AtomicBool::new(false), || panic!(
            "ordinary admitted"
        ))
        .is_err()
    );
    released(&host, 0);

    let (server, client) = pair("view", "laptop");
    let mut ordinary = host::HostSession::default();
    ordinary.start(server, Duration::from_secs(3));
    let start = Instant::now();
    while ordinary.poll() != host::Status::Running(host::Phase::Waiting) {
        assert!(start.elapsed() < Duration::from_secs(3));
        thread::sleep(Duration::from_millis(5));
    }
    let trial = Trial::start(Role::Laptop, client).unwrap();
    until(&trial, Ended, 0);
    while ordinary.poll() != host::Status::Finished(host::Outcome::Rejected) {
        assert!(start.elapsed() < Duration::from_secs(5));
        thread::sleep(Duration::from_millis(5));
    }
}

fn challenge(tls: &mut ClientStream) -> [u8; 38] {
    let mut reply = [0; 38];
    tls.read_exact(&mut reply[..37]).unwrap();
    reply
}

fn respond(tls: &mut ClientStream, reply: &[u8]) {
    tls.write_all(reply).unwrap();
    tls.flush().unwrap();
}

#[test]
#[ignore = "disposable loopback runner only"]
fn pending_action_even_during_approval_is_rejected() {
    let (server, client) = pair("early", "laptop");
    let host = listen(&server);
    let (_, mut tls, _) = open_client(&client, &AtomicBool::new(false), protocol::OPEN).unwrap();
    let mut early = challenge(&mut tls);
    assert_eq!(early[20], 0);
    assert!(host.approve());
    early[37] = 3;
    respond(&mut tls, &early);
    released(&host, 0);
}

#[test]
#[ignore = "disposable loopback runner only"]
fn replay_partial_loss_and_revocation_during_a_round_release_without_mutation() {
    for case in ["replay", "partial", "during", "stop"] {
        let (server, client) = pair(case, "laptop");
        let host = listen(&server);
        let (_, mut tls, _) =
            open_client(&client, &AtomicBool::new(false), protocol::OPEN).unwrap();
        let pending = challenge(&mut tls);
        assert!(host.approve());
        respond(&mut tls, &pending);
        let mut old = challenge(&mut tls);
        assert_eq!(old[20], 1);
        old[37] = 3;
        respond(&mut tls, &old);
        assert!(until(&host, On, 1).a);
        let mut next = challenge(&mut tls);
        next[37] = 2;
        match case {
            "replay" => respond(&mut tls, &old),
            "partial" => respond(&mut tls, &next[..37]),
            "during" => {
                assert!(matches!(
                    review(&server, Role::Host, |_| true),
                    Ok(Change::Revoked)
                ));
                respond(&mut tls, &next);
            }
            "stop" => host.stop(),
            _ => unreachable!(),
        }
        released(&host, 1);
        assert_eq!(host.poll().position, 0);
    }
}

#[test]
#[ignore = "disposable loopback runner only"]
fn busy_approval_files_fail_closed_without_waiting_for_unlock() {
    let (server, client) = pair("busy", "laptop");
    let hold_lock = |dir: &Path| {
        let lock = fs::File::options()
            .read(true)
            .write(true)
            .open(dir.join("pair.lock"))
            .unwrap();
        lock.lock().unwrap();
        lock
    };

    let lock = hold_lock(&client);
    let host = listen(&server);
    let laptop = Trial::start(Role::Laptop, client.clone()).unwrap();
    // Bound the test itself even if a future regression blocks Drop on join.
    let start = Instant::now();
    while laptop.poll().phase != Ended && start.elapsed() < Duration::from_secs(2) {
        thread::sleep(Duration::from_millis(5));
    }
    let stopped = laptop.poll().phase == Ended;
    drop(lock);
    assert!(stopped);
    assert_eq!(host.poll().phase, Listening);
    drop(host);

    let (host, laptop) = hold(&server, &client);
    let lock = hold_lock(&server);
    released(&host, 3);
    until(&laptop, Ended, 0);
    drop(lock);
}
