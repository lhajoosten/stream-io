use super::*;
use crate::first_run::tests::Lab;
use std::{
    net::{Ipv4Addr, TcpListener},
    time::Duration,
};

fn sockets() -> (TcpStream, TcpStream) {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let laptop = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
    (listener.accept().unwrap().0, laptop)
}

fn deadline() -> Instant {
    Instant::now() + Duration::from_secs(10)
}

#[test]
fn digits_only_and_loopback_requires_fixture() {
    let pin = generate().unwrap();
    assert!(pin.len() == 6 && pin.bytes().all(|b| b.is_ascii_digit()));
    let lab = Lab::new();
    let host = lab.begin(Role::Host);
    for invalid in ["", "12345", "1234567", "12345 ", "１２３"] {
        let (socket, _peer) = sockets();
        assert_eq!(
            pair(
                &host,
                socket,
                invalid,
                PairWindow {
                    deadline: deadline(),
                    cancel: &AtomicBool::new(false)
                },
                |_| panic!()
            ),
            Err(AUTH)
        );
    }
    #[cfg(not(feature = "loopback-fixture"))]
    {
        let (socket, _peer) = sockets();
        assert_eq!(
            pair(
                &host,
                socket,
                &pin,
                PairWindow {
                    deadline: deadline(),
                    cancel: &AtomicBool::new(false)
                },
                |_| panic!()
            ),
            Err(LAN)
        );
    }
}

#[test]
fn absolute_deadline_and_cancel_interrupt_partial_record() {
    use std::{io::Write, sync::atomic::Ordering, thread};

    let (a, mut b) = sockets();
    b.write_all(&[1]).unwrap();
    let cancel = AtomicBool::new(false);
    let wire = Wire::new(a, Instant::now() + Duration::from_millis(60), &cancel).unwrap();
    assert_eq!(wire.receive(&mut [0; 2]), Err(EXPIRED));
    let (a, _b) = sockets();
    let wire = Wire::new(a, deadline(), &cancel).unwrap();
    thread::scope(|scope| {
        let waiting = scope.spawn(|| wire.receive(&mut [0; 1]));
        thread::sleep(Duration::from_millis(30));
        cancel.store(true, Ordering::Release);
        assert_eq!(waiting.join().unwrap(), Err(CANCELLED));
    });
}

#[cfg(feature = "loopback-fixture")]
mod loopback {
    use super::*;
    use crate::{
        LaptopPairing, SavedPc,
        first_run::{KEY, tests::handshake},
    };
    use std::{sync::atomic::Ordering, thread};

    fn attempt(
        host: &Preparation,
        laptop: &Preparation,
        [host_pin, laptop_pin]: [&str; 2],
        approve_host: impl FnOnce(&str) -> bool + Send,
        approve_laptop: impl FnOnce(&str) -> bool,
    ) -> (Outcome<()>, Outcome<()>) {
        let (a, b) = sockets();
        let end = deadline();
        let cancel = AtomicBool::new(false);
        thread::scope(|scope| {
            let server = scope.spawn(|| {
                pair(
                    host,
                    a,
                    host_pin,
                    PairWindow {
                        deadline: end,
                        cancel: &cancel,
                    },
                    approve_host,
                )
            });
            let client = pair(
                laptop,
                b,
                laptop_pin,
                PairWindow {
                    deadline: end,
                    cancel: &cancel,
                },
                approve_laptop,
            );
            (server.join().unwrap(), client)
        })
    }

    fn assert_empty(draft: &Preparation) {
        assert_eq!(
            SavedPc::for_role(&draft.dir, draft.role).status(),
            LaptopPairing::Missing
        );
        assert!(!draft.dir.join(KEY).exists());
        assert!(!draft.dir.join("pair.policy").exists());
    }

