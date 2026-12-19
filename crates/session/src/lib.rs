//! One explicitly enrolled pair, with no system roots or network enrollment.
#[cfg(any(feature = "loopback-fixture", feature = "setup-test"))]
pub mod audio_trial;
#[cfg(all(windows, not(feature = "loopback-fixture")))]
pub mod desktop;
#[cfg(feature = "live-test")]
mod discovery;
// Forked test children can temporarily retain another fixture's policy lock
// until exec. Readers fence process creation; lock-sensitive labs hold a writer.
#[cfg(all(test, unix, any(feature = "live-test", feature = "setup-test")))]
static TEST_FORK_ISOLATION: std::sync::RwLock<()> = std::sync::RwLock::new(());

#[cfg(all(test, feature = "loopback-fixture", feature = "live-test"))]
mod phase;

// Instrument only the loopback test binary; production behavior is unchanged.
macro_rules! evidence_phase {
    ($phase:ident) => {
        #[cfg(all(test, feature = "loopback-fixture", feature = "live-test"))]
        crate::phase::set(crate::phase::Phase::$phase);
    };
}

mod enrollment;
#[cfg(all(
    feature = "live-test",
    any(all(windows, not(feature = "loopback-fixture")), test)
))]
pub mod first_run;
pub mod host;
use host::Events;
#[cfg(feature = "setup-test")]
pub mod launcher;
#[cfg(feature = "live-test")]
pub mod live;
#[cfg(any(feature = "live-test", feature = "setup-test"))]
mod local;
mod playback;
mod policy;
#[cfg(any(feature = "loopback-fixture", feature = "setup-test"))]
pub mod synthetic_video;
pub use enrollment::{Change, ReviewError, Role, guided_review, review};
pub use playback::Preset;
pub use policy::{LaptopAttempt, LaptopPairing, SavedPc, laptop_pairing};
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
    net::{IpAddr, Ipv4Addr, Shutdown, SocketAddr, TcpStream},
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

pub type Result<T> = std::result::Result<T, Box<dyn Error + Send + Sync>>;
#[derive(Debug)]
enum SessionFailure {
    UnexpectedRecord,
    AuthorizationWithdrawn,
    #[cfg(feature = "live-test")]
    ApprovalChanged,
}

impl std::fmt::Display for SessionFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::UnexpectedRecord => "unexpected session record",
            Self::AuthorizationWithdrawn => "authorization withdrawn",
            #[cfg(feature = "live-test")]
            Self::ApprovalChanged => "approval changed",
        })
    }
}
impl Error for SessionFailure {}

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

fn check_storage(dir: &Path) -> Result<()> {
    #[cfg(windows)]
    {
        if !stream_io_windows::private_storage::owner_only(dir) {
            return Err("owner-only directory required".into());
        }
        for file in ["identity-key.der", "pair.policy", "pair.lock"] {
            let path = dir.join(file);
            if path.try_exists()? && !stream_io_windows::private_storage::owner_only(&path) {
                return Err("owner-only storage required".into());
            }
        }
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let meta = dir.symlink_metadata()?;
        if !meta.is_dir() || meta.permissions().mode() & 0o077 != 0 {
            return Err("owner-only directory required".into());
        }
    }
    Ok(())
}

fn read(dir: &Path, name: &str) -> Result<Vec<u8>> {
    let path = dir.join(name);
    if !path.symlink_metadata()?.is_file() {
        return Err("invalid profile file".into());
    }
    let mut bytes = Vec::new();
    fs::File::open(path)?.take(16385).read_to_end(&mut bytes)?;
    if bytes.is_empty() || bytes.len() > 16384 {
        return Err("invalid profile file length".into());
    }
    Ok(bytes)
}

struct Profile {
    dir: PathBuf,
    role: Role,
    root: CertificateDer<'static>,
    identity: CertificateDer<'static>,
    key: Vec<u8>,
    peer: CertificateDer<'static>,
    host: SocketAddr,
    client_ip: Ipv4Addr,
}

