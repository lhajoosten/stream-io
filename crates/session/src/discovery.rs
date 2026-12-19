//! Signed UDP queries for the approved desktop opening. The offer is an
//! address hint. The TCP connection still requires the installed pair's pinned mTLS.
use crate::{Profile, Result, Role, policy::sha256};
use ring::rand::{SecureRandom, SystemRandom};
use rustls::{SignatureScheme, pki_types::SignatureVerificationAlgorithm, sign::Signer};
use std::{
    collections::HashSet,
    io,
    net::{IpAddr, SocketAddr, UdpSocket},
    thread,
    time::{Duration, Instant},
};
use webpki::EndEntityCert;

const RENDEZVOUS_PORTS: &[u16] = &[49017, 40491, 30491, 20491, 60491];
const DOMAIN: &[u8] = b"Stream I/O desktop LAN discovery v1\0";
const NONCE_LEN: usize = 32;
// Domain, explicit enrollment role (Host=1, Laptop=2), opening, nonce,
// big-endian TCP port (zero for a query), and big-endian signature scheme.
const HEADER_LEN: usize = DOMAIN.len() + 1 + 4 + NONCE_LEN + 2 + 2;
const MAX_SIGNATURE: usize = 1024; // RSA through 8192 bits
const MAX_DATAGRAM: usize = HEADER_LEN + MAX_SIGNATURE;
// Cover 300 seconds of retries at the normal cadence without unbounded state
// or evicting an already answered nonce from this listener's replay set.
const MAX_ANSWERED: usize = 1024;
const RETRY_INTERVAL: Duration = Duration::from_millis(400);
const POLL_INTERVAL: Duration = Duration::from_millis(10);
#[cfg(windows)]
const WSAEMSGSIZE: i32 = 10040;
#[cfg(windows)]
const WSAEACCES: i32 = 10013;

type Nonce = [u8; NONCE_LEN];

fn rendezvous_ports(configured: &u16) -> &[u16] {
    if cfg!(feature = "loopback-fixture") {
        std::slice::from_ref(configured)
    } else {
        RENDEZVOUS_PORTS
    }
}

pub(crate) struct HostDiscovery {
    socket: UdpSocket,
    opening: [u8; 4],
    tcp_port: u16,
    rendezvous_port: u16,
    pair: [u8; 32],
    signer: Box<dyn Signer>,
    answered: HashSet<Nonce>,
}

impl HostDiscovery {
    pub(crate) fn bind(profile: &Profile, opening: &[u8; 4], tcp_port: u16) -> Result<Self> {
        Self::bind_ports(
            profile,
            opening,
            tcp_port,
            rendezvous_ports(&profile.host.port()),
        )
    }

    fn bind_ports(
        profile: &Profile,
        opening: &[u8; 4],
        tcp_port: u16,
        ports: &[u16],
    ) -> Result<Self> {
        if profile.role != Role::Host || tcp_port == 0 || ports.is_empty() {
            return Err("invalid host discovery configuration".into());
        }
        let socket = bind_rendezvous(profile.host.ip(), ports)?;
        let rendezvous_port = socket.local_addr()?.port();
        Ok(Self {
            socket,
            opening: *opening,
            tcp_port,
            rendezvous_port,
            pair: pair_identity(profile),
            signer: signer(profile)?,
            answered: HashSet::new(),
        })
    }

    // Called with current Host authorization. Handle at most one datagram per
    // call so the listener keeps servicing Stop, expiry and TCP admission.
    pub(crate) fn poll(&mut self, profile: &Profile, deadline: Instant) -> Result<bool> {
        if Instant::now() >= deadline || self.answered.len() >= MAX_ANSWERED {
            return Ok(false);
        }
        let mut bytes = [0; MAX_DATAGRAM + 1];
        let Some((packet, source)) = receive(&self.socket, &mut bytes)? else {
            return Ok(false);
        };
        let Some(challenge) = self.challenge(profile, packet, source) else {
            return Ok(false);
        };
        let scope = Scope {
            pair: &self.pair,
            laptop_port: source.port(),
            rendezvous_port: self.rendezvous_port,
        };
        let offer = seal(
            self.signer.as_ref(),
            PacketSpec {
                role: Role::Host,
                opening: &self.opening,
                nonce: &challenge.nonce,
                tcp_port: self.tcp_port,
            },
            scope,
        )?;
        if Instant::now() >= deadline || !send(&self.socket, &offer, source)? {
            return Ok(false);
        }
        self.answered.insert(challenge.nonce);
        Ok(true)
    }
    fn challenge<'a>(
        &self,
        profile: &Profile,
        packet: &'a [u8],
        source: SocketAddr,
    ) -> Option<Packet<'a>> {
        if source.ip() != IpAddr::V4(profile.client_ip) || source.port() == 0 {
            return None;
        }
        let challenge = Packet::parse(packet, Role::Laptop, &self.opening)?;
        let scope = Scope {
            pair: &self.pair,
            laptop_port: source.port(),
            rendezvous_port: self.rendezvous_port,
        };
        if self.answered.contains(&challenge.nonce) || !challenge.verify(profile, scope) {
            return None;
        }
        Some(challenge)
    }
}

