//! Run with the fixture runner in tests/runner. This build cannot bind private LAN addresses.
#![cfg(feature = "loopback-fixture")]

use std::{
    fs,
    io::{BufRead, BufReader},
    net::{Ipv4Addr, TcpListener},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::atomic::{AtomicBool, Ordering},
    thread,
    time::{Duration, Instant},
};
use stream_io_native_session::{Change, Role, connect, review};

#[cfg(feature = "setup-test")]
#[path = "owned_pair/setup.rs"]
mod setup;

#[cfg(feature = "live-test")]
#[path = "owned_pair/live.rs"]
mod live;

#[path = "owned_pair/host.rs"]
mod host;

#[path = "owned_pair/progress.rs"]
mod progress;

#[path = "owned_pair/saved_pc.rs"]
mod saved_pc;

#[path = "owned_pair/video.rs"]
mod video;

fn fixtures() -> PathBuf {
    std::env::var_os("STREAM_IO_FIXTURE_ROOT").unwrap().into()
}

fn port() -> u16 {
    TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

fn profile(name: &str, local: &str, peer: &str, port: u16) -> PathBuf {
    let dir = fixtures().join(name);
    fs::create_dir(&dir).unwrap();
    for (from, to) in [
        ("root".to_owned(), "root.der"),
        (local.to_owned(), "identity.der"),
        (format!("{local}-key"), "identity-key.der"),
        (peer.to_owned(), "peer.der"),
    ] {
        fs::copy(fixtures().join(format!("{from}.der")), dir.join(to)).unwrap();
    }
    fs::write(dir.join("host-address.txt"), format!("127.0.0.1:{port}")).unwrap();
    fs::write(dir.join("client-ip.txt"), "127.0.0.1").unwrap();
    dir
}

fn check_approval(dir: &Path, prompt: &str) {
    assert!(prompt.starts_with("Approve"));
    for file in ["identity.der", "peer.der", "root.der"] {
        let hash = ring::digest::digest(&ring::digest::SHA256, &fs::read(dir.join(file)).unwrap());
        let expected: String = hash.as_ref().iter().map(|b| format!("{b:02X}")).collect();
        assert!(prompt.replace(' ', "").contains(&expected));
    }
    assert!(prompt.contains(&fs::read_to_string(dir.join("host-address.txt")).unwrap()));
}

fn approve(dir: &Path, role: Role) {
    let result = review(dir, role, |prompt| {
        check_approval(dir, prompt);
        true
    });
    assert!(matches!(result, Ok(Change::Approved)));
}

fn pair(case: &str) -> (PathBuf, PathBuf) {
    let port = port();
    let host = profile(&format!("{case}-server"), "host", "laptop", port);
    let client = profile(&format!("{case}-client"), "laptop", "host", port);
    approve(&host, Role::Host);
    approve(&client, Role::Laptop);
    (host, client)
}

fn host_command(dir: &Path, seconds: u8) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_stream-io-host"));
    command
        .arg(dir)
        .arg(seconds.to_string())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    command
}

struct Host(Child);

impl Host {
    fn start(dir: &Path) -> Self {
        Self::launch(&mut host_command(dir, 5))
    }

    fn launch(command: &mut Command) -> Self {
        let mut host = Self(command.spawn().unwrap());
        let mut ready = String::new();
        BufReader::new(host.0.stdout.as_mut().unwrap())
            .read_line(&mut ready)
            .unwrap();
        assert!(ready.starts_with("listener open"));
        host
    }

    fn finish(mut self, success: bool) {
        let start = Instant::now();
        loop {
            if let Some(status) = self.0.try_wait().unwrap() {
                assert_eq!(status.success(), success);
                break;
            }
            assert!(
                start.elapsed() < Duration::from_secs(4),
                "host failed to terminate"
            );
            thread::sleep(Duration::from_millis(10));
        }
    }
}