impl Profile {
    fn load(dir: &Path, role: Role) -> Result<Self> {
        check_storage(dir)?;
        let read = |name| read(dir, name);
        let text =
            |name| -> Result<String> { Ok(String::from_utf8(read(name)?)?.trim().to_owned()) };
        let host: SocketAddr = text("host-address.txt")?.parse()?;
        let client_ip: Ipv4Addr = text("client-ip.txt")?.parse()?;
        if !allowed_pair(host, client_ip) {
            return Err("unsupported pair endpoints".into());
        }
        let profile = Self {
            dir: dir.to_owned(),
            role,
            root: read("root.der")?.into(),
            identity: read("identity.der")?.into(),
            key: read("identity-key.der")?,
            peer: read("peer.der")?.into(),
            host,
            client_ip,
        };
        profile.validate()?;
        Ok(profile)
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
        c.session_storage = Arc::new(rustls::server::NoServerSessionStorage {});
        c.send_tls13_tickets = 0;
        c.max_early_data_size = 0;
        Ok(Arc::new(c))
    }
}
fn allowed_pair(host: SocketAddr, client_ip: Ipv4Addr) -> bool {
    let IpAddr::V4(host_ip) = host.ip() else {
        return false;
    };
    if host.port() == 0 {
        return false;
    }
    if cfg!(feature = "loopback-fixture") {
        host_ip == Ipv4Addr::LOCALHOST && client_ip == Ipv4Addr::LOCALHOST
    } else {
        host_ip.is_private() && client_ip.is_private() && host_ip != client_ip
    }
}

// Every socket read and write is capped by an absolute phase deadline, even
// when a peer drips partial TLS records. Polling uses a shorter per-read cap.
struct DeadlineSocket {
    tcp: TcpStream,
    deadline: Instant,
    read_cap: Duration,
    poll_control: Option<Arc<host::Control>>,
}
impl DeadlineSocket {
    fn new(tcp: TcpStream) -> Self {
        Self {
            tcp,
            deadline: Instant::now() + IO_TIMEOUT,
            read_cap: IO_TIMEOUT,
            poll_control: None,
        }
    }
    fn phase(&mut self, duration: Duration, read_cap: Duration) {
        self.deadline = Instant::now() + duration;
        self.read_cap = read_cap;
    }
    // On Windows a pending blocking recv can outlive shutdown on a clone.
    // Retry only nonblocking operations, retaining the absolute deadline even
    // when TLS records arrive in fragments. Never retry after a socket timeout.
    fn poll_io(
        &self,
        control: &host::Control,
        mut operation: impl FnMut() -> io::Result<usize>,
    ) -> io::Result<usize> {
        loop {
            let phase = control.io_phase()?;
            let delay = self.remaining(Duration::from_millis(10))?;
            // During the connected idle phase expose WouldBlock to the
            // policy loop. Still check Stop on every raw TLS read/write.
            match operation() {
                Err(e)
                    if e.kind() == io::ErrorKind::WouldBlock && phase != host::Phase::Connected =>
                {
                    std::thread::sleep(delay)
                }
                result => return result,
            }
        }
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
        if let Some(control) = &self.poll_control {
            return self.poll_io(control, || (&self.tcp).read(buf));
        }
        self.tcp
            .set_read_timeout(Some(self.remaining(self.read_cap)?))?;
        self.tcp.read(buf)
    }
}
impl Write for DeadlineSocket {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if let Some(control) = &self.poll_control {
            return self.poll_io(control, || (&self.tcp).write(buf));
        }
        self.tcp
            .set_write_timeout(Some(self.remaining(IO_TIMEOUT)?))?;
        self.tcp.write(buf)
    }
    fn flush(&mut self) -> io::Result<()> {
        self.tcp.flush()
    }
}
fn pin_and_name(
    kind: Option<rustls::HandshakeKind>,
    protocol: Option<rustls::ProtocolVersion>,
    certs: Option<&[CertificateDer<'static>]>,
    pin: &CertificateDer<'static>,
    ip: IpAddr,
) -> Result<()> {
    if protocol != Some(rustls::ProtocolVersion::TLSv1_3)
        || !matches!(
            kind,
            Some(rustls::HandshakeKind::Full | rustls::HandshakeKind::FullWithHelloRetryRequest)
        )
    {
        return Err("expected full TLS 1.3".into());
    }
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
        return Err(Box::new(SessionFailure::UnexpectedRecord));
    }
    Ok(())
}
fn write_record<S: Write>(s: &mut S, tag: &[u8; 4], id: &[u8; 16]) -> Result<()> {
    s.write_all(&record(tag, id))?;
    s.flush()?;
    Ok(())
}
type ClientStream = StreamOwned<ClientConnection, DeadlineSocket>;
type HostStream = StreamOwned<ServerConnection, DeadlineSocket>;
type SessionId = [u8; 16];