pub(crate) fn discover(
    profile: &Profile,
    opening: &[u8; 4],
    deadline: Instant,
    active: impl FnMut() -> Result<()>,
) -> Result<SocketAddr> {
    discover_ports(
        profile,
        opening,
        deadline,
        active,
        ProbePorts {
            ports: rendezvous_ports(&profile.host.port()),
            send,
        },
    )
}

struct ProbePorts<'a, F> {
    ports: &'a [u16],
    send: F,
}

fn discover_ports(
    profile: &Profile,
    opening: &[u8; 4],
    deadline: Instant,
    mut active: impl FnMut() -> Result<()>,
    probes: ProbePorts<'_, impl FnMut(&UdpSocket, &[u8], SocketAddr) -> io::Result<bool>>,
) -> Result<SocketAddr> {
    let ProbePorts {
        ports,
        send: mut send_probe,
    } = probes;
    let mut discovery = DiscoveryClient::new(profile, opening, deadline, &mut active, ports)?;
    let mut next_send = Instant::now();
    let mut bytes = [0; MAX_DATAGRAM + 1];
    loop {
        active()?;
        remaining(deadline)?;
        if let Some(endpoint) = discovery.offer(&mut bytes)? {
            active()?;
            remaining(deadline)?;
            return Ok(endpoint);
        }
        if Instant::now() >= next_send {
            discovery.probe(deadline, &mut active, &mut send_probe)?;
            next_send = Instant::now() + RETRY_INTERVAL;
        }
        thread::sleep(remaining(deadline)?.min(POLL_INTERVAL));
    }
}

struct DiscoveryClient<'a> {
    profile: &'a Profile,
    opening: &'a [u8; 4],
    ports: &'a [u16],
    pair: [u8; 32],
    laptop_port: u16,
    socket: UdpSocket,
    signer: Box<dyn Signer>,
    challenge: Nonce,
    probed_ports: Vec<u16>,
}

impl<'a> DiscoveryClient<'a> {
    fn new(
        profile: &'a Profile,
        opening: &'a [u8; 4],
        deadline: Instant,
        active: &mut impl FnMut() -> Result<()>,
        ports: &'a [u16],
    ) -> Result<Self> {
        if profile.role != Role::Laptop || ports.is_empty() || ports.contains(&0) {
            return Err("invalid laptop discovery configuration".into());
        }
        active()?;
        remaining(deadline)?;
        let socket = bind(SocketAddr::new(profile.client_ip.into(), 0))?;
        Ok(DiscoveryClient {
            profile,
            opening,
            ports,
            pair: pair_identity(profile),
            laptop_port: socket.local_addr()?.port(),
            socket,
            signer: signer(profile)?,
            challenge: [0; NONCE_LEN],
            probed_ports: Vec::with_capacity(ports.len()),
        })
    }

