use std::{
    io::{self, Read, Write},
    net::{Ipv4Addr, SocketAddrV4, TcpListener, TcpStream},
    sync::Arc,
    thread,
    time::{Duration, Instant},
};

use rcgen::{
    BasicConstraints, CertificateParams, CertifiedIssuer, DnType,
    ExtendedKeyUsagePurpose::{ClientAuth, ServerAuth},
    IsCa, KeyPair, KeyUsagePurpose, PKCS_ECDSA_P256_SHA256,
};
use rustls::{
    ClientConfig, ClientConnection, Connection, HandshakeKind, ProtocolVersion, RootCertStore,
    ServerConfig, ServerConnection,
    client::Resumption,
    pki_types::{CertificateDer, PrivatePkcs8KeyDer, ServerName},
    server::{NoServerSessionStorage, WebPkiClientVerifier},
};
use socket2::{Domain, Protocol, Socket, Type};
use subtle::ConstantTimeEq;
use time::OffsetDateTime;
use zeroize::Zeroizing;

pub const LOOPBACK: Ipv4Addr = Ipv4Addr::LOCALHOST;
pub const TIMEOUT: Duration = Duration::from_secs(4);
pub type Pin = [u8; 32];

pub fn reject(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

pub fn remaining(deadline: Instant, message: &'static str) -> io::Result<Duration> {
    deadline
        .checked_duration_since(Instant::now())
        .filter(|time| !time.is_zero())
        .ok_or_else(|| io::Error::new(io::ErrorKind::TimedOut, message))
}

pub fn digest(bytes: &[u8]) -> Pin {
    ring::digest::digest(&ring::digest::SHA256, bytes)
        .as_ref()
        .try_into()
        .unwrap()
}

pub struct Identity {
    pub cert: CertificateDer<'static>,
    pub key: Zeroizing<Vec<u8>>,
}

impl Identity {
    pub fn pin(&self) -> Pin {
        digest(self.cert.as_ref())
    }

    fn key(&self) -> PrivatePkcs8KeyDer<'static> {
        PrivatePkcs8KeyDer::from(self.key.to_vec())
    }
}

pub struct Identities {
    pub root: CertificateDer<'static>,
    pub host: Identity,
    pub laptop: Identity,
    #[cfg(test)]
    pub alternate: Identity,
}

impl Identities {
    pub fn generate() -> io::Result<Self> {
        fn generate() -> Result<Identities, rcgen::Error> {
            let now = OffsetDateTime::now_utc();
            let mut ca = CertificateParams::default();
            ca.not_before = now - time::Duration::minutes(5);
            ca.not_after = now + time::Duration::days(1);
            ca.distinguished_name
                .push(DnType::CommonName, "stream-io-loopback-test-ca");
            ca.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
            ca.key_usages = vec![KeyUsagePurpose::KeyCertSign, KeyUsagePurpose::CrlSign];
            let ca_key = Zeroizing::new(KeyPair::generate_for(&PKCS_ECDSA_P256_SHA256)?);
            let issuer = CertifiedIssuer::self_signed(ca.clone(), &*ca_key)?;

            let issue = |serial: u64, usage| -> Result<Identity, rcgen::Error> {
                let mut leaf = CertificateParams::new(vec![LOOPBACK.to_string()])?;
                leaf.not_before = ca.not_before;
                leaf.not_after = ca.not_after;
                leaf.distinguished_name.push(DnType::CommonName, "fixture");
                leaf.is_ca = IsCa::ExplicitNoCa;
                leaf.use_authority_key_identifier_extension = true;
                leaf.serial_number = Some(serial.into());
                leaf.key_usages = vec![KeyUsagePurpose::DigitalSignature];
                leaf.extended_key_usages = vec![usage];
                let key = Zeroizing::new(KeyPair::generate_for(&PKCS_ECDSA_P256_SHA256)?);
                Ok(Identity {
                    cert: leaf.signed_by(&*key, &issuer)?.der().clone(),
                    key: Zeroizing::new(key.serialize_der()),
                })
            };

            Ok(Identities {
                root: issuer.der().clone(),
                host: issue(1, ServerAuth)?,
                laptop: issue(2, ClientAuth)?,
                #[cfg(test)]
                alternate: issue(4, ClientAuth)?,
            })
        }

        generate().map_err(|_| io::Error::other("could not generate disposable test identities"))
    }
}