#[derive(Clone, Copy, PartialEq, Eq)]
enum Route {
    Saved,
    #[cfg(feature = "live-test")]
    Discovery,
}

impl Route {
    fn listen_address(self, saved: SocketAddr) -> SocketAddr {
        match self {
            Self::Saved => saved,
            #[cfg(feature = "live-test")]
            Self::Discovery => SocketAddr::new(saved.ip(), 0),
        }
    }
}

fn open_client(
    dir: &Path,
    cancel: &AtomicBool,
    opening: &[u8; 4],
) -> Result<(Profile, ClientStream, SessionId)> {
    open_client_inner(Profile::load(dir, Role::Laptop)?, cancel, opening, false)
}

fn open_client_inner(
    profile: Profile,
    cancel: &AtomicBool,
    opening: &[u8; 4],
    fail_on_contention: bool,
) -> Result<(Profile, ClientStream, SessionId)> {
    open_client_while(
        profile,
        || cancel.load(Ordering::Acquire),
        opening,
        ClientOptions {
            fail_on_contention,
            route: Route::Saved,
            control: None,
        },
    )
}

struct ClientOptions<'a, 'b> {
    fail_on_contention: bool,
    route: Route,
    control: Option<&'a Events<'b>>,
}

fn open_client_while(
    profile: Profile,
    cancelled: impl Fn() -> bool,
    opening: &[u8; 4],
    options: ClientOptions<'_, '_>,
) -> Result<(Profile, ClientStream, SessionId)> {
    let ClientOptions {
        fail_on_contention,
        route,
        control,
    } = options;
    if profile.role != Role::Laptop {
        return Err("laptop profile required".into());
    }
    let authorize = |action: &mut dyn FnMut() -> Result<()>| {
        if fail_on_contention {
            profile.try_authorized(action)
        } else {
            profile.authorized(action)
        }
    };
    authorize(&mut || Ok(()))?;
    if cancelled() {
        return Err("cancelled".into());
    }
    #[cfg(all(test, feature = "loopback-fixture", feature = "live-test"))]
    crate::phase::opening(opening);
    evidence_phase!(Selection);
    let (endpoint, connect_timeout) =
        client_endpoint(&profile, opening, route, &cancelled, &authorize)?;
    let mut s = client_handshake(&profile, endpoint, connect_timeout, control, &cancelled)?;
    evidence_phase!(Opening);
    let mut id = [0; 16];
    SystemRandom::new()
        .fill(&mut id)
        .map_err(|_| "random source failed")?;
    authorize(&mut || {
        if cancelled() {
            return Err("cancelled".into());
        }
        write_record(&mut s, opening, &id)
    })?;
    receive(&mut s, b"ACK!", &id)?;
    Ok((profile, s, id))
}

fn client_handshake(
    profile: &Profile,
    endpoint: SocketAddr,
    connect_timeout: Duration,
    control: Option<&Events<'_>>,
    cancelled: &impl Fn() -> bool,
) -> Result<ClientStream> {
    evidence_phase!(Tcp);
    let tcp = TcpStream::connect_timeout(&endpoint, connect_timeout)?;
    validate_client_socket(&tcp, profile, endpoint)?;
    evidence_phase!(TcpComplete);
    let mut socket = DeadlineSocket::new(tcp);
    if let Some(control) = control {
        control.prepare_io(&mut socket)?;
    }
    evidence_phase!(Authentication);
    let name = ServerName::IpAddress(profile.host.ip().into());
    let mut conn = ClientConnection::new(profile.client_config()?, name)?;
    while conn.is_handshaking() {
        if cancelled() {
            return Err("cancelled".into());
        }
        conn.complete_io(&mut socket)?;
    }
    pin_and_name(
        conn.handshake_kind(),
        conn.protocol_version(),
        conn.peer_certificates(),
        &profile.peer,
        profile.host.ip(),
    )?;
    evidence_phase!(AuthenticationComplete);
    if cancelled() {
        return Err("cancelled".into());
    }
    socket.phase(IO_TIMEOUT, IO_TIMEOUT);
    Ok(StreamOwned::new(conn, socket))
}

