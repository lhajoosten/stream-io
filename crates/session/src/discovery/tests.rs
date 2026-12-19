use super::*;
use rcgen::{
    BasicConstraints, Certificate, CertificateParams, CertifiedIssuer, DnType,
    ExtendedKeyUsagePurpose, IsCa, KeyPair, KeyUsagePurpose, PKCS_ECDSA_P256_SHA256,
    PKCS_ECDSA_P384_SHA384, PKCS_ED25519, SanType, SignatureAlgorithm,
};
use std::net::{Ipv4Addr, TcpListener};

const OPENING: &[u8; 4] = b"GAME";
const NONCE: Nonce = [37; NONCE_LEN];
const TCP_PORT: u16 = 34952;
const LOOPBACK: Ipv4Addr = Ipv4Addr::LOCALHOST;
const TEST_WINDOW: Duration = Duration::from_secs(3);

fn leaf(ip: IpAddr, role: Role) -> CertificateParams {
    let mut params = CertificateParams::default();
    params
        .distinguished_name
        .push(DnType::CommonName, "discovery leaf");
    params.subject_alt_names = vec![SanType::IpAddress(ip)];
    params.is_ca = IsCa::ExplicitNoCa;
    params.key_usages = vec![KeyUsagePurpose::DigitalSignature];
    params.extended_key_usages = vec![match role {
        Role::Host => ExtendedKeyUsagePurpose::ServerAuth,
        Role::Laptop => ExtendedKeyUsagePurpose::ClientAuth,
    }];
    params
}

fn profiles_at(
    algorithm: &'static SignatureAlgorithm,
    client_ip: Ipv4Addr,
) -> (Profile, Profile, Certificate) {
    let host_key = KeyPair::generate_for(algorithm).unwrap();
    let laptop_key = KeyPair::generate_for(algorithm).unwrap();
    let mut params = CertificateParams::default();
    params
        .distinguished_name
        .push(DnType::CommonName, "discovery fixture CA");
    params.is_ca = IsCa::Ca(BasicConstraints::Constrained(0));
    params.key_usages = vec![KeyUsagePurpose::KeyCertSign];
    let issuer = CertifiedIssuer::self_signed(params, KeyPair::generate().unwrap()).unwrap();
    let host = leaf(LOOPBACK.into(), Role::Host)
        .signed_by(&host_key, &issuer)
        .unwrap();
    let laptop = leaf(client_ip.into(), Role::Laptop)
        .signed_by(&laptop_key, &issuer)
        .unwrap();
    let mut reissue = leaf(client_ip.into(), Role::Laptop);
    reissue.serial_number = Some(507_u64.into());
    let reissued_laptop = reissue.signed_by(&laptop_key, &issuer).unwrap();
    let pinned = |role, identity: &Certificate, peer: &Certificate, key: &KeyPair| Profile {
        dir: Default::default(),
        role,
        root: issuer.der().clone(),
        identity: identity.der().clone(),
        peer: peer.der().clone(),
        key: key.serialize_der(),
        host: SocketAddr::new(LOOPBACK.into(), 34951),
        client_ip,
    };
    (
        pinned(Role::Host, &host, &laptop, &host_key),
        pinned(Role::Laptop, &laptop, &host, &laptop_key),
        reissued_laptop,
    )
}

fn profiles(algorithm: &'static SignatureAlgorithm) -> (Profile, Profile, Certificate) {
    profiles_at(algorithm, LOOPBACK)
}

fn socket() -> UdpSocket {
    bind(SocketAddr::new(LOOPBACK.into(), 0)).unwrap()
}

fn checked_packet<'a>(
    socket: &UdpSocket,
    bytes: &'a mut [u8; MAX_DATAGRAM + 1],
    deadline: Instant,
) -> (&'a [u8], SocketAddr) {
    loop {
        if let Some((packet, source)) = receive(socket, bytes).unwrap() {
            let len = packet.len();
            return (&bytes[..len], source);
        }
        thread::sleep(remaining(deadline).unwrap().min(POLL_INTERVAL));
    }
}