    fn scope(&self, rendezvous_port: u16) -> Scope<'_> {
        Scope {
            pair: &self.pair,
            laptop_port: self.laptop_port,
            rendezvous_port,
        }
    }

    fn offer(&self, bytes: &mut [u8; MAX_DATAGRAM + 1]) -> Result<Option<SocketAddr>> {
        let Some((packet, source)) = receive(&self.socket, bytes)? else {
            return Ok(None);
        };
        if source.ip() != self.profile.host.ip() || !self.probed_ports.contains(&source.port()) {
            return Ok(None);
        }
        let Some(offer) = Packet::parse(packet, Role::Host, self.opening) else {
            return Ok(None);
        };
        if self.challenge != offer.nonce || !offer.verify(self.profile, self.scope(source.port())) {
            return Ok(None);
        }
        Ok(Some(SocketAddr::new(
            self.profile.host.ip(),
            offer.tcp_port,
        )))
    }

    fn probe(
        &mut self,
        deadline: Instant,
        active: &mut impl FnMut() -> Result<()>,
        send_probe: &mut impl FnMut(&UdpSocket, &[u8], SocketAddr) -> io::Result<bool>,
    ) -> Result<()> {
        SystemRandom::new()
            .fill(&mut self.challenge)
            .map_err(|_| "random source failed")?;
        self.probed_ports.clear();
        let mut denied = 0;
        let mut first_denial = None;
        for &port in self.ports {
            let query = seal(
                self.signer.as_ref(),
                PacketSpec {
                    role: Role::Laptop,
                    opening: self.opening,
                    nonce: &self.challenge,
                    tcp_port: 0,
                },
                self.scope(port),
            )?;
            active()?;
            remaining(deadline)?;
            match send_probe(
                &self.socket,
                &query,
                SocketAddr::new(self.profile.host.ip(), port),
            ) {
                Ok(true) => self.probed_ports.push(port),
                Ok(false) => (),
                Err(error) if error.kind() == io::ErrorKind::PermissionDenied => {
                    denied += 1;
                    first_denial.get_or_insert(error);
                }
                Err(error) => return Err(error.into()),
            }
        }
        all_ports_denied(first_denial, denied, self.ports.len())
    }
}

fn all_ports_denied(first: Option<io::Error>, denied: usize, total: usize) -> Result<()> {
    if let Some(error) = first
        && denied == total
    {
        return Err(error.into());
    }
    Ok(())
}

fn remaining(deadline: Instant) -> io::Result<Duration> {
    let delay = deadline.saturating_duration_since(Instant::now());
    if delay.is_zero() {
        return Err(io::Error::new(
            io::ErrorKind::TimedOut,
            "paired gaming PC did not answer discovery",
        ));
    }
    Ok(delay)
}

fn bind(address: SocketAddr) -> io::Result<UdpSocket> {
    configure(UdpSocket::bind(address)?)
}

fn bind_rendezvous(ip: IpAddr, ports: &[u16]) -> io::Result<UdpSocket> {
    for &port in ports {
        match UdpSocket::bind(SocketAddr::new(ip, port)) {
            Ok(socket) => return configure(socket),
            Err(error) if error.kind() == io::ErrorKind::AddrInUse => (),
            // Winsock can report a reserved port as access denied at bind.
            #[cfg(windows)]
            Err(error) if error.raw_os_error() == Some(WSAEACCES) => (),
            Err(error) => return Err(error),
        }
    }
    Err(io::Error::new(
        io::ErrorKind::AddrInUse,
        "no desktop discovery UDP port is available on the enrolled address",
    ))
}

fn configure(socket: UdpSocket) -> io::Result<UdpSocket> {
    socket.set_ttl(1)?;
    socket.set_nonblocking(true)?;
    Ok(socket)
}

fn transient(error: &io::Error) -> bool {
    matches!(
        error.kind(),
        io::ErrorKind::WouldBlock
            | io::ErrorKind::Interrupted
            | io::ErrorKind::ConnectionReset
            | io::ErrorKind::ConnectionRefused
    )
}

fn receive<'a>(
    socket: &UdpSocket,
    buffer: &'a mut [u8; MAX_DATAGRAM + 1],
) -> io::Result<Option<(&'a [u8], SocketAddr)>> {
    match socket.recv_from(buffer) {
        Ok((len, source)) if len <= MAX_DATAGRAM => Ok(Some((&buffer[..len], source))),
        Ok(_) => Ok(None),
        // Unlike Unix truncation, Winsock signals an oversized datagram with
        // WSAEMSGSIZE, and reports asynchronous ICMP errors as reset/refused.
        #[cfg(windows)]
        Err(error) if error.raw_os_error() == Some(WSAEMSGSIZE) => Ok(None),
        Err(error) if transient(&error) => Ok(None),
        Err(error) => Err(error),
    }
}

fn send(socket: &UdpSocket, bytes: &[u8], target: SocketAddr) -> io::Result<bool> {
    match socket.send_to(bytes, target) {
        Ok(sent) if sent == bytes.len() => Ok(true),
        Ok(_) => Err(io::Error::new(io::ErrorKind::WriteZero, "short UDP write")),
        Err(error) if transient(&error) => Ok(false),
        Err(error) => Err(error),
    }
}