fn roots(root: CertificateDer<'static>) -> io::Result<RootCertStore> {
    let mut store = RootCertStore::empty();
    store.add(root).map_err(io::Error::other)?;
    Ok(store)
}

pub fn server_config(
    root: CertificateDer<'static>,
    identity: &Identity,
) -> io::Result<Arc<ServerConfig>> {
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let verifier =
        WebPkiClientVerifier::builder_with_provider(Arc::new(roots(root)?), provider.clone())
            .build()
            .map_err(io::Error::other)?;
    let mut config = ServerConfig::builder_with_provider(provider)
        .with_protocol_versions(&[&rustls::version::TLS13])
        .map_err(io::Error::other)?
        .with_client_cert_verifier(verifier)
        .with_single_cert(vec![identity.cert.clone()], identity.key().into())
        .map_err(io::Error::other)?;
    config.session_storage = Arc::new(NoServerSessionStorage {});
    config.send_tls13_tickets = 0;
    Ok(Arc::new(config))
}

pub fn client_config(
    root: CertificateDer<'static>,
    identity: Option<&Identity>,
) -> io::Result<Arc<ClientConfig>> {
    let builder =
        ClientConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
            .with_protocol_versions(&[&rustls::version::TLS13])
            .map_err(io::Error::other)?
            .with_root_certificates(roots(root)?);
    let mut config = match identity {
        Some(leaf) => builder
            .with_client_auth_cert(vec![leaf.cert.clone()], leaf.key().into())
            .map_err(io::Error::other)?,
        None => builder.with_no_client_auth(),
    };
    config.resumption = Resumption::disabled();
    Ok(Arc::new(config))
}

fn socket() -> io::Result<Socket> {
    let socket = Socket::new(Domain::IPV4, Type::STREAM, Some(Protocol::TCP))?;
    socket.bind(&SocketAddrV4::new(LOOPBACK, 0).into())?;
    Ok(socket)
}

pub fn listen() -> io::Result<TcpListener> {
    let socket = socket()?;
    socket.listen(1)?;
    socket.set_nonblocking(true)?;
    Ok(socket.into())
}

pub fn port(listener: &TcpListener) -> io::Result<u16> {
    Ok(listener.local_addr()?.port())
}

struct TimedSocket {
    raw: TcpStream,
    deadline: Instant,
}

impl Read for TimedSocket {
    fn read(&mut self, data: &mut [u8]) -> io::Result<usize> {
        self.raw.set_read_timeout(Some(remaining(
            self.deadline,
            "replay read deadline exceeded",
        )?))?;
        self.raw.read(data)
    }
}

impl Write for TimedSocket {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        self.raw.set_write_timeout(Some(remaining(
            self.deadline,
            "replay write deadline exceeded",
        )?))?;
        self.raw.write(data)
    }

    fn write_vectored(&mut self, data: &[io::IoSlice<'_>]) -> io::Result<usize> {
        // rustls can queue multiple records when sending a fatal alert.
        self.raw.set_write_timeout(Some(remaining(
            self.deadline,
            "replay write deadline exceeded",
        )?))?;
        self.raw.write_vectored(data)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.raw.flush()
    }
}

pub struct Tls {
    session: Connection,
    socket: TimedSocket,
}

impl Tls {
    fn handshake(mut session: Connection, socket: TcpStream) -> io::Result<Self> {
        if socket.local_addr()?.ip() != LOOPBACK || socket.peer_addr()?.ip() != LOOPBACK {
            return Err(reject("only IPv4 loopback endpoints are allowed"));
        }
        socket.set_nonblocking(false)?;
        let mut socket = TimedSocket {
            raw: socket,
            deadline: Instant::now() + TIMEOUT,
        };
        while session.is_handshaking() {
            session.complete_io(&mut socket)?;
        }
        if session.protocol_version() != Some(ProtocolVersion::TLSv1_3)
            || session.handshake_kind() != Some(HandshakeKind::Full)
        {
            return Err(reject("expected a fresh TLS 1.3 connection"));
        }
        Ok(Self { session, socket })
    }

    pub fn peer_pin(&self) -> io::Result<Pin> {
        self.session
            .peer_certificates()
            .and_then(|chain| chain.first())
            .map(|certificate| digest(certificate.as_ref()))
            .ok_or_else(|| reject("missing authenticated peer"))
    }

    fn require_pin(self, expected: &Pin) -> io::Result<Self> {
        if self.peer_pin()?.ct_eq(expected).into() {
            Ok(self)
        } else {
            Err(reject("peer certificate is not enrolled"))
        }
    }