fn poll_ready(discovery: &mut HostDiscovery, profile: &Profile, deadline: Instant) -> bool {
    // Let the test wait until the sent datagram is queued so a false poll
    // demonstrates rejection. The buffer covers the oversized test payload.
    let mut buffer = [0; MAX_DATAGRAM + 15];
    loop {
        match discovery.socket.peek_from(&mut buffer) {
            Ok(_) => return discovery.poll(profile, deadline).unwrap(),
            Err(error) if transient(&error) => {
                thread::sleep(remaining(deadline).unwrap().min(POLL_INTERVAL));
            }
            Err(error) => panic!("discovery test receive: {error}"),
        }
    }
}

#[test]
fn exact_leaf_keys_and_scopes_authenticate_both_roles() {
    for algorithm in [
        &PKCS_ECDSA_P256_SHA256,
        &PKCS_ECDSA_P384_SHA384,
        &PKCS_ED25519,
    ] {
        let (host, laptop, reissued) = profiles(algorithm);
        #[cfg(feature = "loopback-fixture")]
        {
            host.validate().unwrap();
            laptop.validate().unwrap();
        }
        let pair = pair_identity(&host);
        assert_eq!(pair, pair_identity(&laptop));
        let scope = Scope {
            pair: &pair,
            laptop_port: 51000,
            rendezvous_port: RENDEZVOUS_PORTS[0],
        };
        let query = seal(
            signer(&laptop).unwrap().as_ref(),
            PacketSpec {
                role: Role::Laptop,
                opening: OPENING,
                nonce: &NONCE,
                tcp_port: 0,
            },
            scope,
        )
        .unwrap();
        let query = Packet::parse(&query, Role::Laptop, OPENING).unwrap();
        assert!(query.verify(&host, scope));
        assert!(!query.verify(
            &host,
            Scope {
                laptop_port: scope.laptop_port + 1,
                ..scope
            }
        ));
        assert!(!query.verify(
            &host,
            Scope {
                rendezvous_port: scope.rendezvous_port + 1,
                ..scope
            }
        ));
        let offer = seal(
            signer(&host).unwrap().as_ref(),
            PacketSpec {
                role: Role::Host,
                opening: OPENING,
                nonce: &NONCE,
                tcp_port: TCP_PORT,
            },
            scope,
        )
        .unwrap();
        assert!(
            Packet::parse(&offer, Role::Host, OPENING)
                .unwrap()
                .verify(&laptop, scope)
        );

        let mut reissued_host_profile = host;
        reissued_host_profile.peer = reissued.der().clone();
        let reissued_pair = pair_identity(&reissued_host_profile);
        assert_ne!(pair, reissued_pair);
        assert!(!query.verify(
            &reissued_host_profile,
            Scope {
                pair: &reissued_pair,
                ..scope
            }
        ));
    }
}

#[test]
fn malformed_and_tampered_packets_fail_closed() {
    let (host, laptop, _) = profiles(&PKCS_ECDSA_P256_SHA256);
    let pair = pair_identity(&laptop);
    let scope = Scope {
        pair: &pair,
        laptop_port: 51000,
        rendezvous_port: RENDEZVOUS_PORTS[0],
    };
    let host_signer = signer(&host).unwrap();
    let offer = seal(
        host_signer.as_ref(),
        PacketSpec {
            role: Role::Host,
            opening: OPENING,
            nonce: &NONCE,
            tcp_port: TCP_PORT,
        },
        scope,
    )
    .unwrap();
    let accept = |input: &[u8]| {
        Packet::parse(input, Role::Host, OPENING)
            .is_some_and(|packet| packet.verify(&laptop, scope))
    };
    assert!(accept(&offer));
    assert!(Packet::parse(&offer, Role::Laptop, OPENING).is_none());
    assert!(Packet::parse(&offer, Role::Host, b"DEMO").is_none());
    for size in 0..offer.len() {
        assert!(!accept(&offer[..size]));
    }
    for offset in 0..offer.len() {
        let mut tampered = offer.clone();
        tampered[offset] ^= 0x80;
        assert!(!accept(&tampered), "offset {offset}");
    }
    let mut trailing = offer.clone();
    trailing.push(0);
    assert!(!accept(&trailing));
    trailing.resize(MAX_DATAGRAM + 1, 0);
    assert!(!accept(&trailing));
    assert!(!accept(
        &seal(
            host_signer.as_ref(),
            PacketSpec {
                role: Role::Host,
                opening: OPENING,
                nonce: &NONCE,
                tcp_port: 0
            },
            scope
        )
        .unwrap()
    ));
    let foreign_host = profiles(&PKCS_ECDSA_P256_SHA256).0;
    assert!(!accept(
        &seal(
            signer(&foreign_host).unwrap().as_ref(),
            PacketSpec {
                role: Role::Host,
                opening: OPENING,
                nonce: &NONCE,
                tcp_port: TCP_PORT
            },
            scope
        )
        .unwrap()
    ));
}

