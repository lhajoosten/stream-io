//! No arguments, device profiles, hardware or network beyond the optional
//! loopback-only feature. Simulate the local owner decisions.
use super::*;
use crate::{Change, enrollment::fingerprint, review};
use ring::rand::{SecureRandom, SystemRandom};
use std::fs;

// On Unix, fork can briefly share every open file description until exec,
// keeping a different test's editor or policy lock alive after it closes.
// Exclude fixture process creation while a Unix lab holds policy locks. Keep
// Windows tests parallel and exercise contention and concurrent changes inside each case.
#[cfg(unix)]
fn isolate_forks() -> std::sync::RwLockWriteGuard<'static, ()> {
    crate::TEST_FORK_ISOLATION
        .write()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

pub(super) struct Lab {
    base: PathBuf,
    #[cfg(unix)]
    _guard: std::sync::RwLockWriteGuard<'static, ()>,
}

impl Lab {
    pub(super) fn new() -> Self {
        let mut bytes = [0; 16];
        SystemRandom::new().fill(&mut bytes).unwrap();
        let base =
            std::env::temp_dir().join(format!("sio-owner-{:032x}", u128::from_be_bytes(bytes)));
        create_private(&base).unwrap();
        let lab = Self {
            base,
            #[cfg(unix)]
            _guard: isolate_forks(),
        };
        for name in ["host", "laptop"] {
            create_private(&lab.base.join(name)).unwrap();
        }
        lab
    }

    pub(super) fn begin(&self, role: Role) -> Preparation {
        let name = match role {
            Role::Host => "host",
            Role::Laptop => "laptop",
        };
        Preparation::begin(&self.base.join(name).join("Pair"), role).unwrap()
    }
}

impl Drop for Lab {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.base).unwrap();
    }
}

pub(super) fn addresses() -> Endpoints {
    #[cfg(feature = "loopback-fixture")]
    {
        let socket = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        Endpoints {
            host: socket.local_addr().unwrap(),
            client: Ipv4Addr::LOCALHOST,
        }
    }
    #[cfg(not(feature = "loopback-fixture"))]
    Endpoints {
        host: "192.168.10.1:34951".parse().unwrap(),
        client: Ipv4Addr::new(192, 168, 10, 2),
    }
}

pub(super) fn candidates(host: &Preparation, laptop: &Preparation) -> (Profile, Profile) {
    let endpoints = addresses();
    let laptop_key = identity::Laptop::new().unwrap();
    let request = laptop_key.request().unwrap();
    let (server, bundle) = identity::issue(&host.dir, endpoints, &request).unwrap();
    let client = laptop_key.finish(&laptop.dir, endpoints, &bundle).unwrap();
    assert!(server.root == client.root);
    assert!(server.identity == client.peer);
    assert!(server.peer == client.identity);
    assert!(server.key != client.key);
    (server, client)
}

#[cfg(feature = "loopback-fixture")]
pub(super) fn handshake(host: &Path, laptop: &Path) {
    use std::{
        io::{self, Write},
        sync::{atomic::AtomicBool, mpsc},
        time::Duration,
    };
    struct Waiting(mpsc::Sender<()>);
    impl Write for Waiting {
        fn write(&mut self, data: &[u8]) -> io::Result<usize> {
            Ok(data.len())
        }
        fn flush(&mut self) -> io::Result<()> {
            let _ = self.0.send(());
            Ok(())
        }
    }
    let (tx, rx) = mpsc::channel();
    std::thread::scope(|scope| {
        let server = scope.spawn(|| {
            crate::run_host(
                host,
                Duration::from_secs(5),
                &mut crate::Events::Console(&mut Waiting(tx)),
            )
        });
        rx.recv_timeout(Duration::from_secs(5)).unwrap();
        let cancel = AtomicBool::new(false);
        crate::connect(laptop, &cancel, || {
            cancel.store(true, std::sync::atomic::Ordering::Release)
        })
        .unwrap();
        server.join().unwrap().unwrap();
    });
}