fn pair_identity(profile: &Profile) -> [u8; 32] {
    let (host, laptop) = match profile.role {
        Role::Host => (&profile.identity, &profile.peer),
        Role::Laptop => (&profile.peer, &profile.identity),
    };
    sha256(&[sha256(host), sha256(laptop)].concat())
}

#[derive(Clone, Copy)]
struct Scope<'a> {
    pair: &'a [u8; 32],
    laptop_port: u16,
    rendezvous_port: u16,
}

impl Scope<'_> {
    fn transcript(self, header: &[u8]) -> Vec<u8> {
        [
            header,
            self.pair,
            &self.laptop_port.to_be_bytes(),
            &self.rendezvous_port.to_be_bytes(),
        ]
        .concat()
    }
}

const SCHEMES: &[SignatureScheme] = &[
    SignatureScheme::ECDSA_NISTP256_SHA256,
    SignatureScheme::ECDSA_NISTP384_SHA384,
    SignatureScheme::ED25519,
    SignatureScheme::RSA_PSS_SHA256,
];

fn signer(profile: &Profile) -> Result<Box<dyn Signer>> {
    let provider = rustls::crypto::ring::default_provider();
    provider
        .key_provider
        .load_private_key(profile.key()?)?
        .choose_scheme(SCHEMES)
        .ok_or_else(|| "unsupported discovery signing key".into())
}

fn verification_algorithm(
    scheme: SignatureScheme,
) -> Option<&'static dyn SignatureVerificationAlgorithm> {
    use webpki::ring;
    match scheme {
        SignatureScheme::ECDSA_NISTP256_SHA256 => Some(ring::ECDSA_P256_SHA256),
        SignatureScheme::ECDSA_NISTP384_SHA384 => Some(ring::ECDSA_P384_SHA384),
        SignatureScheme::ED25519 => Some(ring::ED25519),
        SignatureScheme::RSA_PSS_SHA256 => Some(ring::RSA_PSS_2048_8192_SHA256_LEGACY_KEY),
        _ => None,
    }
}

struct PacketSpec<'a> {
    role: Role,
    opening: &'a [u8; 4],
    nonce: &'a Nonce,
    tcp_port: u16,
}

fn seal(signer: &dyn Signer, spec: PacketSpec<'_>, scope: Scope<'_>) -> Result<Vec<u8>> {
    let PacketSpec {
        role,
        opening,
        nonce,
        tcp_port,
    } = spec;
    let mut packet = [
        DOMAIN,
        &[role as u8],
        opening,
        nonce,
        &tcp_port.to_be_bytes(),
        &signer.scheme().to_array(),
    ]
    .concat();
    let signature = signer.sign(&scope.transcript(&packet))?;
    if signature.is_empty() || signature.len() > MAX_SIGNATURE {
        return Err("invalid discovery signature length".into());
    }
    packet.extend(signature);
    Ok(packet)
}

struct Packet<'a> {
    header: &'a [u8],
    nonce: Nonce,
    tcp_port: u16,
    scheme: SignatureScheme,
    signature: &'a [u8],
}

impl<'a> Packet<'a> {
    fn parse(bytes: &'a [u8], role: Role, opening: &[u8; 4]) -> Option<Self> {
        let (header, signature) = bytes.split_at_checked(HEADER_LEN)?;
        if signature.is_empty() || signature.len() > MAX_SIGNATURE {
            return None;
        }
        let rest = header.strip_prefix(DOMAIN)?.strip_prefix(&[role as u8])?;
        let rest = rest.strip_prefix(opening)?;
        let (nonce, rest) = rest.split_first_chunk::<NONCE_LEN>()?;
        let (port, rest) = rest.split_first_chunk::<2>()?;
        let tcp_port = u16::from_be_bytes(*port);
        if (role == Role::Host) != (tcp_port != 0) {
            return None;
        }
        let scheme = SignatureScheme::from(u16::from_be_bytes(rest.try_into().ok()?));
        Some(Self {
            header,
            nonce: *nonce,
            tcp_port,
            scheme,
            signature,
        })
    }

    fn verify(&self, profile: &Profile, scope: Scope<'_>) -> bool {
        let Some(algorithm) = verification_algorithm(self.scheme) else {
            return false;
        };
        EndEntityCert::try_from(&profile.peer)
            .and_then(|cert| {
                cert.verify_signature(algorithm, &scope.transcript(self.header), self.signature)
            })
            .is_ok()
    }
}

#[cfg(all(test, feature = "live-test"))]
mod tests;