#[test]
fn occupied_first_udp_port_falls_back_and_discovers_the_dynamic_tcp_port() {
    let (host, laptop, _) = profiles(&PKCS_ECDSA_P256_SHA256);
    let listener = TcpListener::bind((LOOPBACK, 0)).unwrap();
    let tcp = listener.local_addr().unwrap();
    let occupied = socket();
    let first = occupied.local_addr().unwrap().port();
    // Let the OS choose the second candidate so parallel tests need no fixed ports.
    let mut discovery = HostDiscovery::bind_ports(&host, OPENING, tcp.port(), &[first, 0]).unwrap();
    let udp = discovery.socket.local_addr().unwrap();
    assert_eq!(udp.ip(), host.host.ip());
    assert_ne!(udp.port(), first);
    assert_eq!(discovery.socket.ttl().unwrap(), 1);
    let deadline = Instant::now() + TEST_WINDOW;
    let ports = [first, udp.port()];
    thread::scope(|scope| {
        let task = scope.spawn(|| {
            while !discovery.poll(&host, deadline).unwrap() {
                thread::sleep(remaining(deadline).unwrap().min(POLL_INTERVAL));
            }
        });
        assert_eq!(
            discover_ports(
                &laptop,
                OPENING,
                deadline,
                || Ok(()),
                ProbePorts {
                    ports: &ports,
                    send,
                }
            )
            .unwrap(),
            tcp
        );
        task.join().unwrap();
    });
}

#[test]
fn all_occupied_udp_ports_report_conflict_and_can_be_rebound() {
    let (host, _, _) = profiles(&PKCS_ECDSA_P256_SHA256);
    let occupied = [socket(), socket(), socket()];
    let ports = occupied
        .each_ref()
        .map(|socket| socket.local_addr().unwrap().port());
    let error = HostDiscovery::bind_ports(&host, OPENING, TCP_PORT, &ports)
        .err()
        .unwrap();
    assert_eq!(
        error.downcast_ref::<io::Error>().unwrap().kind(),
        io::ErrorKind::AddrInUse
    );
    drop(occupied);
    let discovery = HostDiscovery::bind_ports(&host, OPENING, TCP_PORT, &ports).unwrap();
    assert_eq!(discovery.socket.local_addr().unwrap().port(), ports[0]);
    drop(discovery);
    for port in ports {
        UdpSocket::bind((LOOPBACK, port)).unwrap();
    }
}

#[test]
fn send_permission_error_only_fails_when_all_candidates_are_denied() {
    let (host, laptop, _) = profiles(&PKCS_ECDSA_P256_SHA256);
    let mut discovery = HostDiscovery::bind_ports(&host, OPENING, TCP_PORT, &[0]).unwrap();
    let blocked = socket();
    let last = socket();
    let ports = [
        discovery.rendezvous_port,
        blocked.local_addr().unwrap().port(),
        last.local_addr().unwrap().port(),
    ];
    let deadline = Instant::now() + TEST_WINDOW;
    let mut attempted = Vec::new();
    let denied = || io::Error::from(io::ErrorKind::PermissionDenied);
    thread::scope(|scope| {
        let task = scope.spawn(|| assert!(poll_ready(&mut discovery, &host, deadline)));
        let endpoint = discover_ports(
            &laptop,
            OPENING,
            deadline,
            || Ok(()),
            ProbePorts {
                ports: &ports,
                send: |sock: &UdpSocket, bytes: &[u8], target: SocketAddr| {
                    attempted.push(target.port());
                    if target.port() == ports[1] {
                        Err(denied())
                    } else {
                        send(sock, bytes, target)
                    }
                },
            },
        )
        .unwrap();
        assert_eq!(endpoint, SocketAddr::new(laptop.host.ip(), TCP_PORT));
        task.join().unwrap();
    });
    assert!(attempted.starts_with(&ports));
    let error = discover_ports(
        &laptop,
        OPENING,
        Instant::now() + TEST_WINDOW,
        || Ok(()),
        ProbePorts {
            ports: &ports,
            send: |_: &UdpSocket, _: &[u8], _: SocketAddr| Err(denied()),
        },
    )
    .unwrap_err();
    assert_eq!(
        error.downcast_ref::<io::Error>().unwrap().kind(),
        io::ErrorKind::PermissionDenied
    );
}