#[test]
fn setup_only_opens_pinned_home_without_trial_or_profile_arguments() {
    let lab = Lab::new();
    let controls = b"mocked controls";
    let media = b"mocked synthetic codec";
    let digest = |bytes| fingerprint(bytes).replace(' ', "");
    let window = lab.base.join(WINDOW);
    fs::write(&window, controls).unwrap();
    assert!(Pinned::open(window.clone(), WINDOW, &digest(controls)[..63]).is_err());
    assert!(Pinned::open(window, "other.exe", &digest(controls)).is_err());
    assert!(installed_role(&lab.base).is_err());
    for (role, name) in [(Role::Host, "host"), (Role::Laptop, "laptop")] {
        let program = lab.base.join(codec(role));
        fs::write(&program, media).unwrap();
        assert!(installed_role(&lab.base).unwrap() == Some(role));
        let setup = Setup::new(&lab.base, role, &digest(controls), &digest(media)).unwrap();
        let cmd = &setup.command;
        assert_eq!(cmd.get_program(), lab.base.join(WINDOW));
        assert_eq!(cmd.get_current_dir(), Some(lab.base.as_path()));
        let args = cmd.get_args().collect::<Vec<_>>();
        assert_eq!(args.len(), 5);
        assert_eq!(args[0], "--home");
        assert_eq!(args[1], name);
        assert_eq!(args[2], "0");
        assert_eq!(args[3], program);
        assert_eq!(args[4], digest(media).as_str());
        assert!(Setup::new(&lab.base, role, &digest(media), &digest(media)).is_err());
        assert!(Setup::new(&lab.base, role, &digest(controls), &digest(controls)).is_err());
        drop(setup);
        fs::remove_file(program).unwrap();
    }
    let invalid = lab.base.join(codec(Role::Host));
    fs::create_dir(&invalid).unwrap();
    fs::write(lab.base.join(codec(Role::Laptop)), media).unwrap();
    assert!(installed_role(&lab.base).is_err());
    fs::remove_dir(invalid).unwrap();
    fs::write(lab.base.join("stream-io-host.exe"), b"host").unwrap();
    assert!(installed_role(&lab.base).is_err());
    fs::write(lab.base.join(codec(Role::Host)), media).unwrap();
    assert!(installed_role(&lab.base).unwrap().is_none());
}

#[test]
fn home_status_requires_live_approval_and_matching_credentials() {
    let lab = Lab::new();
    let host = lab.begin(Role::Host);
    let laptop = lab.begin(Role::Laptop);
    let (server, client) = candidates(&host, &laptop);
    for (device, profile, other) in [
        (&host, &server, Role::Laptop),
        (&laptop, &client, Role::Host),
    ] {
        let dir = &device.dir;
        let role = device.role;
        assert_eq!(pairing_status(dir, role), "unpaired");
        identity::install(device, profile).unwrap();
        assert_eq!(pairing_status(dir, role), "paired");
        assert_eq!(pairing_status(dir, other), "unavailable");
        if role == Role::Host {
            let busy = File::options()
                .read(true)
                .write(true)
                .open(dir.join("pair.lock"))
                .unwrap();
            busy.try_lock().unwrap();
            assert_eq!(pairing_status(dir, role), "unavailable");
            drop(busy);
            review(dir, role, |_| true).unwrap();
            assert_eq!(pairing_status(dir, role), "unpaired");
            assert!(profile.try_authorized(|| Ok(())).is_err());
        } else {
            save(dir, KEY, b"damaged").unwrap();
            assert_eq!(pairing_status(dir, role), "review");
        }
    }
}

#[test]
fn report_recovery_requires_current_local_approval() {
    let lab = Lab::new();
    let host = lab.begin(Role::Host);
    let laptop = lab.begin(Role::Laptop);
    let (server, client) = candidates(&host, &laptop);
    for (device, profile) in [(&host, &server), (&laptop, &client)] {
        identity::install(device, profile).unwrap();
        assert!(crate::live::collection::Pair::load(device.dir.clone(), device.role).is_ok());
        assert_eq!(
            review(&device.dir, device.role, |_| true).unwrap(),
            Change::Revoked
        );
        let error = crate::live::collection::Pair::load(device.dir.clone(), device.role)
            .err()
            .expect("revoked approval must refuse report recovery");
        assert!(matches!(
            error.downcast_ref::<crate::SessionFailure>(),
            Some(crate::SessionFailure::AuthorizationWithdrawn)
        ));
    }
}

