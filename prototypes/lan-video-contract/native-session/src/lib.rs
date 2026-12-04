//! One explicitly enrolled pair, with no system roots or network enrollment.
use ring::rand::{SecureRandom, SystemRandom};
use rustls::{
    ClientConfig, ClientConnection, RootCertStore, ServerConfig, ServerConnection, StreamOwned,
    pki_types::{CertificateDer, PrivateKeyDer, ServerName},
    server::WebPkiClientVerifier,
};
use std::{
    error::Error,
    fs,
    io::{self, Read, Write},
    net::{IpAddr, Ipv4Addr, Shutdown, SocketAddr, TcpListener, TcpStream},
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

type Result<T> = std::result::Result<T, Box<dyn Error + Send + Sync>>;
const IO_TIMEOUT: Duration = Duration::from_secs(5);
const MAX_SESSION: Duration = Duration::from_secs(120);

#[derive(Debug)]
pub struct ListenerExpired;
impl std::fmt::Display for ListenerExpired {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("listener expired")
    }
}
impl Error for ListenerExpired {}

pub struct Profile {
    root: CertificateDer<'static>,
    identity: CertificateDer<'static>,
    key: Vec<u8>,
    peer: CertificateDer<'static>,
    pub host: SocketAddr,
    pub client_ip: Ipv4Addr,
}
impl Profile {
    pub fn load(dir: &Path) -> Result<Self> {
        let read = |name| -> Result<Vec<u8>> {
            let mut bytes = Vec::new();
            fs::File::open(dir.join(name))?
                .take(16385)
                .read_to_end(&mut bytes)?;
            if bytes.is_empty() || bytes.len() > 16384 {
                return Err("invalid profile file length".into());
            }
            Ok(bytes)
        };
        let text =
            |name| -> Result<String> { Ok(String::from_utf8(read(name)?)?.trim().to_owned()) };
        let host: SocketAddr = text("host-address.txt")?.parse()?;
        let client_ip: Ipv4Addr = text("client-ip.txt")?.parse()?;
        if !matches!(host.ip(), IpAddr::V4(ip) if private(ip))
            || !private(client_ip)
            || host.port() == 0
        {
            return Err("pair must use private IPv4 addresses and a nonzero port".into());
        }
        Ok(Self {
            root: read("root.der")?.into(),
            identity: read("identity.der")?.into(),
            key: read("identity-key.der")?,
            peer: read("peer.der")?.into(),
            host,
            client_ip,
        })
    }
    fn roots(&self) -> Result<RootCertStore> {
        let mut roots = RootCertStore::empty();
        roots.add(self.root.clone())?;
        Ok(roots)
    }
    fn key(&self) -> Result<PrivateKeyDer<'static>> {
        Ok(PrivateKeyDer::try_from(self.key.clone()).map_err(|_| "invalid DER private key")?)
    }
    fn client_config(&self) -> Result<Arc<ClientConfig>> {
        let provider = Arc::new(rustls::crypto::ring::default_provider());
        let mut c = ClientConfig::builder_with_provider(provider)
            .with_protocol_versions(&[&rustls::version::TLS13])?
            .with_root_certificates(self.roots()?)
            .with_client_auth_cert(vec![self.identity.clone()], self.key()?)?;
        c.resumption = rustls::client::Resumption::disabled();
        c.enable_early_data = false;
        Ok(Arc::new(c))
    }
    fn server_config(&self) -> Result<Arc<ServerConfig>> {
        let provider = Arc::new(rustls::crypto::ring::default_provider());
        let verifier =
            WebPkiClientVerifier::builder_with_provider(Arc::new(self.roots()?), provider.clone())
                .build()?;
        let mut c = ServerConfig::builder_with_provider(provider)
            .with_protocol_versions(&[&rustls::version::TLS13])?
            .with_client_cert_verifier(verifier)
            .with_single_cert(vec![self.identity.clone()], self.key()?)?;
        c.send_tls13_tickets = 0;
        c.max_early_data_size = 0;
        Ok(Arc::new(c))
    }
}
fn private(ip: Ipv4Addr) -> bool {
    ip.is_private() && !ip.is_unspecified()
}
// Every socket read and write is capped by an absolute phase deadline, even
// when a peer drips partial TLS records. Polling uses a shorter per-read cap.
struct DeadlineSocket {
    tcp: TcpStream,
    deadline: Instant,
    read_cap: Duration,
}
impl DeadlineSocket {
    fn new(tcp: TcpStream) -> Self {
        Self {
            tcp,
            deadline: Instant::now() + IO_TIMEOUT,
            read_cap: IO_TIMEOUT,
        }
    }
    fn phase(&mut self, duration: Duration, read_cap: Duration) {
        self.deadline = Instant::now() + duration;
        self.read_cap = read_cap;
    }
    fn remaining(&self, cap: Duration) -> io::Result<Duration> {
        let remaining = self
            .deadline
            .checked_duration_since(Instant::now())
            .ok_or_else(|| io::Error::new(io::ErrorKind::TimedOut, "phase deadline"))?;
        if remaining.is_zero() {
            return Err(io::Error::new(io::ErrorKind::TimedOut, "phase deadline"));
        }
        Ok(remaining.min(cap))
    }
}
impl Read for DeadlineSocket {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.tcp
            .set_read_timeout(Some(self.remaining(self.read_cap)?))?;
        self.tcp.read(buf)
    }
}
impl Write for DeadlineSocket {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.tcp
            .set_write_timeout(Some(self.remaining(IO_TIMEOUT)?))?;
        self.tcp.write(buf)
    }
    fn flush(&mut self) -> io::Result<()> {
        self.tcp.flush()
    }
}
fn pin_and_name(
    certs: Option<&[CertificateDer<'static>]>,
    pin: &CertificateDer<'static>,
    ip: IpAddr,
) -> Result<()> {
    let leaf = certs
        .and_then(|c| c.first())
        .ok_or("missing peer certificate")?;
    if leaf.as_ref() != pin.as_ref() {
        return Err("peer certificate does not match enrolled pin".into());
    }
    let cert = webpki::EndEntityCert::try_from(leaf)?;
    cert.verify_is_valid_for_subject_name(&ServerName::IpAddress(ip.into()))?;
    Ok(())
}
fn record(tag: &[u8; 4], id: &[u8; 16]) -> [u8; 20] {
    let mut r = [0; 20];
    r[..4].copy_from_slice(tag);
    r[4..].copy_from_slice(id);
    r
}
fn receive<S: Read>(s: &mut S, tag: &[u8; 4], id: &[u8; 16]) -> Result<()> {
    let mut r = [0; 20];
    s.read_exact(&mut r)?;
    if r != record(tag, id) {
        return Err("unexpected session record".into());
    }
    Ok(())
}
fn write_record<S: Write>(s: &mut S, tag: &[u8; 4], id: &[u8; 16]) -> Result<()> {
    s.write_all(&record(tag, id))?;
    s.flush()?;
    Ok(())
}
fn handle(id: &[u8; 16]) -> String {
    id.iter().map(|b| format!("{b:02x}")).collect()
}

/// The callback is emitted only after authenticated ACK, and on every exit by the caller.
pub fn connect(profile: &Profile, cancel: &AtomicBool, connected: impl FnOnce(&str)) -> Result<()> {
    let tcp = TcpStream::connect_timeout(&profile.host, IO_TIMEOUT)?;
    if tcp.local_addr()?.ip() != IpAddr::V4(profile.client_ip) || tcp.peer_addr()? != profile.host {
        return Err("socket endpoint does not match enrolled pair".into());
    }
    let mut socket = DeadlineSocket::new(tcp);
    let name = ServerName::IpAddress(profile.host.ip().into());
    let mut conn = ClientConnection::new(profile.client_config()?, name)?;
    while conn.is_handshaking() {
        if cancel.load(Ordering::Acquire) {
            return Err("cancelled".into());
        }
        conn.complete_io(&mut socket)?;
    }
    pin_and_name(conn.peer_certificates(), &profile.peer, profile.host.ip())?;
    if cancel.load(Ordering::Acquire) {
        return Err("cancelled".into());
    }
    socket.phase(IO_TIMEOUT, IO_TIMEOUT);
    let mut s = StreamOwned::new(conn, socket);
    let mut id = [0; 16];
    SystemRandom::new()
        .fill(&mut id)
        .map_err(|_| "random source failed")?;
    write_record(&mut s, b"OPEN", &id)?;
    receive(&mut s, b"ACK!", &id)?;
    if !cancel.load(Ordering::Acquire) {
        connected(&handle(&id));
    }
    let deadline = Instant::now() + MAX_SESSION;
    // A timed-out blocking Winsock receive must not be reused. Poll only
    // while idle, then restore blocking mode for the bounded close exchange.
    s.sock.phase(MAX_SESSION + IO_TIMEOUT, IO_TIMEOUT);
    s.sock.tcp.set_nonblocking(true)?;
    while !cancel.load(Ordering::Acquire) && Instant::now() < deadline {
        let mut unexpected = [0; 1];
        match s.read(&mut unexpected) {
            Ok(_) => return Err("peer closed or sent unexpected data".into()),
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(50));
            }
            Err(e) => return Err(e.into()),
        }
    }
    s.sock.tcp.set_nonblocking(false)?;
    s.sock.phase(IO_TIMEOUT, IO_TIMEOUT);
    write_record(&mut s, b"CLOS", &id)?;
    receive(&mut s, b"DONE", &id)?;
    s.conn.send_close_notify();
    s.flush()?;
    // The client sends the first TCP FIN, keeping TIME_WAIT off the fixed host port.
    s.sock.tcp.shutdown(Shutdown::Write)?;
    let mut b = [0; 1];
    if s.read(&mut b)? != 0 || s.sock.read(&mut b)? != 0 {
        return Err("unexpected data after close".into());
    }
    Ok(())
}