#[cfg(feature = "loopback-fixture")]
fn reserve_discovery(
    host: &mut Profile,
    tcp_port: u16,
    candidates: impl IntoIterator<Item = TcpListener>,
) -> (TcpListener, HostDiscovery) {
    for legacy_tcp in candidates {
        host.host = legacy_tcp.local_addr().unwrap();
        match HostDiscovery::bind(host, OPENING, tcp_port) {
            Ok(discovery) => return (legacy_tcp, discovery),
            Err(error)
                if error
                    .downcast_ref::<io::Error>()
                    .is_some_and(|error| error.kind() == io::ErrorKind::AddrInUse) => {}
            Err(error) => panic!("bind discovery: {error}"),
        }
    }
    panic!("could not reserve matching UDP and TCP ports");
}

#[cfg(feature = "loopback-fixture")]
#[test]
fn loopback_entry_points_use_the_saved_port_for_udp_only() {
    let (mut host, mut laptop, _) = profiles(&PKCS_ECDSA_P256_SHA256);
    let current_tcp = TcpListener::bind((LOOPBACK, 0)).unwrap();
    let current = current_tcp.local_addr().unwrap();
    let candidates = || (0..16).map(|_| TcpListener::bind((LOOPBACK, 0)).unwrap());
    let (first_tcp, occupied_udp) = reserve_discovery(&mut host, current.port(), candidates());
    let (legacy_tcp, mut discovery) = reserve_discovery(
        &mut host,
        current.port(),
        std::iter::once(first_tcp).chain(candidates()),
    );
    let configured = legacy_tcp.local_addr().unwrap();
    assert_ne!(configured, occupied_udp.socket.local_addr().unwrap());
    laptop.host = configured;
    assert_eq!(discovery.socket.local_addr().unwrap(), configured);
    let deadline = Instant::now() + TEST_WINDOW;
    thread::scope(|scope| {
        let task = scope.spawn(|| assert!(poll_ready(&mut discovery, &host, deadline)));
        assert_eq!(
            discover(&laptop, OPENING, deadline, || Ok(())).unwrap(),
            current
        );
        task.join().unwrap();
    });
}

#[test]
fn signed_duration_mismatch_is_rejected_before_a_matching_offer() {
    let (host, laptop, _) = profiles(&PKCS_ECDSA_P256_SHA256);
    let mut discovery = HostDiscovery::bind_ports(&host, b"H143", TCP_PORT, &[0]).unwrap();
    let udp = discovery.socket.local_addr().unwrap();
    let client = socket();
    let sender = signer(&laptop).unwrap();
    let pair = pair_identity(&laptop);
    let scope = Scope {
        pair: &pair,
        laptop_port: client.local_addr().unwrap().port(),
        rendezvous_port: udp.port(),
    };
    let query = |opening| {
        seal(
            sender.as_ref(),
            PacketSpec {
                role: Role::Laptop,
                opening,
                nonce: &NONCE,
                tcp_port: 0,
            },
            scope,
        )
        .unwrap()
    };
    let deadline = Instant::now() + TEST_WINDOW;
    client.send_to(&query(b"H144"), udp).unwrap();
    assert!(!poll_ready(&mut discovery, &host, deadline));
    assert!(
        receive(&client, &mut [0; MAX_DATAGRAM + 1])
            .unwrap()
            .is_none()
    );

    client.send_to(&query(b"H143"), udp).unwrap();
    assert!(poll_ready(&mut discovery, &host, deadline));
    let mut buffer = [0; MAX_DATAGRAM + 1];
    let (offer, from) = checked_packet(&client, &mut buffer, deadline);
    let offer = Packet::parse(offer, Role::Host, b"H143").unwrap();
    assert_eq!(from, udp);
    assert_eq!(offer.tcp_port, TCP_PORT);
    assert_eq!(offer.nonce, NONCE);
    assert!(offer.verify(&laptop, scope));
}