fn validate_client_socket(tcp: &TcpStream, profile: &Profile, endpoint: SocketAddr) -> Result<()> {
    if tcp.local_addr()?.ip() != IpAddr::V4(profile.client_ip) || tcp.peer_addr()? != endpoint {
        return Err("socket endpoint does not match enrolled pair".into());
    }
    Ok(())
}

fn client_endpoint(
    profile: &Profile,
    _opening: &[u8; 4],
    route: Route,
    _cancelled: &impl Fn() -> bool,
    _authorize: &impl Fn(&mut dyn FnMut() -> Result<()>) -> Result<()>,
) -> Result<(SocketAddr, Duration)> {
    Ok(match route {
        Route::Saved => (profile.host, IO_TIMEOUT),
        #[cfg(feature = "live-test")]
        Route::Discovery => {
            evidence_phase!(Discovery);
            let active = || {
                if _cancelled() {
                    return Err("cancelled".into());
                }
                _authorize(&mut || Ok(()))
            };
            let endpoint =
                discovery::discover(profile, _opening, Instant::now() + IO_TIMEOUT, active)?;
            active()?;
            if endpoint.ip() != profile.host.ip() || endpoint.port() == 0 {
                return Err("discovered socket address does not match enrolled host".into());
            }
            evidence_phase!(DiscoveryComplete);
            // Finish a single private LAN dial within the Stop cleanup budget.
            (endpoint, Duration::from_secs(1))
        }
    })
}

/// The authenticated host ended this no-media session. An ordinary socket
/// close, TLS alert or failed authorization cannot establish this reason.
#[derive(Debug)]
pub struct HostStopped;

impl std::fmt::Display for HostStopped {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("host stopped the session")
    }
}
impl Error for HostStopped {}

/// A fresh profile and a full handshake are mandatory for every attempt.
pub fn connect(dir: &Path, cancel: &AtomicBool, connected: impl FnOnce()) -> Result<()> {
    let (profile, s, id) = open_client(dir, cancel, b"OPEN")?;
    if !cancel.load(Ordering::Acquire) {
        profile.authorized(|| Ok(()))?;
        connected();
    }
    await_host_stop(&profile, s, id, cancel)
}

fn await_host_stop(
    profile: &Profile,
    mut s: ClientStream,
    id: SessionId,
    cancel: &AtomicBool,
) -> Result<()> {
    let mut stop = StopRecord {
        deadline: Instant::now() + MAX_SESSION,
        expected: record(b"STOP", &id),
        ending: [0; 21],
        received: 0,
    };
    // Allow TLS fragmentation but reject any extra byte in the same read.
    // A timed-out blocking Winsock receive must not be reused. Poll only
    // while idle, then restore blocking mode for the bounded close exchange.
    s.sock.phase(MAX_SESSION + IO_TIMEOUT, IO_TIMEOUT);
    s.sock.tcp.set_nonblocking(true)?;
    poll_host_stop(profile, &mut s, cancel, &mut stop)?;
    if stop.received != 0 {
        return Err("incomplete session record".into());
    }
    s.sock.tcp.set_nonblocking(false)?;
    close_client(profile, s, id)
}

struct StopRecord {
    deadline: Instant,
    expected: [u8; 20],
    ending: [u8; 21],
    received: usize,
}

fn poll_host_stop(
    profile: &Profile,
    s: &mut ClientStream,
    cancel: &AtomicBool,
    stop: &mut StopRecord,
) -> Result<()> {
    while !cancel.load(Ordering::Acquire) && Instant::now() < stop.deadline {
        profile.authorized(|| Ok(()))?;
        match s.read(&mut stop.ending[stop.received..]) {
            Ok(0) => return Err("unexpected EOF".into()),
            Ok(n) => check_stop_fragment(
                &stop.expected,
                &stop.ending,
                &mut stop.received,
                &mut stop.deadline,
                n,
            )?,
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(50));
            }
            Err(e) => return Err(e.into()),
        }
    }
    Ok(())
}