    #[test]
    fn both_compare_then_reload_mutual_tls_and_revoke() {
        let lab = Lab::new();
        let host = lab.begin(Role::Host);
        let laptop = lab.begin(Role::Laptop);
        let mut host_prompt = String::new();
        let mut laptop_prompt = String::new();
        let results = attempt(
            &host,
            &laptop,
            ["012345"; 2],
            |p| {
                assert_empty(&host);
                assert_empty(&laptop);
                host_prompt = p.to_owned();
                true
            },
            |p| {
                assert_empty(&host);
                assert_empty(&laptop);
                laptop_prompt = p.to_owned();
                true
            },
        );
        assert_eq!(results, (Ok(()), Ok(())));
        let host_info = host_prompt.split_once('\n').unwrap().1;
        assert!(host_info == laptop_prompt.split_once('\n').unwrap().1);
        assert!(host_info.contains("127.0.0.1:"));
        assert_eq!(
            host_info
                .split("Safety number")
                .nth(1)
                .unwrap()
                .lines()
                .next()
                .unwrap()
                .bytes()
                .filter(u8::is_ascii_digit)
                .count(),
            8
        );
        for draft in [&host, &laptop] {
            assert!(SavedPc::for_role(&draft.dir, draft.role).checked_here(&draft.dir));
            assert!(Preparation::begin(&draft.dir, draft.role).is_err());
            assert!(!draft.dir.join("Pending").exists());
            assert!(!draft.dir.with_file_name("Exchange").exists());
        }
        handshake(&host.dir, &laptop.dir);
        let saved = SavedPc::load(&laptop.dir);
        assert!(saved.forget(&laptop.dir, |_| true).unwrap());
        assert!(!saved.checked_here(&laptop.dir));
        assert_eq!(SavedPc::load(&laptop.dir).status(), LaptopPairing::Revoked);
    }

    #[test]
    fn wrong_code_or_either_decline_leaves_no_credentials() {
        let lab = Lab::new();
        let host = lab.begin(Role::Host);
        let laptop = lab.begin(Role::Laptop);
        let wrong = attempt(
            &host,
            &laptop,
            ["012345", "012346"],
            |_| panic!(),
            |_| panic!(),
        );
        assert_eq!(wrong.0, Err(AUTH));
        assert!(wrong.1.is_err());
        for approved in [true, false] {
            let result = attempt(&host, &laptop, ["012345"; 2], |_| approved, |_| !approved);
            assert!(result.0.is_err() && result.1.is_err());
            assert!(result.0 == Err(CANCELLED) || result.1 == Err(CANCELLED));
            assert_empty(&host);
            assert_empty(&laptop);
        }
    }

    #[test]
    fn retry_after_decline_then_revoke_and_pair_again_in_place() {
        let lab = Lab::new();
        {
            let host = lab.begin(Role::Host);
            let laptop = lab.begin(Role::Laptop);
            let declined = attempt(&host, &laptop, ["123456"; 2], |_| false, |_| true);
            assert_eq!(declined.0, Err(CANCELLED));
            assert!(declined.1.is_err());
            assert_empty(&host);
            assert_empty(&laptop);
        }

        let approve = |pin: &str| {
            let host = lab.begin(Role::Host);
            let laptop = lab.begin(Role::Laptop);
            let mut host_approved = false;
            let mut laptop_approved = false;
            let result = attempt(
                &host,
                &laptop,
                [pin; 2],
                |_| {
                    host_approved = true;
                    true
                },
                |_| {
                    laptop_approved = true;
                    true
                },
            );
            assert_eq!(result, (Ok(()), Ok(())));
            assert!(host_approved && laptop_approved);
            [host, laptop]
        };
        let [host, laptop] =
            approve("234567").map(|draft| Profile::load(&draft.dir, draft.role).unwrap());
        handshake(&host.dir, &laptop.dir);
        for old in [&host, &laptop] {
            assert!(Preparation::begin(&old.dir, old.role).is_err());
            assert_eq!(
                crate::review(&old.dir, old.role, |_| true).unwrap(),
                crate::Change::Revoked
            );
            assert_eq!(
                SavedPc::for_role(&old.dir, old.role).status(),
                LaptopPairing::Revoked
            );
            assert!(old.try_authorized(|| Ok(())).is_err());
        }

        let [pc, client] = approve("345678");
        // Even a valid fresh proposal from the same setup window is stale now.
        let (other_pc, other_client) = crate::first_run::tests::candidates(&pc, &client);
        for (draft, old, other) in [(&pc, &host, other_pc), (&client, &laptop, other_client)] {
            let current = Profile::load(&old.dir, old.role).unwrap();
            assert!(identity::install(draft, &other).is_err());
            assert!(current.key != old.key && current.identity != old.identity);
            assert!(current.root != old.root);
            assert!(old.try_authorized(|| Ok(())).is_err());
            current.try_authorized(|| Ok(())).unwrap();
        }
        handshake(&host.dir, &laptop.dir);
    }