#[test]
fn host_ignores_invalid_sources_duplicate_requests_and_expired_windows() {
    let (host, laptop, _) = profiles(&PKCS_ECDSA_P256_SHA256);
    let mut discovery = HostDiscovery::bind_ports(&host, OPENING, TCP_PORT, &[0]).unwrap();
    let udp = discovery.socket.local_addr().unwrap();
    let client = socket();
    let sender = signer(&laptop).unwrap();
    let pair = pair_identity(&laptop);
    let scope = Scope {
        pair: &pair,
        laptop_port: client.local_addr().unwrap().port(),
        rendezvous_port: udp.port(),
    };
    let query = |sender: &dyn Signer, opening, port, nonce| {
        seal(
            sender,
            PacketSpec {
                role: Role::Laptop,
                opening,
                nonce,
                tcp_port: port,
            },
            scope,
        )
        .unwrap()
    };
    let valid = query(sender.as_ref(), OPENING, 0, &NONCE);
    let foreign = profiles(&PKCS_ECDSA_P256_SHA256).1;
    let invalid = [
        query(signer(&foreign).unwrap().as_ref(), OPENING, 0, &NONCE),
        query(sender.as_ref(), b"DEMO", 0, &NONCE),
        query(sender.as_ref(), OPENING, TCP_PORT, &NONCE),
        vec![0; MAX_DATAGRAM + 15],
    ];
    let deadline = Instant::now() + TEST_WINDOW;
    for packet in invalid {
        client.send_to(&packet, udp).unwrap();
        assert!(!poll_ready(&mut discovery, &host, deadline));
    }
    let foreign_port = socket();
    foreign_port.send_to(&valid, udp).unwrap();
    assert!(!poll_ready(&mut discovery, &host, deadline));

    #[cfg(target_os = "linux")]
    {
        let foreign_ip = bind(SocketAddr::new(Ipv4Addr::new(127, 0, 0, 2).into(), 0)).unwrap();
        let foreign_scope = Scope {
            laptop_port: foreign_ip.local_addr().unwrap().port(),
            ..scope
        };
        let request = seal(
            sender.as_ref(),
            PacketSpec {
                role: Role::Laptop,
                opening: OPENING,
                nonce: &NONCE,
                tcp_port: 0,
            },
            foreign_scope,
        )
        .unwrap();
        foreign_ip.send_to(&request, udp).unwrap();
        assert!(!poll_ready(&mut discovery, &host, deadline));
        assert!(
            receive(&foreign_ip, &mut [0; MAX_DATAGRAM + 1])
                .unwrap()
                .is_none()
        );
    }

    client.send_to(&valid, udp).unwrap();
    assert!(poll_ready(&mut discovery, &host, deadline));
    let mut buffer = [0; MAX_DATAGRAM + 1];
    let (offer, from) = checked_packet(&client, &mut buffer, deadline);
    let offer = Packet::parse(offer, Role::Host, OPENING).unwrap();
    assert_eq!(from, udp);
    assert_eq!(offer.tcp_port, TCP_PORT);
    assert_eq!(offer.nonce, NONCE);
    assert!(offer.verify(&laptop, scope));

    client.send_to(&valid, udp).unwrap();
    assert!(!poll_ready(&mut discovery, &host, deadline));
    let later = query(sender.as_ref(), OPENING, 0, &[33; NONCE_LEN]);
    client.send_to(&later, udp).unwrap();
    assert!(!discovery.poll(&host, Instant::now()).unwrap());
    assert!(receive(&client, &mut buffer).unwrap().is_none());
    assert!(receive(&foreign_port, &mut buffer).unwrap().is_none());
    assert_eq!(discovery.answered.len(), 1);
}