fn check_stop_fragment(
    stop: &[u8; 20],
    ending: &[u8; 21],
    received: &mut usize,
    deadline: &mut Instant,
    count: usize,
) -> Result<()> {
    if *received == 0 {
        *deadline = (*deadline).min(Instant::now() + IO_TIMEOUT);
    }
    *received += count;
    if !stop.starts_with(&ending[..*received]) {
        return Err(Box::new(SessionFailure::UnexpectedRecord));
    }
    if *received == stop.len() {
        return Err(Box::new(HostStopped));
    }
    Ok(())
}

fn close_client(profile: &Profile, s: ClientStream, id: SessionId) -> Result<()> {
    close_client_inner(profile, s, id, &Events::Console(&mut io::sink()))
}

fn close_client_inner(
    profile: &Profile,
    mut s: ClientStream,
    id: SessionId,
    status: &Events<'_>,
) -> Result<()> {
    s.sock.phase(IO_TIMEOUT, IO_TIMEOUT);
    status.authorized(profile, || write_record(&mut s, b"CLOS", &id))?;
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

#[cfg(any(feature = "loopback-fixture", feature = "setup-test"))]
fn open_host(
    dir: &Path,
    window: Duration,
    opening: &[u8; 4],
    status: &mut impl Write,
) -> Result<(Profile, HostStream, SessionId)> {
    open_host_inner(dir, window, opening, &mut Events::Console(status))
}

fn open_host_inner(
    dir: &Path,
    window: Duration,
    opening: &[u8; 4],
    status: &mut Events<'_>,
) -> Result<(Profile, HostStream, SessionId)> {
    open_host_while(
        dir,
        window,
        opening,
        HostOptions {
            route: Route::Saved,
            status,
            log: None,
        },
        |_| true,
    )
}

struct HostOptions<'a, 'b> {
    route: Route,
    status: &'a mut Events<'b>,
    log: Option<&'a mut dyn Write>,
}

fn open_host_while(
    dir: &Path,
    window: Duration,
    opening: &[u8; 4],
    options: HostOptions<'_, '_>,
    active: impl Fn(&Profile) -> bool,
) -> Result<(Profile, HostStream, SessionId)> {
    let mut options = options;
    let (profile, socket, peer, local) = accept_host(dir, window, opening, &mut options, &active)?;
    let HostOptions { status, log, .. } = options;
    evidence_phase!(Authentication);
    status.authenticating()?;
    if let Some(out) = log {
        Events::Console(out).authenticating()?;
    }
    let mut s = host_handshake(&profile, socket, peer, local, status)?;
    evidence_phase!(Opening);
    status.authorized(&profile, || Ok(()))?;
    let mut open = [0; 20];
    s.read_exact(&mut open)?;
    if &open[..4] != opening {
        return Err("unexpected opening record".into());
    }
    let id: [u8; 16] = open[4..].try_into()?;
    status.authorized(&profile, || write_record(&mut s, b"ACK!", &id))?;
    Ok((profile, s, id))
}

fn host_handshake(
    profile: &Profile,
    socket: TcpStream,
    peer: SocketAddr,
    local: SocketAddr,
    status: &Events<'_>,
) -> Result<HostStream> {
    if peer.ip() != IpAddr::V4(profile.client_ip) || socket.local_addr()? != local {
        return Err("socket endpoint does not match enrolled pair".into());
    }
    let mut socket = DeadlineSocket::new(socket);
    status.prepare_io(&mut socket)?;
    let mut conn = ServerConnection::new(profile.server_config()?)?;
    while conn.is_handshaking() {
        conn.complete_io(&mut socket)?;
    }
    pin_and_name(
        conn.handshake_kind(),
        conn.protocol_version(),
        conn.peer_certificates(),
        &profile.peer,
        peer.ip(),
    )?;
    socket.phase(IO_TIMEOUT, IO_TIMEOUT);
    Ok(StreamOwned::new(conn, socket))
}

fn accept_host(
    dir: &Path,
    window: Duration,
    _opening: &[u8; 4],
    options: &mut HostOptions<'_, '_>,
    active: &impl Fn(&Profile) -> bool,
) -> Result<(Profile, TcpStream, SocketAddr, SocketAddr)> {
    let HostOptions { route, status, log } = options;
    let route = *route;
    evidence_phase!(Selection);
    let profile = host_profile(dir, window, active)?;
    let (listener, deadline) = status.bind(&profile, window, route.listen_address(profile.host))?;
    listener.set_nonblocking(true)?;
    let local = listener.local_addr()?;
    evidence_phase!(Discovery);
    #[cfg(feature = "live-test")]
    let mut discovery = match route {
        Route::Saved => None,
        Route::Discovery => Some(status.authorized(&profile, || {
            host::bind_discovery(&profile, _opening, local, deadline)
        })?),
    };
    #[cfg(feature = "live-test")]
    let mut offered = discovery.is_none();
    status.waiting(window)?;
    if let Some(out) = log.as_mut() {
        Events::Console(out).waiting(window)?;
    }
    evidence_phase!(Discovery);
    let mut admission = Admission {
        listener: &listener,
        profile: &profile,
        deadline,
        #[cfg(feature = "live-test")]
        route,
        status,
        #[cfg(feature = "live-test")]
        discovery: &mut discovery,
        #[cfg(feature = "live-test")]
        offered: &mut offered,
    };
    let (socket, peer) = admission.wait(active)?;
    drop(listener);
    #[cfg(feature = "live-test")]
    drop(discovery);
    Ok((profile, socket, peer, local))
}

fn host_profile(
    dir: &Path,
    window: Duration,
    active: &impl Fn(&Profile) -> bool,
) -> Result<Profile> {
    if window.is_zero() || window > Duration::from_secs(300) {
        return Err("listener window must be 1..300 seconds".into());
    }
    let profile = Profile::load(dir, Role::Host)?;
    if !active(&profile) {
        return Err("listener cancelled".into());
    }
    Ok(profile)
}

struct Admission<'a, 'b> {
    listener: &'a std::net::TcpListener,
    profile: &'a Profile,
    deadline: Instant,
    #[cfg(feature = "live-test")]
    route: Route,
    status: &'a mut Events<'b>,
    #[cfg(feature = "live-test")]
    discovery: &'a mut Option<discovery::HostDiscovery>,
    #[cfg(feature = "live-test")]
    offered: &'a mut bool,
}

impl Admission<'_, '_> {
    fn wait(&mut self, active: &impl Fn(&Profile) -> bool) -> Result<(TcpStream, SocketAddr)> {
        loop {
            if !active(self.profile) || Instant::now() >= self.deadline {
                return Err(Box::new(ListenerExpired));
            }
            #[cfg(feature = "live-test")]
            if !*self.offered {
                evidence_phase!(Discovery);
            }
            self.poll_discovery()?;
            #[cfg(feature = "live-test")]
            if !*self.offered {
                std::thread::sleep(Duration::from_millis(50));
                continue;
            }
            evidence_phase!(Tcp);
            if let Some(accepted) = self.accept()? {
                return Ok(accepted);
            }
        }
    }

    fn poll_discovery(&mut self) -> Result<()> {
        self.status.authorized(self.profile, || {
            #[cfg(feature = "live-test")]
            if let Some(discovery) = &mut self.discovery {
                *self.offered |= discovery.poll(self.profile, self.deadline)?;
            }
            Ok(())
        })
    }

    fn accept(&self) -> Result<Option<(TcpStream, SocketAddr)>> {
        match self.listener.accept() {
            #[cfg(feature = "live-test")]
            Ok((_, peer))
                if self.route == Route::Discovery
                    && peer.ip() != IpAddr::V4(self.profile.client_ip) =>
            {
                std::thread::sleep(Duration::from_millis(50));
                Ok(None)
            }
            Ok(v) if Instant::now() < self.deadline => Ok(Some(v)),
            Ok(_) => Err(Box::new(ListenerExpired)),
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(50));
                Ok(None)
            }
            Err(e) => Err(e.into()),
        }
    }
}