#[cfg(feature = "loopback-fixture")]
#[test]
fn installed_window_share_authenticates_with_the_enrolled_tcp_port_occupied() {
    use crate::live::{Display, Endpoint, Failure, Share, ShareLength};
    use std::{
        cell::Cell,
        io::ErrorKind,
        net::{TcpListener, UdpSocket},
        sync::atomic::{AtomicBool, Ordering},
        thread,
        time::{Duration, Instant},
    };

    let lab = Lab::new();
    let host = lab.begin(Role::Host);
    let laptop = lab.begin(Role::Laptop);
    let blocker = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    blocker.set_nonblocking(true).unwrap();
    let endpoints = Endpoints {
        host: blocker.local_addr().unwrap(),
        client: Ipv4Addr::LOCALHOST,
    };
    let identity = identity::Laptop::new().unwrap();
    let (server, bundle) =
        identity::issue(&host.dir, endpoints, &identity.request().unwrap()).unwrap();
    let client = identity.finish(&laptop.dir, endpoints, &bundle).unwrap();
    identity::install(&host, &server).unwrap();
    identity::install(&laptop, &client).unwrap();
    let codec = b"pinned fixture, never executed";
    let encoder = lab.base.join("video-share-1440-120.exe");
    let decoder = lab.base.join("video-decode-1440-120.exe");
    for path in [&encoder, &decoder] {
        fs::write(path, codec).unwrap();
    }
    let share = || Share {
        endpoint: Endpoint::Host(
            Display::parse("0", "1", "0x2704", "00000000:0000ABCD", "DISPLAY2").unwrap(),
        ),
        executable: encoder.clone(),
        expected_sha256: crate::policy::sha256(codec),
        fixture: host.dir.clone(),
    };
    let length = ShareLength::UpTo65Minutes;

    // The fixture uses the saved port number for UDP only. A real UDP
    // conflict is reported specifically and releases the Host attempt.
    let rendezvous = UdpSocket::bind(endpoints.host).unwrap();
    let result = share().run_window_120(length, 1440, || false);
    assert_eq!(result.unwrap_err(), Failure::HostDiscoveryPortInUse);
    assert!(!host.dir.join("share.active").exists());
    rendezvous.set_nonblocking(true).unwrap();

    // Observe the normal Laptop entry point reaching discovery, then Stop
    // while no offer is available. The occupied saved TCP listener stays idle.
    let view = Share {
        endpoint: Endpoint::Laptop(0),
        executable: decoder,
        expected_sha256: crate::policy::sha256(codec),
        fixture: laptop.dir.clone(),
    };
    let queried = Cell::new(false);
    let limit = Instant::now() + Duration::from_secs(2);
    let result = view.run_window_120(length, 1440, || {
        if rendezvous.recv_from(&mut [0; 1024]).is_ok() {
            queried.set(true);
        }
        queried.get() || Instant::now() >= limit
    });
    assert!(queried.get());
    assert_eq!(result.unwrap_err(), Failure::Cancelled);
    assert!(!laptop.dir.join("share.active").exists());
    assert_eq!(blocker.accept().unwrap_err().kind(), ErrorKind::WouldBlock);
    drop(rendezvous);

    // A one-minute selection uses its own authenticated opening and can be
    // stopped after the opening succeeds, before either codec is started.
    let stopped = AtomicBool::new(false);
    thread::scope(|scope| {
        let host = scope.spawn(|| {
            share().run_window_120(ShareLength::OneMinute, 1440, || {
                stopped.load(Ordering::Acquire)
            })
        });
        let profile = Profile::load(&laptop.dir, Role::Laptop).unwrap();
        let connected = crate::open_client_while(
            profile,
            || false,
            b"H143",
            crate::ClientOptions {
                fail_on_contention: true,
                route: crate::Route::Discovery,
                control: None,
            },
        );
        assert!(connected.is_ok());
        stopped.store(true, Ordering::Release);
        assert_eq!(host.join().unwrap().unwrap_err(), Failure::Cancelled);
    });
    assert!(!host.dir.join("share.active").exists());

    // Use the real Laptop transport to verify the exact connected socket and
    // the authenticated opening, then stop before acknowledging PRE1.
    let stopped = AtomicBool::new(false);
    thread::scope(|scope| {
        let host = scope
            .spawn(|| share().run_window_120(length, 1440, || stopped.load(Ordering::Acquire)));
        let client = crate::open_client_while(
            client,
            || false,
            b"H142",
            crate::ClientOptions {
                fail_on_contention: true,
                route: crate::Route::Discovery,
                control: None,
            },
        );
        stopped.store(true, Ordering::Release);
        assert_eq!(host.join().unwrap().unwrap_err(), Failure::Cancelled);
        let (profile, tls, _) = client.unwrap();
        let connected = tls.sock.tcp.peer_addr().unwrap();
        assert_eq!(connected.ip(), endpoints.host.ip());
        assert_ne!(connected.port(), endpoints.host.port());
        assert_eq!(profile.host, endpoints.host);
    });
    assert!(!host.dir.join("share.active").exists());
    assert_eq!(pairing_status(&host.dir, Role::Host), "paired");
    assert_eq!(pairing_status(&laptop.dir, Role::Laptop), "paired");
    assert_eq!(blocker.accept().unwrap_err().kind(), ErrorKind::WouldBlock);
    assert!(UdpSocket::bind(endpoints.host).is_ok());
}