#[test]
fn retry_ignores_stale_and_wrong_endpoint_offers() {
    #[cfg(target_os = "linux")]
    let client_ip = Ipv4Addr::new(127, 0, 0, 2);
    #[cfg(not(target_os = "linux"))]
    let client_ip = LOOPBACK;
    let (host, laptop, _) = profiles_at(&PKCS_ECDSA_P256_SHA256, client_ip);
    let server = socket();
    let alternate = socket();
    let outside = socket();
    let ports = [
        server.local_addr().unwrap().port(),
        alternate.local_addr().unwrap().port(),
    ];
    #[cfg(target_os = "linux")]
    let foreign_ip = UdpSocket::bind((client_ip, ports[0])).unwrap();
    let deadline = Instant::now() + TEST_WINDOW;
    thread::scope(|scope| {
        let peer = scope.spawn(|| {
            let pair = pair_identity(&host);
            let signer = signer(&host).unwrap();
            let mut buffer = [0; MAX_DATAGRAM + 1];
            let (query, source) = checked_packet(&server, &mut buffer, deadline);
            assert_eq!(source.ip(), IpAddr::V4(laptop.client_ip));
            assert_ne!(source.port(), 0);
            let scope = Scope {
                pair: &pair,
                laptop_port: source.port(),
                rendezvous_port: ports[0],
            };
            let first = Packet::parse(query, Role::Laptop, OPENING).unwrap();
            assert!(first.verify(&host, scope));
            let first_nonce = first.nonce;
            let (query, again) = checked_packet(&server, &mut buffer, deadline);
            let next = Packet::parse(query, Role::Laptop, OPENING).unwrap();
            assert!(next.verify(&host, scope));
            assert_eq!(source, again);
            assert_ne!(first_nonce, next.nonce);
            let fresh_nonce = next.nonce;
            let alternate_scope = Scope {
                rendezvous_port: ports[1],
                ..scope
            };
            for expected_nonce in [first_nonce, fresh_nonce] {
                let (query, alternate_source) = checked_packet(&alternate, &mut buffer, deadline);
                let query = Packet::parse(query, Role::Laptop, OPENING).unwrap();
                assert_eq!(alternate_source, source);
                assert_eq!(query.nonce, expected_nonce);
                assert!(query.verify(&host, alternate_scope));
                assert!(!query.verify(&host, scope));
            }
            let respond = |from: &UdpSocket, nonce, port, scope| {
                let packet = seal(
                    signer.as_ref(),
                    PacketSpec {
                        role: Role::Host,
                        opening: OPENING,
                        nonce,
                        tcp_port: port,
                    },
                    scope,
                )
                .unwrap();
                from.send_to(&packet, source).unwrap();
            };
            respond(&server, &first_nonce, TCP_PORT + 1, scope);
            respond(&alternate, &fresh_nonce, TCP_PORT + 2, scope);
            respond(
                &outside,
                &fresh_nonce,
                TCP_PORT + 3,
                Scope {
                    rendezvous_port: outside.local_addr().unwrap().port(),
                    ..scope
                },
            );
            #[cfg(target_os = "linux")]
            respond(&foreign_ip, &fresh_nonce, TCP_PORT + 4, scope);
            respond(&alternate, &fresh_nonce, TCP_PORT, alternate_scope);
        });
        assert_eq!(
            discover_ports(
                &laptop,
                OPENING,
                deadline,
                || Ok(()),
                ProbePorts {
                    ports: &ports,
                    send,
                }
            )
            .unwrap(),
            SocketAddr::new(laptop.host.ip(), TCP_PORT)
        );
        peer.join().unwrap();
    });
}

#[test]
fn discovery_honors_cancel_and_deadline() {
    let (_, laptop, _) = profiles(&PKCS_ECDSA_P256_SHA256);
    let peer = socket();
    let ports = [peer.local_addr().unwrap().port()];
    let deadline = Instant::now() + TEST_WINDOW;
    let error = discover_ports(
        &laptop,
        OPENING,
        deadline,
        || Err("stopped".into()),
        ProbePorts {
            ports: &ports,
            send,
        },
    )
    .unwrap_err();
    assert_eq!(error.to_string(), "stopped");
    assert!(
        receive(&peer, &mut [0; MAX_DATAGRAM + 1])
            .unwrap()
            .is_none()
    );
    let error = discover_ports(
        &laptop,
        OPENING,
        Instant::now() + Duration::from_millis(40),
        || Ok(()),
        ProbePorts {
            ports: &ports,
            send,
        },
    )
    .unwrap_err();
    assert_eq!(
        error.downcast_ref::<io::Error>().unwrap().kind(),
        io::ErrorKind::TimedOut
    );
}