impl Drop for Host {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn denied_before_listen(dir: &Path) {
    let output = host_command(dir, 1).output().unwrap();
    assert!(!output.status.success());
    assert!(output.stdout.is_empty());
}

fn denied_client(dir: &Path) {
    assert!(
        connect(dir, &AtomicBool::new(false), || panic!(
            "unexpected admission"
        ))
        .is_err()
    );
}

fn session(host: &Path, client: &Path) {
    let server = Host::start(host);
    let cancel = AtomicBool::new(false);
    let result = thread::scope(|scope| {
        connect(client, &cancel, || {
            scope.spawn(|| {
                thread::sleep(Duration::from_millis(200));
                cancel.store(true, Ordering::Release);
            });
        })
    });
    assert!(result.is_ok() && cancel.load(Ordering::Acquire));
    server.finish(true);
}

#[test]
#[ignore = "disposable loopback runner only"]
fn clean_close_reconnect_and_bounded_listener() {
    let (host, client) = pair("clean");
    session(&host, &client);
    session(&host, &client);
    let result = host_command(&host, 1).output().unwrap();
    assert!(!result.status.success());
    assert!(result.stdout.starts_with(b"listener open"));
    session(&host, &client);
}

#[test]
#[ignore = "disposable loopback runner only"]
fn explicit_approval_and_fail_closed_files() {
    let host = profile("approval", "host", "laptop", port());
    denied_before_listen(&host);
    assert_eq!(
        review(&host, Role::Host, |_| false).ok(),
        Some(Change::Declined)
    );
    denied_before_listen(&host);
    assert!(review(&host, Role::Laptop, |_| panic!()).is_err());
    let path = host.join("peer.der");
    for name in ["host", "expired", "dual", "foreign"] {
        fs::copy(fixtures().join(format!("{name}.der")), &path).unwrap();
        assert!(review(&host, Role::Host, |_| panic!()).is_err());
    }
    #[cfg(windows)]
    {
        fs::copy(fixtures().join("wrong-key-usage.der"), &path).unwrap();
        assert!(review(&host, Role::Host, |_| panic!()).is_err());
    }
    fs::remove_file(&path).unwrap();
    denied_before_listen(&host);
    fs::copy(fixtures().join("laptop.der"), &path).unwrap();
    assert!(
        review(&host, Role::Host, |_| {
            fs::copy(fixtures().join("alternate-laptop.der"), &path).unwrap();
            true
        })
        .is_err()
    );
    denied_before_listen(&host);
    approve(&host, Role::Host);
    fs::copy(fixtures().join("laptop.der"), &path).unwrap();
    denied_before_listen(&host);
    fs::copy(fixtures().join("alternate-laptop.der"), &path).unwrap();
    let endpoint = host.join("host-address.txt");
    let address = fs::read(&endpoint).unwrap();
    for ip in ["127.0.0.1:0", "127.0.0.2:1", "10.0.0.1:123", "0.0.0.0:1"] {
        fs::write(&endpoint, ip).unwrap();
        denied_before_listen(&host);
    }
    fs::write(&endpoint, &address).unwrap();
    let invalid_port = port();
    let changed = format!("127.0.0.1:{invalid_port}");
    if changed.as_bytes() != fs::read(&endpoint).unwrap() {
        fs::write(&endpoint, changed).unwrap();
        denied_before_listen(&host);
        fs::write(&endpoint, &address).unwrap();
    }
    let policy = host.join("pair.policy");
    for value in ["", "unsupported-v2"] {
        fs::write(&policy, value).unwrap();
        assert!(review(&host, Role::Host, |_| panic!()).is_err());
        denied_before_listen(&host);
    }
    fs::remove_file(policy).unwrap();
    denied_before_listen(&host);
    let wrong = profile("wrong-san-profile", "laptop", "wrong-san", port());
    assert!(review(&wrong, Role::Laptop, |_| panic!()).is_err());
}

#[test]
#[ignore = "disposable loopback runner only"]
fn exact_pin_required_on_both_sides() {
    for (case, expected, actual) in [
        ("bad-server", "alternate-host", "laptop"),
        ("bad-client", "host", "alternate-laptop"),
    ] {
        let port = port();
        let host = profile(&format!("{case}-host"), "host", "laptop", port);
        let client = profile(&format!("{case}-laptop"), actual, expected, port);
        approve(&host, Role::Host);
        approve(&client, Role::Laptop);
        let server = Host::start(&host);
        denied_client(&client);
        server.finish(false);
    }
}

#[test]
#[ignore = "disposable loopback runner only"]
fn revoke_held_session_restart_rotate_and_reject_old_key() {
    let (host, client) = pair("rotate");
    let server = Host::start(&host);
    let mut revoked = false;
    assert!(
        connect(&client, &AtomicBool::new(false), || {
            revoked = matches!(review(&host, Role::Host, |_| true), Ok(Change::Revoked));
        })
        .is_err()
    );
    assert!(revoked);
    server.finish(false);
    denied_before_listen(&host);
    let peer = host.join("peer.der");
    for name in ["laptop", "reissued"] {
        fs::copy(fixtures().join(format!("{name}.der")), &peer).unwrap();
        assert!(review(&host, Role::Host, |_| true).is_err());
    }
    let fresh = port();
    fs::copy(fixtures().join("alternate-laptop.der"), &peer).unwrap();
    fs::write(host.join("host-address.txt"), format!("127.0.0.1:{fresh}")).unwrap();
    approve(&host, Role::Host);
    let replacement = profile("new-client", "alternate-laptop", "host", fresh);
    approve(&replacement, Role::Laptop);
    session(&host, &replacement);
    let old = profile("old-client", "laptop", "host", fresh);
    approve(&old, Role::Laptop);
    let server = Host::start(&host);
    denied_client(&old);
    server.finish(false);
}

#[test]
#[ignore = "disposable loopback runner only"]
fn failed_revocation_fences_worker_and_can_be_retried() {
    let (host, client) = pair("failure");
    let server = Host::start(&host);
    let mut injected = false;
    let committed = fs::read(host.join("pair.policy")).unwrap();
    let pending = host.join("pair.next");
    assert!(
        connect(&client, &AtomicBool::new(false), || {
            fs::create_dir(&pending).unwrap();
            injected = review(&host, Role::Host, |_| true).is_err();
        })
        .is_err()
    );
    assert!(injected);
    server.finish(false);
    assert!(committed == fs::read(host.join("pair.policy")).unwrap());
    denied_before_listen(&host);
    fs::remove_dir(&pending).unwrap();
    assert!(matches!(
        review(&host, Role::Host, |_| true),
        Ok(Change::Revoked)
    ));
    denied_before_listen(&host);
}

#[test]
#[ignore = "disposable loopback runner only"]
fn laptop_can_revoke_while_connected() {
    let (host, client) = pair("forget");
    let server = Host::start(&host);
    let mut revoked = false;
    assert!(
        connect(&client, &AtomicBool::new(false), || {
            revoked = matches!(review(&client, Role::Laptop, |_| true), Ok(Change::Revoked));
        })
        .is_err()
    );
    assert!(revoked);
    server.finish(false);
    let server = Host::start(&host);
    denied_client(&client);
    // Still listening, so a valid laptop can connect without restarting.
    let other = profile("same-laptop", "laptop", "host", 1);
    fs::copy(
        host.join("host-address.txt"),
        other.join("host-address.txt"),
    )
    .unwrap();
    approve(&other, Role::Laptop);
    let cancel = AtomicBool::new(false);
    assert!(connect(&other, &cancel, || cancel.store(true, Ordering::Release)).is_ok());
    server.finish(true);
}

#[test]
#[ignore = "disposable loopback runner only"]
fn late_confirmation_never_restores_revoked_state() {
    let host = profile("late", "host", "laptop", port());
    assert!(
        review(&host, Role::Host, |_| {
            approve(&host, Role::Host);
            assert!(matches!(
                review(&host, Role::Host, |_| true),
                Ok(Change::Revoked)
            ));
            true
        })
        .is_err()
    );
    denied_before_listen(&host);
    assert!(review(&host, Role::Host, |_| true).is_err());
}

#[test]
#[ignore = "disposable loopback runner only"]
fn client_certificate_required_for_admission() {
    use rustls::{
        ClientConfig, ClientConnection, RootCertStore, StreamOwned, pki_types::ServerName,
    };
    use std::{io::Read, net::TcpStream, sync::Arc};
    let (host, _) = pair("missing");
    let server = Host::start(&host);
    let mut roots = RootCertStore::empty();
    roots
        .add(fs::read(host.join("root.der")).unwrap().into())
        .unwrap();
    let config = ClientConfig::builder_with_protocol_versions(&[&rustls::version::TLS13])
        .with_root_certificates(roots)
        .with_no_client_auth();
    let name = ServerName::IpAddress(Ipv4Addr::LOCALHOST.into());
    let client = ClientConnection::new(Arc::new(config), name).unwrap();
    let endpoint: std::net::SocketAddr = fs::read_to_string(host.join("host-address.txt"))
        .unwrap()
        .parse()
        .unwrap();
    assert!(endpoint.ip().is_loopback());
    let tcp = TcpStream::connect_timeout(&endpoint, Duration::from_secs(2)).unwrap();
    tcp.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
    let mut tls = StreamOwned::new(client, tcp);
    assert!(!matches!(tls.read(&mut [0; 1]), Ok(1)));
    server.finish(false);
}