// Hand only this disposable loopback pair to the existing supervised live
// test harness. The fixture runner removes its entire temporary tree on exit.
#[cfg(feature = "loopback-fixture")]
#[test]
#[ignore = "run through the disposable fixture runner with --first-run"]
fn guided_live_fixture() {
    #[cfg(unix)]
    let _guard = isolate_forks();
    let dir = PathBuf::from(std::env::var_os("STREAM_IO_FIXTURE_ROOT").unwrap()).join("guided");
    create_private(&dir).unwrap();
    let prepare = |name, role| {
        let home = dir.join(name);
        create_private(&home).unwrap();
        Preparation::begin(&home.join("Pair"), role).unwrap()
    };
    let host = prepare("host", Role::Host);
    let laptop = prepare("laptop", Role::Laptop);
    let pin = code::generate().unwrap();
    let listener = std::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let client = std::net::TcpStream::connect(listener.local_addr().unwrap()).unwrap();
    let (server, _) = listener.accept().unwrap();
    drop(listener);
    let cancel = std::sync::atomic::AtomicBool::new(false);
    let end = std::time::Instant::now() + std::time::Duration::from_secs(10);
    std::thread::scope(|scope| {
        let pc = scope.spawn(|| {
            code::pair(
                &host,
                server,
                &pin,
                code::PairWindow {
                    deadline: end,
                    cancel: &cancel,
                },
                |_| true,
            )
        });
        code::pair(
            &laptop,
            client,
            &pin,
            code::PairWindow {
                deadline: end,
                cancel: &cancel,
            },
            |_| true,
        )
        .unwrap();
        pc.join().unwrap().unwrap();
    });
}

#[test]
fn concurrent_approval_never_overwrites_an_active_profile() {
    let lab = Lab::new();
    let host = lab.begin(Role::Host);
    let laptop = lab.begin(Role::Laptop);
    assert!(Preparation::begin(&host.dir, Role::Host).is_err());
    let (_, proposed) = candidates(&host, &laptop);
    let (_, other) = candidates(&host, &laptop);
    // Simulate an earlier approval winning while the owner compares
    // safety numbers. The stale attempt must leave it untouched.
    identity::install(&laptop, &other).unwrap();
    assert!(identity::install(&laptop, &proposed).is_err());
    assert!(SavedPc::load(&laptop.dir).checked_here(&laptop.dir));
    other.try_authorized(|| Ok(())).unwrap();
    assert!(proposed.try_authorized(|| Ok(())).is_err());
}

#[test]
fn busy_policy_rejects_pairing_without_waiting_or_changing_revocation() {
    use std::{sync::mpsc, thread, time::Duration};

    let lab = Lab::new();
    let laptop = lab.begin(Role::Laptop);
    let host = lab.begin(Role::Host);
    let (old, _) = candidates(&host, &laptop);
    identity::install(&host, &old).unwrap();
    assert_eq!(
        review(&host.dir, Role::Host, |_| true).unwrap(),
        Change::Revoked
    );
    drop(host);
    let fresh = lab.begin(Role::Host);
    let (replacement, _) = candidates(&fresh, &laptop);

    let guard = File::options()
        .read(true)
        .write(true)
        .open(fresh.dir.join("pair.lock"))
        .unwrap();
    guard.try_lock().unwrap();
    let (send, receive) = mpsc::channel();
    thread::scope(|scope| {
        scope.spawn(|| {
            assert!(identity::install(&fresh, &replacement).is_err());
            // Also cover contention appearing *after* the wizard's preflight.
            assert!(policy::snapshot_with(&fresh.dir, Role::Host, policy::LockMode::Try).is_err());
            assert!(
                policy::commit_with(
                    &fresh.dir,
                    policy::CommitContext {
                        role: Role::Host,
                        mode: policy::LockMode::Try
                    },
                    fresh.before.clone(),
                    Some(&replacement),
                    || panic!("busy policy entered installer"),
                )
                .is_err()
            );
            send.send(()).unwrap();
        });
        let result = receive.recv_timeout(Duration::from_secs(2));
        drop(guard); // Release even if a regression blocked the worker.
        result.unwrap();
    });
    let saved = SavedPc::for_role(&fresh.dir, Role::Host);
    assert_eq!(saved.status(), LaptopPairing::Revoked);
    assert!(Profile::load(&fresh.dir, Role::Host).unwrap().binding() == old.binding());
    identity::install(&fresh, &replacement).unwrap();
}