/// One listener, one client, one bounded session. No retry or concurrent admission.
pub fn serve(profile: &Profile, window: Duration) -> Result<()> {
    if window.is_zero() || window > Duration::from_secs(300) {
        return Err("listener window must be 1..300 seconds".into());
    }
    let listener = TcpListener::bind(profile.host)?;
    listener.set_nonblocking(true)?;
    let deadline = Instant::now() + window;
    println!("listener open for {} seconds", window.as_secs());
    let (socket, peer) = loop {
        if Instant::now() >= deadline {
            return Err(Box::new(ListenerExpired));
        }
        match listener.accept() {
            Ok(v) => break v,
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(50))
            }
            Err(e) => return Err(e.into()),
        }
    };
    drop(listener);
    println!("connection received; authenticating");
    if peer.ip() != IpAddr::V4(profile.client_ip) {
        return Err("source address does not match enrolled client".into());
    }
    // Winsock accepted sockets inherit the listener's nonblocking mode.
    socket.set_nonblocking(false)?;
    let mut socket = DeadlineSocket::new(socket);
    let mut conn = ServerConnection::new(profile.server_config()?)?;
    while conn.is_handshaking() {
        conn.complete_io(&mut socket)?;
    }
    pin_and_name(conn.peer_certificates(), &profile.peer, peer.ip())?;
    socket.phase(IO_TIMEOUT, IO_TIMEOUT);
    let mut s = StreamOwned::new(conn, socket);
    let mut open = [0; 20];
    s.read_exact(&mut open)?;
    if &open[..4] != b"OPEN" {
        return Err("unexpected opening record".into());
    }
    let id: [u8; 16] = open[4..].try_into()?;
    write_record(&mut s, b"ACK!", &id)?;
    println!("connected session {}", handle(&id));
    s.sock
        .phase(MAX_SESSION + IO_TIMEOUT, MAX_SESSION + IO_TIMEOUT);
    receive(&mut s, b"CLOS", &id)?;
    s.sock.phase(IO_TIMEOUT, IO_TIMEOUT);
    write_record(&mut s, b"DONE", &id)?;
    let mut b = [0; 1];
    if s.read(&mut b)? != 0 || s.sock.read(&mut b)? != 0 {
        return Err("unexpected data after close".into());
    }
    s.conn.send_close_notify();
    s.flush()?;
    s.sock.tcp.shutdown(Shutdown::Write)?;
    println!("closed session {}", handle(&id));
    Ok(())
}
