//! No arguments, device profiles, hardware or network beyond the optional
//! loopback-only feature. Simulate the local owner decisions.
use super::*;
use crate::{Change, enrollment::fingerprint, review};
use ring::rand::{SecureRandom, SystemRandom};
use std::fs;

// On Unix, fork can briefly share every open file description until exec,
// keeping a different test's editor or policy lock alive after it closes.
// Isolate only Unix fixtures from one another. Keep Windows tests parallel
// and exercise actual lock contention and concurrent changes inside each case.
#[cfg(unix)]
fn isolate_forks() -> std::sync::MutexGuard<'static, ()> {
    static LAB: std::sync::Mutex<()> = std::sync::Mutex::new(());
    LAB.lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

pub(super) struct Lab {
    base: PathBuf,
    #[cfg(unix)]
    _guard: std::sync::MutexGuard<'static, ()>,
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

#[cfg(feature = "loopback-fixture")]
#[test]
fn installed_host_share_reports_a_conflict_on_the_enrolled_port() {
    use crate::live::{Display, Endpoint, Failure, Share, ShareLength};
    use std::net::TcpListener;

    let lab = Lab::new();
    let host = lab.begin(Role::Host);
    let blocker = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let endpoints = Endpoints {
        host: blocker.local_addr().unwrap(),
        client: Ipv4Addr::LOCALHOST,
    };
    let laptop = identity::Laptop::new().unwrap();
    let (profile, _) = identity::issue(&host.dir, endpoints, &laptop.request().unwrap()).unwrap();
    identity::install(&host, &profile).unwrap();
    let codec = b"pinned fixture, never executed";
    let executable = lab.base.join("video-share-1440-120.exe");
    fs::write(&executable, codec).unwrap();
    let share = Share {
        endpoint: Endpoint::Host(
            Display::parse("0", "1", "0x2704", "00000000:0000ABCD", "DISPLAY2").unwrap(),
        ),
        executable,
        expected_sha256: crate::policy::sha256(codec),
        fixture: host.dir.clone(),
    };

    let result = share.run_window_120(ShareLength::UpTo65Minutes, 1440, || false);
    assert_eq!(result.unwrap_err(), Failure::HostPortInUse);
    assert!(!host.dir.join("share.active").exists());
    assert_eq!(pairing_status(&host.dir, Role::Host), "paired");
    drop(blocker);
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
        let pc = scope.spawn(|| code::pair(&host, server, &pin, end, &cancel, |_| true));
        code::pair(&laptop, client, &pin, end, &cancel, |_| true).unwrap();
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
                    Role::Host,
                    fresh.before.clone(),
                    Some(&replacement),
                    policy::LockMode::Try,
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