// Always collect both outcomes. If the laptop fails before connecting, stop
// the host listener so diagnosis does not wait for its production budget.
#[cfg(feature = "loopback-fixture")]
fn paired_capture<T: Send, U>(
    host: impl FnOnce(&std::sync::atomic::AtomicBool) -> crate::Result<T> + Send,
    laptop: impl FnOnce() -> crate::Result<U>,
) -> (EndpointOutcome<T>, EndpointOutcome<U>, bool) {
    use std::sync::atomic::{AtomicBool, Ordering};
    let stop = AtomicBool::new(false);
    std::thread::scope(|scope| {
        let worker = scope.spawn(|| capture(|| host(&stop)));
        let client = capture(laptop);
        let host_stop_requested = !matches!(client.result, Ok(Ok(_)));
        if host_stop_requested {
            stop.store(true, Ordering::Release);
        }
        let server = worker.join().expect("capture must catch endpoint panics");
        (server, client, host_stop_requested)
    })
}

#[cfg(feature = "loopback-fixture")]
struct EndpointOutcome<T> {
    result: std::thread::Result<crate::Result<T>>,
    phase: crate::phase::Phase,
    opening: Option<crate::phase::OpeningKind>,
}

#[cfg(feature = "loopback-fixture")]
impl<T> EndpointOutcome<T> {
    fn status(&self) -> &'static str {
        match &self.result {
            Ok(Ok(_)) => "ok",
            Ok(Err(_)) => "error",
            Err(_) => "panicked",
        }
    }
}

#[cfg(feature = "loopback-fixture")]
fn capture<T>(run: impl FnOnce() -> crate::Result<T>) -> EndpointOutcome<T> {
    crate::phase::take_opening();
    crate::phase::set(crate::phase::Phase::Start);
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(run));
    let phase = crate::phase::current();
    crate::phase::clear_observer();
    let opening = crate::phase::take_opening();
    EndpointOutcome {
        result,
        phase,
        opening,
    }
}

#[cfg(feature = "loopback-fixture")]
fn paired_outcomes<T: Send, U>(
    request: &str,
    host: impl FnOnce(&std::sync::atomic::AtomicBool) -> crate::Result<T> + Send,
    laptop: impl FnOnce() -> crate::Result<U>,
) -> (T, U) {
    let (host, laptop, host_stop_requested) = paired_capture(host, laptop);
    // Never render endpoint errors: they can contain identifiers or payloads.
    let host_status = host.status();
    let laptop_status = laptop.status();
    match (host.result, laptop.result) {
        (Ok(Ok(host)), Ok(Ok(laptop))) => (host, laptop),
        _ => panic!(
            "{request}: host {host_status} at {:?}; laptop {laptop_status} at {:?}; host stop requested: {host_stop_requested}",
            host.phase, laptop.phase
        ),
    }
}

// Stop the laptop only after the real host is waiting for its opening record.
// The timeout is a deadlock guard; phase assertions, not elapsed time, decide
// whether the coordinated failure occurred at the intended boundaries.
#[cfg(feature = "loopback-fixture")]
fn assert_paired_opening_stop<T: Send, U>(
    host: impl FnOnce(&std::sync::atomic::AtomicBool) -> crate::Result<T> + Send,
    laptop: impl FnOnce(&(dyn Fn() -> bool + Sync)) -> crate::Result<U>,
    opening: crate::phase::OpeningKind,
) {
    use std::{sync::Mutex, time::Duration};
    let (ready, wait) = std::sync::mpsc::channel();
    let wait = Mutex::new(wait);
    let (server, client, stop_requested) = paired_capture(
        |stop| {
            crate::phase::observe(move |phase| {
                if phase == crate::phase::Phase::Opening {
                    let _ = ready.send(());
                }
            });
            host(stop)
        },
        || {
            laptop(&|| {
                crate::phase::current() == crate::phase::Phase::Opening
                    && wait
                        .lock()
                        .unwrap()
                        .recv_timeout(Duration::from_secs(10))
                        .is_ok()
            })
        },
    );
    assert!(matches!(client.result, Ok(Err(_))));
    assert!(matches!(server.result, Ok(Err(_))));
    assert!(stop_requested);
    assert_eq!(client.opening, Some(opening));
    assert_eq!(client.phase, crate::phase::Phase::Opening);
    assert_eq!(server.phase, crate::phase::Phase::Opening);
}