    #[test]
    fn cancel_during_host_prompt_cannot_become_approval() {
        let lab = Lab::new();
        let host = lab.begin(Role::Host);
        let laptop = lab.begin(Role::Laptop);
        let (a, b) = sockets();
        let cancel = AtomicBool::new(false);
        thread::scope(|scope| {
            let server = scope.spawn(|| {
                pair(
                    &host,
                    a,
                    "314159",
                    PairWindow {
                        deadline: deadline(),
                        cancel: &cancel,
                    },
                    |_| {
                        cancel.store(true, Ordering::Release);
                        true
                    },
                )
            });
            assert!(
                pair(
                    &laptop,
                    b,
                    "314159",
                    PairWindow {
                        deadline: deadline(),
                        cancel: &AtomicBool::new(false)
                    },
                    |_| true
                )
                .is_err()
            );
            assert_eq!(server.join().unwrap(), Err(CANCELLED));
        });
        assert_empty(&host);
        assert_empty(&laptop);
    }

    #[test]
    fn lost_save_receipt_warns_of_partial_approval_and_allows_revocation() {
        let lab = Lab::new();
        let host = lab.begin(Role::Host);
        let laptop = lab.begin(Role::Laptop);
        let (a, b) = sockets();
        let cancel = AtomicBool::new(false);
        thread::scope(|scope| {
            let client = scope.spawn(|| {
                pair(
                    &laptop,
                    b,
                    "012345",
                    PairWindow {
                        deadline: deadline(),
                        cancel: &cancel,
                    },
                    |_| true,
                )
            });
            let endpoints = addresses(&a, Role::Host).unwrap();
            let wire = Wire::new(a, deadline(), &cancel).unwrap();
            let mut channel = Channel::open(wire, endpoints, Role::Host, "012345").unwrap();
            let profile = credentials(&host, endpoints, &mut channel).unwrap();
            let binding = comparison(&mut channel, &profile).unwrap();
            channel.expect(Message::Approval, binding.as_ref()).unwrap();
            assert_empty(&laptop);
            channel.send(Message::Approval, binding.as_ref()).unwrap();
            channel.expect(Message::Saved, binding.as_ref()).unwrap();
            drop(channel);
            assert_eq!(client.join().unwrap(), Err(INTERRUPTED));
        });
        assert_empty(&host);
        let saved = SavedPc::load(&laptop.dir);
        assert!(saved.checked_here(&laptop.dir));
        assert!(saved.forget(&laptop.dir, |_| true).unwrap());
    }

    #[test]
    fn different_observed_endpoints_prevent_confirmation() {
        let (a, b) = sockets();
        let host = addresses(&a, Role::Host).unwrap();
        let mut laptop = addresses(&b, Role::Laptop).unwrap();
        laptop.host.set_port(host.host.port().saturating_sub(1));
        let cancel = AtomicBool::new(false);
        thread::scope(|scope| {
            let server = scope.spawn(|| {
                let wire = Wire::new(a, deadline(), &cancel).unwrap();
                assert!(matches!(
                    Channel::open(wire, host, Role::Host, "012345"),
                    Err(AUTH)
                ));
            });
            let wire = Wire::new(b, deadline(), &cancel).unwrap();
            assert!(Channel::open(wire, laptop, Role::Laptop, "012345").is_err());
            server.join().unwrap();
        });
    }

    #[test]
    fn encrypted_records_reject_tampering_replay_wrong_stage_and_oversize() {
        for case in ["tamper", "replay", "stage", "length"] {
            let (a, b) = sockets();
            let endpoints = addresses(&a, Role::Host).unwrap();
            let cancel = AtomicBool::new(false);
            let tap = Wire::new(b.try_clone().unwrap(), deadline(), &cancel).unwrap();
            let (mut host, mut laptop) = thread::scope(|scope| {
                let server = scope.spawn(|| {
                    let wire = Wire::new(a, deadline(), &cancel).unwrap();
                    Channel::open(wire, endpoints, Role::Host, "012345").unwrap()
                });
                let wire = Wire::new(b, deadline(), &cancel).unwrap();
                let laptop = Channel::open(wire, endpoints, Role::Laptop, "012345").unwrap();
                (server.join().unwrap(), laptop)
            });
            host.send(Message::Approval, b"example").unwrap();
            let mut sealed = [0; 2 + 7 + 16];
            tap.receive(&mut sealed).unwrap();
            let mut expected = Message::Approval;
            match case {
                "tamper" => sealed[3] ^= 1,
                "replay" => {
                    host.wire.send(&sealed).unwrap();
                    laptop.expect(Message::Approval, b"example").unwrap();
                }
                "stage" => expected = Message::Saved,
                "length" => sealed[..2].copy_from_slice(&u16::MAX.to_be_bytes()),
                _ => unreachable!(),
            }
            host.wire.send(&sealed).unwrap();
            assert_eq!(laptop.receive(expected), Err(AUTH));
        }
    }
}