/// One listener, one client, one bounded session. No retry or concurrent admission.
pub fn serve(dir: &Path, window: Duration) -> Result<()> {
    run_host(dir, window, &mut Events::Console(&mut io::stdout()))?;
    println!("disconnected");
    Ok(())
}

fn run_host(dir: &Path, window: Duration, status: &mut Events<'_>) -> Result<()> {
    let (profile, mut s, id) = open_host_inner(dir, window, b"OPEN", status)?;
    if let Err(error) = await_client_close(&profile, &mut s, id, status) {
        if status.stop_requested() {
            // The desktop socket is nonblocking from admission. Permit just
            // one final TLS write under the original deadline and a current
            // grant. Never wait for the lock, socket readiness or a reply.
            let _ = profile.try_authorized(|| {
                s.sock.poll_control = None;
                s.conn.writer().write_all(&record(b"STOP", &id))?;
                s.conn.write_tls(&mut s.sock)?;
                Ok(())
            });
        }
        return Err(error);
    }
    status.prepare_io(&mut s.sock)?;
    close_host_inner(&profile, s, id, status)
}

fn await_client_close(
    profile: &Profile,
    s: &mut HostStream,
    id: SessionId,
    status: &mut Events<'_>,
) -> Result<()> {
    status.connected()?;
    // Check policy while idle, including between fragments of a close record.
    s.sock.phase(MAX_SESSION + IO_TIMEOUT, IO_TIMEOUT);
    s.sock.tcp.set_nonblocking(true)?;
    let mut close = [0; 20];
    let mut received = 0;
    while received < close.len() {
        status.authorized(profile, || Ok(()))?;
        match s.read(&mut close[received..]) {
            Ok(0) => return Err("unexpected EOF".into()),
            Ok(n) => received += n,
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(50));
            }
            Err(e) => return Err(e.into()),
        }
    }
    if close != record(b"CLOS", &id) {
        return Err(Box::new(SessionFailure::UnexpectedRecord));
    }
    status.stopping()
}