#[cfg(feature = "loopback-fixture")]
#[test]
fn paired_rate_and_recovery_report_opening_stop_phases() {
    use crate::live::{
        TestRate,
        collection::{Id, Pair, Reports},
    };
    struct Empty;
    impl Reports for Empty {
        fn missing(&self) -> crate::Result<Vec<Id>> {
            Ok(Vec::new())
        }
        fn host_report(&self, _: Id) -> crate::Result<Option<Vec<u8>>> {
            Ok(None)
        }
        fn accept(&mut self, _: Id, _: &[u8]) -> crate::Result<()> {
            Ok(())
        }
    }
    let lab = Lab::new();
    let host = lab.begin(Role::Host);
    let laptop = lab.begin(Role::Laptop);
    let (server, client) = candidates(&host, &laptop);
    identity::install(&host, &server).unwrap();
    identity::install(&laptop, &client).unwrap();
    let host = Pair::load(host.dir.clone(), Role::Host).unwrap();
    let laptop = Pair::load(laptop.dir.clone(), Role::Laptop).unwrap();
    assert_paired_opening_stop(
        |stop| host.test_request(None, || stop.load(std::sync::atomic::Ordering::Acquire)),
        |stop| laptop.test_request(Some(TestRate::High), stop),
        crate::phase::OpeningKind::TestRequest,
    );
    assert_paired_opening_stop(
        |stop| {
            host.recover(&mut Empty, || {
                stop.load(std::sync::atomic::Ordering::Acquire)
            })
        },
        |stop| laptop.recover(&mut Empty, stop),
        crate::phase::OpeningKind::Recovery,
    );
}

#[cfg(feature = "loopback-fixture")]
#[test]
fn paired_reports_retry_only_requested_attempts_after_reopening() {
    use crate::live::collection::{Id, Pair, Reports};
    struct Cache(Vec<Id>);
    impl Reports for Cache {
        fn offered(&self) -> crate::Result<Vec<Id>> {
            Ok(self.0.clone())
        }
        fn wanted(&self, offered: &[Id]) -> crate::Result<Vec<Id>> {
            Ok(offered
                .iter()
                .copied()
                .filter(|id| !self.0.contains(id))
                .collect())
        }
        fn retained(&self, id: Id) -> crate::Result<Vec<u8>> {
            self.host_report(id)?.ok_or("missing".into())
        }
        fn recovered(&mut self, id: Id, data: &[u8]) -> crate::Result<()> {
            self.accept(id, data)
        }
        fn missing(&self) -> crate::Result<Vec<Id>> {
            Ok(vec![[1; 16], [2; 16], [3; 16]])
        }
        fn host_report(&self, id: Id) -> crate::Result<Option<Vec<u8>>> {
            Ok(self.0.contains(&id).then(|| vec![id[0]; 250_000]))
        }
        fn accept(&mut self, id: Id, data: &[u8]) -> crate::Result<()> {
            assert!(data == vec![id[0]; 250_000], "incorrect report content");
            self.0.push(id);
            Ok(())
        }
    }
    let lab = Lab::new();
    let host = lab.begin(Role::Host);
    let laptop = lab.begin(Role::Laptop);
    let (server, client) = candidates(&host, &laptop);
    identity::install(&host, &server).unwrap();
    identity::install(&laptop, &client).unwrap();
    let host = Pair::load(host.dir.clone(), Role::Host).unwrap();
    let laptop = Pair::load(laptop.dir.clone(), Role::Laptop).unwrap();
    let mut stored = Cache(vec![[1; 16], [3; 16], [4; 16]]);
    let mut received = Cache(vec![]);
    assert!(host.sync(&mut stored, || true).is_err());
    paired_outcomes(
        "report sync",
        |stop| {
            host.sync(&mut stored, || {
                stop.load(std::sync::atomic::Ordering::Acquire)
            })
        },
        || laptop.sync(&mut received, || false),
    );
    assert_eq!(received.0, vec![[1; 16], [3; 16]]);
    stored.0.push([2; 16]);
    paired_outcomes(
        "report recovery",
        |stop| {
            host.recover(&mut stored, || {
                stop.load(std::sync::atomic::Ordering::Acquire)
            })
        },
        || laptop.recover(&mut received, || false),
    );
    assert_eq!(received.0, vec![[1; 16], [3; 16], [4; 16], [2; 16]]);
    // Fail before the automatic request is sent, after a real opening.
    struct FailingMissing;
    impl Reports for FailingMissing {
        fn missing(&self) -> crate::Result<Vec<Id>> {
            Err("private fixture error".into())
        }
        fn host_report(&self, _: Id) -> crate::Result<Option<Vec<u8>>> {
            Ok(None)
        }
        fn accept(&mut self, _: Id, _: &[u8]) -> crate::Result<()> {
            Ok(())
        }
    }
    let (server, client, _) = paired_capture(
        |stop| {
            host.sync(&mut stored, || {
                stop.load(std::sync::atomic::Ordering::Acquire)
            })
        },
        || laptop.sync(&mut FailingMissing, || false),
    );
    assert!(matches!(server.result, Ok(Err(_))));
    assert_eq!(server.phase, crate::phase::Phase::Exchange);
    assert!(matches!(client.result, Ok(Err(_))));
    assert_eq!(client.phase, crate::phase::Phase::Exchange);
    // A real recovery opening followed by a controlled report-store failure
    // must attribute the failure to the exchange, without exposing its error.
    struct FailingOffer;
    impl Reports for FailingOffer {
        fn offered(&self) -> crate::Result<Vec<Id>> {
            Err("private fixture error".into())
        }
        fn missing(&self) -> crate::Result<Vec<Id>> {
            Ok(Vec::new())
        }
        fn host_report(&self, _: Id) -> crate::Result<Option<Vec<u8>>> {
            Ok(None)
        }
        fn accept(&mut self, _: Id, _: &[u8]) -> crate::Result<()> {
            Ok(())
        }
    }
    let (server, client, _) = paired_capture(
        |stop| {
            host.recover(&mut FailingOffer, || {
                stop.load(std::sync::atomic::Ordering::Acquire)
            })
        },
        || laptop.recover(&mut received, || false),
    );
    assert!(matches!(server.result, Ok(Err(_))));
    assert_eq!(server.phase, crate::phase::Phase::Exchange);
    assert!(matches!(client.result, Ok(Err(_))));
    assert_eq!(client.phase, crate::phase::Phase::Exchange);
}