    pub fn read(&mut self, output: &mut [u8], deadline: Instant) -> io::Result<usize> {
        self.socket.deadline = deadline;
        loop {
            let result = self.session.reader().read(output);
            if !matches!(&result, Err(error) if error.kind() == io::ErrorKind::WouldBlock) {
                return result;
            }
            self.session.complete_io(&mut self.socket)?;
        }
    }

    pub fn send(&mut self, body: &[u8]) -> io::Result<()> {
        self.socket.deadline = Instant::now() + TIMEOUT;
        self.session.writer().write_all(body)?;
        self.session.complete_io(&mut self.socket)?;
        Ok(())
    }

    #[cfg(test)]
    pub fn peer_addr(&self) -> io::Result<std::net::SocketAddr> {
        self.socket.raw.peer_addr()
    }

    #[cfg(test)]
    pub fn local_addr(&self) -> io::Result<std::net::SocketAddr> {
        self.socket.raw.local_addr()
    }

    #[cfg(test)]
    pub fn close_notify(&mut self, deadline: Instant) -> io::Result<()> {
        self.socket.deadline = deadline;
        self.session.send_close_notify();
        self.session.complete_io(&mut self.socket)?;
        Ok(())
    }

    #[cfg(test)]
    pub fn wait_close_notify(&mut self, deadline: Instant) -> io::Result<()> {
        if self.read(&mut [0], deadline)? != 0 {
            return Err(reject("application data after subscription"));
        }
        Ok(())
    }
}

fn accept_authenticated(listener: &TcpListener, config: Arc<ServerConfig>) -> io::Result<Tls> {
    if listener.local_addr()?.ip() != LOOPBACK {
        return Err(reject("only an IPv4 loopback listener is allowed"));
    }
    let deadline = Instant::now() + TIMEOUT;
    let raw = loop {
        match listener.accept() {
            Ok((socket, _)) => break socket,
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                let left = remaining(deadline, "loopback accept deadline exceeded")?;
                thread::sleep(left.min(Duration::from_millis(5)));
            }
            Err(error) => return Err(error),
        }
    };
    let session = ServerConnection::new(config).map_err(io::Error::other)?;
    Tls::handshake(session.into(), raw)
}

pub fn accept(listener: &TcpListener, config: Arc<ServerConfig>, pin: &Pin) -> io::Result<Tls> {
    accept_authenticated(listener, config)?.require_pin(pin)
}

#[cfg(test)]
pub fn accept_for_policy(listener: &TcpListener, config: Arc<ServerConfig>) -> io::Result<Tls> {
    accept_authenticated(listener, config)
}

pub fn connect(port: u16, config: Arc<ClientConfig>, pin: &Pin) -> io::Result<Tls> {
    connect_expect(port, config, pin, LOOPBACK)
}

pub fn connect_expect(
    port: u16,
    config: Arc<ClientConfig>,
    pin: &Pin,
    expected_ip: Ipv4Addr,
) -> io::Result<Tls> {
    let socket = socket()?;
    socket.connect_timeout(&SocketAddrV4::new(LOOPBACK, port).into(), TIMEOUT)?;
    let session = ClientConnection::new(config, ServerName::IpAddress(expected_ip.into()))
        .map_err(io::Error::other)?;
    Tls::handshake(session.into(), socket.into())?.require_pin(pin)
}

#[cfg(test)]
mod timed_socket_tests {
    use super::*;

    #[test]
    fn vectored_write_delivers_all_short_slices_and_respects_deadline() {
        let listener = TcpListener::bind((LOOPBACK, 0)).unwrap();
        let raw = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        let (mut peer, _) = listener.accept().unwrap();
        peer.set_read_timeout(Some(TIMEOUT)).unwrap();
        let mut socket = TimedSocket {
            raw,
            deadline: Instant::now() + TIMEOUT,
        };
        let parts = [io::IoSlice::new(b"first"), io::IoSlice::new(b"second")];
        assert_eq!(socket.write_vectored(&parts).unwrap(), 11);
        let mut received = [0; 11];
        peer.read_exact(&mut received).unwrap();
        assert_eq!(&received, b"firstsecond");

        socket.deadline = Instant::now();
        assert_eq!(
            socket.write_vectored(&parts).unwrap_err().kind(),
            io::ErrorKind::TimedOut
        );
    }
}
