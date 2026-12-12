//! No arguments, device profiles, hardware or network beyond the optional
//! loopback-only feature. Replace only the UI choices and manual public copy.
use super::*;
use crate::{Change, review};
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

struct Lab {
    base: PathBuf,
    #[cfg(unix)]
    _guard: std::sync::MutexGuard<'static, ()>,
}

impl Lab {
    fn new() -> Self {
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

    fn begin(&self, role: Role) -> Preparation {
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

fn openssl() -> Pinned {
    #[cfg(windows)]
    let path = credentials::installation().expect("native OpenSSL 3 install required");
    #[cfg(unix)]
    let path = PathBuf::from("/usr/bin/openssl");
    // Disposable tests only. The desktop path always requires independent pins.
    let pin = fingerprint(&fs::read(&path).unwrap()).replace(' ', "");
    let name = path.file_name().unwrap().to_str().unwrap();
    assert!(Pinned::open(path.clone(), name, &"0".repeat(64)).is_err());
    assert!(Pinned::open(path.clone(), name, &pin[..63]).is_err());
    assert!(Pinned::open(path.clone(), "other.exe", &pin).is_err());
    Pinned::open(path.clone(), name, &pin).unwrap()
}

fn addresses() -> Endpoints {
    #[cfg(feature = "loopback-fixture")]
    {
        let socket = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        Endpoints::parse(&socket.local_addr().unwrap().to_string(), "127.0.0.1").unwrap()
    }
    #[cfg(not(feature = "loopback-fixture"))]
    Endpoints::parse("192.168.10.1:34951", "192.168.10.2").unwrap()
}

fn exchange(host: &Preparation, laptop: &Preparation, endpoints: Endpoints) {
    let tool = openssl();
    assert!(laptop.prepare(&tool, endpoints, |_| panic!()).unwrap());
    let digest = laptop.export().unwrap().unwrap();
    assert_eq!(digest.split_whitespace().count(), 8);
    assert_eq!(fs::read_dir(&laptop.exchange).unwrap().count(), 1);
    let csr = read(&laptop.exchange, REQUEST).unwrap();
    fs::write(host.exchange.join(REQUEST), &csr).unwrap();
    assert!(!host.prepare(&tool, endpoints, |_| false).unwrap());
    assert!(host.resume().is_err());
    assert!(
        host.prepare(&tool, endpoints, |display| display == digest)
            .unwrap()
    );
    assert_eq!(host.export().unwrap(), None);
    assert_eq!(fs::read_dir(&host.exchange).unwrap().count(), 4);
    for name in [HOST, ROOT, LAPTOP] {
        fs::write(
            laptop.exchange.join(name),
            read(&host.exchange, name).unwrap(),
        )
        .unwrap();
    }
    for device in [host, laptop] {
        assert!(!device.exchange.join(KEY).exists());
        assert!(!device.dir.join(KEY).exists());
        assert!(fs::read_dir(&device.dir).unwrap().all(|item| {
            !item
                .unwrap()
                .file_name()
                .to_string_lossy()
                .starts_with("issuer-")
        }));
    }
}

#[test]
#[ignore = "requires a native OpenSSL 3 installation"]
fn cancel_resume_both_roles_confirm_matching_full_fingerprints_and_forget() {
    let lab = Lab::new();
    let endpoints = addresses();
    {
        let host = lab.begin(Role::Host);
        let laptop = lab.begin(Role::Laptop);
        assert!(Preparation::begin(&host.dir, Role::Host).is_err());
        exchange(&host, &laptop, endpoints);
        for device in [&host, &laptop] {
            assert!(!device.review(|_| false).unwrap());
            assert!(
                policy::snapshot(&device.dir, device.role)
                    .unwrap()
                    .is_none()
            );
        }
    }
    let host = lab.begin(Role::Host);
    let laptop = lab.begin(Role::Laptop);
    let mut comparison = String::new();
    for device in [&host, &laptop] {
        assert!(
            device
                .review(|prompt| {
                    let public = prompt.split_once("Gaming PC (server)").unwrap().1;
                    assert!(public.contains(&endpoints.host.to_string()));
                    assert!(public.contains(&endpoints.client.to_string()));
                    assert_eq!(
                        public
                            .lines()
                            .filter(|line| line.split_whitespace().count() == 8)
                            .count(),
                        3
                    );
                    if comparison.is_empty() {
                        comparison = public.to_owned();
                    }
                    public == comparison
                })
                .unwrap()
        );
        let approved = SavedPc::for_role(&device.dir, device.role);
        assert!(approved.checked_here(&device.dir));
        assert!(approved.saved_playback(&device.dir).is_none());
        assert!(!device.dir.join("laptop.lock").exists());
        assert!(!device.pending.join(KEY).exists());
    }
    #[cfg(feature = "loopback-fixture")]
    handshake(&host.dir, &laptop.dir);
    let saved = SavedPc::load(&laptop.dir);
    assert!(saved.forget(&laptop.dir, |_| true).unwrap());
    assert!(!saved.checked_here(&laptop.dir));
    assert!(host.resume().is_err());
    assert!(laptop.resume().is_err());
    assert!(review(&laptop.dir, Role::Laptop, |_| true).is_err());
    assert_eq!(SavedPc::load(&laptop.dir).status(), LaptopPairing::Revoked);
    assert!(SavedPc::for_role(&host.dir, Role::Host).checked_here(&host.dir));
}

#[test]
#[ignore = "requires a native OpenSSL 3 installation"]
fn altered_requests_roles_addresses_and_changed_files_fail_closed() {
    let lab = Lab::new();
    let host = lab.begin(Role::Host);
    let laptop = lab.begin(Role::Laptop);
    let endpoints = addresses();
    let tool = openssl();
    fs::write(host.exchange.join(REQUEST), b"malformed").unwrap();
    assert!(host.prepare(&tool, endpoints, |_| true).is_err());
    assert!(host.resume().is_err());
    exchange(&host, &laptop, endpoints);
    let leaf = read(&laptop.exchange, LAPTOP).unwrap();
    fs::write(
        laptop.exchange.join(LAPTOP),
        read(&laptop.exchange, HOST).unwrap(),
    )
    .unwrap();
    assert!(laptop.review(|_| panic!()).is_err());
    fs::write(laptop.exchange.join(LAPTOP), &leaf).unwrap();
    assert!(
        laptop
            .review(|_| {
                fs::write(laptop.exchange.join(LAPTOP), b"changed").unwrap();
                true
            })
            .is_err()
    );
    assert!(!laptop.dir.join(KEY).exists());
    assert!(
        host.review(|_| {
            fs::write(host.pending.join("client-ip.txt"), b"198.51.100.10").unwrap();
            true
        })
        .is_err()
    );
    assert!(!host.dir.join(KEY).exists());
    assert!(Endpoints::parse("192.168.10.2:1", "192.168.10.2").is_err());
    assert!(Endpoints::parse("192.168.10.1:0", "192.168.10.2").is_err());
    assert!(Endpoints::parse("192.168.10.1:1", "203.0.113.1").is_err());
}

#[test]
#[ignore = "requires a native OpenSSL 3 installation"]
fn revoked_history_survives_rotation_and_changed_approval_blocks_install() {
    let lab = Lab::new();
    let endpoints = addresses();
    {
        let host = lab.begin(Role::Host);
        let laptop = lab.begin(Role::Laptop);
        exchange(&host, &laptop, endpoints);
        for device in [&host, &laptop] {
            assert!(device.review(|_| true).unwrap());
            let saved = SavedPc::for_role(&device.dir, device.role);
            fs::write(device.dir.join("host-address.txt"), b"invalid").unwrap();
            assert!(!saved.checked_here(&device.dir));
            assert_eq!(
                review(&device.dir, device.role, |_| true).unwrap(),
                Change::Revoked
            );
        }
    }
    let host = lab.begin(Role::Host);
    let laptop = lab.begin(Role::Laptop);
    assert!(host.resume().is_err());
    assert!(laptop.resume().is_err());
    let old = read(&laptop.dir, KEY).unwrap();
    // A replacement may reuse neither the old peer's key nor the old draft.
    let old_csr = read(&host.exchange, REQUEST).unwrap();
    let tool = openssl();
    assert!(
        host.prepare(&tool, endpoints, |s| s == fingerprint(&old_csr))
            .unwrap()
    );
    assert!(host.review(|_| true).is_err());
    assert_eq!(
        SavedPc::for_role(&host.dir, Role::Host).status(),
        LaptopPairing::Revoked
    );
    assert!(laptop.prepare(&tool, endpoints, |_| panic!()).unwrap());
    laptop.export().unwrap();
    fs::write(
        host.exchange.join(REQUEST),
        read(&laptop.exchange, REQUEST).unwrap(),
    )
    .unwrap();
    assert!(host.prepare(&tool, endpoints, |_| true).unwrap());
    host.export().unwrap();
    for name in [ROOT, HOST, LAPTOP] {
        fs::write(
            laptop.exchange.join(name),
            read(&host.exchange, name).unwrap(),
        )
        .unwrap();
    }
    assert!(host.review(|_| true).unwrap());
    assert!(laptop.review(|_| true).unwrap());
    assert!(old != read(&laptop.dir, KEY).unwrap());
    assert!(laptop.review(|_| true).is_err());
    assert!(SavedPc::load(&laptop.dir).checked_here(&laptop.dir));
}

#[cfg(feature = "loopback-fixture")]
fn handshake(host: &Path, laptop: &Path) {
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
#[ignore = "requires a native OpenSSL 3 installation"]
fn setup_only_opens_pinned_local_controls_for_the_reviewed_pair() {
    let lab = Lab::new();
    let host = lab.begin(Role::Host);
    let laptop = lab.begin(Role::Laptop);
    exchange(&host, &laptop, addresses());
    let controls = b"mocked controls";
    let media = b"mocked synthetic codec";
    let digest = |bytes| fingerprint(bytes).replace(' ', "");
    fs::write(lab.base.join(WINDOW), controls).unwrap();
    for device in [&host, &laptop] {
        let dir = &device.dir;
        let role = device.role;
        let program = lab.base.join(codec(role));
        fs::write(&program, media).unwrap();
        let fields = ["0".to_owned(), digest(controls), digest(media)];
        let setup = || Setup::new(&lab.base, role, fields.clone()).unwrap();
        let peer = SavedPc::for_role(dir, role);
        assert!(
            setup()
                .dispatch::<()>(dir, role, &peer, |_| panic!())
                .is_err()
        );
        assert!(device.review(|_| true).unwrap());
        let approved = SavedPc::for_role(dir, role);
        setup()
            .dispatch(dir, role, &approved, |cmd| {
                assert_eq!(cmd.get_program(), lab.base.join(WINDOW));
                let args = cmd.get_args().collect::<Vec<_>>();
                assert_eq!(args.len(), 5);
                assert_eq!(args[0], "--live");
                assert_eq!(args[1], if role == Role::Host { "host" } else { "laptop" });
                assert_eq!(args[2], "0");
                assert_eq!(args[3], program);
                assert_eq!(args[4], digest(media).as_str());
                Ok(())
            })
            .unwrap();
        let pending = setup();
        review(dir, role, |_| true).unwrap();
        assert!(
            pending
                .dispatch::<()>(dir, role, &approved, |_| panic!())
                .is_err()
        );
        for index in 0..3 {
            let mut bad = fields.clone();
            bad[index] = if index == 0 {
                "-1".to_owned()
            } else {
                "f".repeat(64)
            };
            assert!(Setup::new(&lab.base, role, bad).is_err());
        }
    }
}

// Hand only this disposable loopback pair to the existing supervised live
// test harness. The Python owner removes its entire temporary tree on exit.
#[cfg(feature = "loopback-fixture")]
#[test]
#[ignore = "run only via tests/run_owned_pair.py --first-run"]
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
    exchange(&host, &laptop, addresses());
    for device in [&host, &laptop] {
        assert!(device.review(|_| true).unwrap());
    }
}

#[test]
#[ignore = "requires a native OpenSSL 3 installation"]
fn incomplete_write_and_concurrent_approval_never_overwrite_an_active_profile() {
    let lab = Lab::new();
    let host = lab.begin(Role::Host);
    let laptop = lab.begin(Role::Laptop);
    exchange(&host, &laptop, addresses());
    let stage = host.dir.join("identity.der.new");
    fs::write(&stage, b"interrupted").unwrap();
    assert!(host.review(|_| true).is_err());
    assert_eq!(fs::read(&stage).unwrap(), b"interrupted");
    assert!(!host.dir.join("pair.lock").exists());
    // Simulate another approval from the existing desktop flow while this
    // guide is waiting for its final fingerprint decision.
    let other = laptop.candidate().unwrap();
    assert!(
        laptop
            .review(|_| {
                write_profile(&laptop.dir, &other, None).unwrap();
                assert_eq!(
                    review(&laptop.dir, Role::Laptop, |_| true).unwrap(),
                    Change::Approved
                );
                true
            })
            .is_err()
    );
    assert!(SavedPc::load(&laptop.dir).checked_here(&laptop.dir));
    assert!(laptop.pending.join(KEY).exists());
}