#[cfg(feature = "loopback-fixture")]
#[test]
fn paired_tests_change_rate_without_repairing_and_honor_stop() {
    use crate::live::{TestRate, collection::Pair};
    let lab = Lab::new();
    let host = lab.begin(Role::Host);
    let laptop = lab.begin(Role::Laptop);
    let (server, client) = candidates(&host, &laptop);
    identity::install(&host, &server).unwrap();
    identity::install(&laptop, &client).unwrap();
    let host = Pair::load(host.dir.clone(), Role::Host).unwrap();
    let laptop = Pair::load(laptop.dir.clone(), Role::Laptop).unwrap();
    assert!(host.test_request(Some(TestRate::High), || false).is_err());
    assert!(laptop.test_request(None, || false).is_err());
    for (index, rate) in [TestRate::Standard, TestRate::High, TestRate::Standard]
        .into_iter()
        .enumerate()
    {
        let phase = match rate {
            TestRate::Standard => format!("standard rate request {}", index + 1),
            TestRate::High => format!("high rate request {}", index + 1),
        };
        let (ready, requested) = paired_outcomes(
            &phase,
            |stop| host.test_request(None, || stop.load(std::sync::atomic::Ordering::Acquire)),
            || laptop.test_request(Some(rate), || false),
        );
        assert_eq!(requested.rate(), rate);
        assert_eq!(ready.rate(), rate);
    }
    assert!(host.test_request(None, || true).is_err());
}