#[cfg(any(feature = "loopback-fixture", feature = "setup-test"))]
fn close_host(profile: &Profile, s: HostStream, id: SessionId) -> Result<()> {
    close_host_inner(profile, s, id, &Events::Console(&mut io::sink()))
}

fn close_host_inner(
    profile: &Profile,
    mut s: HostStream,
    id: SessionId,
    status: &Events<'_>,
) -> Result<()> {
    s.sock.phase(IO_TIMEOUT, IO_TIMEOUT);
    status.authorized(profile, || write_record(&mut s, b"DONE", &id))?;
    let mut b = [0; 1];
    if s.read(&mut b)? != 0 || s.sock.read(&mut b)? != 0 {
        return Err("unexpected data after close".into());
    }
    s.conn.send_close_notify();
    s.flush()?;
    s.sock.tcp.shutdown(Shutdown::Write)?;
    Ok(())
}

#[cfg(any(feature = "setup-test", feature = "loopback-fixture"))]
pub mod control_trial;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn production_and_disposable_endpoints_are_disjoint() {
        let permits =
            |host: &str, laptop: &str| allowed_pair(host.parse().unwrap(), laptop.parse().unwrap());
        assert_eq!(
            permits("127.0.0.1:1", "127.0.0.1"),
            cfg!(feature = "loopback-fixture")
        );
        assert_eq!(
            permits("192.168.1.1:1", "192.168.1.2"),
            !cfg!(feature = "loopback-fixture")
        );
        for (host, laptop) in [
            ("192.168.1.1:1", "192.168.1.1"),
            ("192.168.1.1:0", "192.168.1.2"),
            ("192.168.1.1:1", "127.0.0.1"),
            ("127.0.0.1:1", "192.168.1.2"),
            ("127.0.0.2:1", "127.0.0.1"),
            ("[::1]:1", "127.0.0.1"),
            ("0.0.0.0:1", "192.168.1.1"),
            ("192.0.2.1:1", "192.168.1.1"),
        ] {
            assert!(!permits(host, laptop));
        }
    }
}