// Opt-in disposable loopback evidence. The test request is not a displayed frame;
// only client-side completion boundaries from one clock are exported.
#[cfg(feature = "loopback-fixture")]
#[test]
#[ignore = "writes a disposable startup scorer fixture when explicitly requested"]
fn startup_scorer_loopback_fixture() {
    use crate::live::{TestRate, collection::Pair};
    use std::{cell::RefCell, rc::Rc, time::Instant};

    let lab = Lab::new();
    let host = lab.begin(Role::Host);
    let laptop = lab.begin(Role::Laptop);
    let (server, client) = candidates(&host, &laptop);
    identity::install(&host, &server).unwrap();
    identity::install(&laptop, &client).unwrap();
    let host = Pair::load(host.dir.clone(), Role::Host).unwrap();
    let laptop = Pair::load(laptop.dir.clone(), Role::Laptop).unwrap();
    let events = Rc::new(RefCell::new(Vec::new()));
    let recorded = Rc::clone(&events);
    let start = Instant::now();
    let (server, client, stop_requested) = paired_capture(
        |stop| host.test_request(None, || stop.load(std::sync::atomic::Ordering::Acquire)),
        || {
            crate::phase::observe(move |phase| {
                // The bounded phase vocabulary is all that leaves the observer.
                let mut events = recorded.borrow_mut();
                assert!(events.len() < 32);
                events.push((phase, start.elapsed().as_nanos()));
            });
            laptop.test_request(Some(TestRate::High), || false)
        },
    );
    assert!(matches!(server.result, Ok(Ok(_))));
    assert!(matches!(client.result, Ok(Ok(_))));
    assert!(!stop_requested);
    assert_eq!(client.opening, Some(crate::phase::OpeningKind::TestRequest));
    let events = events.borrow();
    let time = |phase| {
        let values = events
            .iter()
            .filter(|(p, _)| *p == phase)
            .collect::<Vec<_>>();
        assert_eq!(values.len(), 1, "expected one completion for {phase:?}");
        u64::try_from(values[0].1).unwrap()
    };
    use crate::phase::Phase;
    let discovery = time(Phase::DiscoveryComplete);
    let tcp = time(Phase::TcpComplete);
    let authentication = time(Phase::AuthenticationComplete);
    assert!(events.iter().any(|(phase, _)| *phase == Phase::Opening));
    assert!(discovery <= tcp && tcp <= authentication);
    let end = u64::try_from(start.elapsed().as_nanos()).unwrap();
    if let Some(destination) = std::env::var_os("STREAM_IO_STARTUP_FIXTURE") {
        let json = format!(
            "{{\"bitrate_mbps\":120,\"scope\":\"simulated\",\"attempts\":[{{\"id\":0,\"group\":\"cold\",\"outcome\":\"incomplete\",\"approval\":\"unknown\",\"unexpected_retries\":null,\"unexpected_timeouts\":null,\"single_clock\":true,\"saved_pair\":true,\"display_qualified\":null,\"markers\":{{\"connect\":0,\"discovery\":{discovery},\"tcp\":{tcp},\"authentication\":{authentication},\"approval_start\":null,\"approval_end\":null,\"helper\":null,\"decode\":null,\"display\":null,\"end\":{end}}}}}]}}"
        );
        fs::write(destination, json).unwrap();
    }
}

#[cfg(feature = "loopback-fixture")]
#[test]
fn saved_pair_opening_distinguishes_refused_tcp_from_failed_authentication() {
    use std::{net::TcpListener, time::Duration};
    let lab = Lab::new();
    let host = lab.begin(Role::Host);
    let laptop = lab.begin(Role::Laptop);
    let (_, client) = candidates(&host, &laptop);
    identity::install(&laptop, &client).unwrap();
    let open = || {
        let profile = Profile::load(&laptop.dir, Role::Laptop)?;
        crate::open_client_while(
            profile,
            || false,
            b"TS01",
            crate::ClientOptions {
                fail_on_contention: true,
                route: crate::Route::Saved,
                control: None,
            },
        )
    };
    // Reserve the selected port and release it immediately before the dial.
    let listener = TcpListener::bind(client.host).unwrap();
    drop(listener);
    let refused = capture(&open);
    assert!(matches!(refused.result, Ok(Err(_))));
    assert_eq!(
        refused.opening,
        Some(crate::phase::OpeningKind::TestRequest)
    );
    assert_eq!(refused.phase, crate::phase::Phase::Tcp);

    let listener = TcpListener::bind(client.host).unwrap();
    listener.set_nonblocking(true).unwrap();
    std::thread::scope(|scope| {
        let peer = scope.spawn(|| {
            let deadline = std::time::Instant::now() + Duration::from_secs(5);
            loop {
                match listener.accept() {
                    Ok((socket, _)) => {
                        drop(socket);
                        return true;
                    }
                    Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                        if std::time::Instant::now() >= deadline {
                            return false;
                        }
                        std::thread::sleep(Duration::from_millis(10));
                    }
                    Err(_) => return false,
                }
            }
        });
        let rejected = capture(open);
        assert!(matches!(rejected.result, Ok(Err(_))));
        assert_eq!(
            rejected.opening,
            Some(crate::phase::OpeningKind::TestRequest)
        );
        assert_eq!(rejected.phase, crate::phase::Phase::Authentication);
        assert!(peer.join().unwrap(), "peer did not accept the connection");
    });
}
