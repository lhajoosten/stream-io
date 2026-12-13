//! Owner control for the no-media listener. No UI handles cross
//! threads. The worker owns the listener, accepted socket, TLS and profile.
//! Stop only signals cancellation. Even during authentication and teardown
//! the window never needs to interrupt a blocking Winsock call.
use super::{
    DeadlineSocket, LaptopPairing, ListenerExpired, Profile, Result, Role, SavedPc, run_host,
};
use std::{
    io::{self, Write},
    net::{SocketAddr, TcpListener},
    path::{Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard},
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

/// Opaque snapshot for a host-side review. Never a connection target.
#[derive(Clone, PartialEq, Eq)]
pub struct HostPairing(SavedPc);

impl HostPairing {
    #[cfg(all(windows, not(feature = "loopback-fixture")))]
    pub fn read() -> Self {
        crate::desktop::directory()
            .map_or_else(|_| Self(SavedPc::unreadable()), |dir| Self::load(&dir))
    }

    pub fn load(dir: &Path) -> Self {
        Self(SavedPc::for_role(dir, Role::Host))
    }

    pub fn status(&self) -> LaptopPairing {
        self.0.status()
    }

    pub fn checked_here(&self, dir: &Path) -> bool {
        self.0.checked_here(dir)
    }
}

#[cfg(all(windows, not(feature = "loopback-fixture")))]
pub fn valid_nickname(name: &str) -> bool {
    crate::policy::valid_name(name)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    Preparing,
    Waiting,
    Authenticating,
    Connected,
    Stopping,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Unavailable,
    Expired,
    Rejected,
    Interrupted,
    Stopped,
    Disconnected,
    CleanupFailed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Idle,
    Running(Phase),
    Finished(Outcome),
}

impl Status {
    pub fn can_wait(self) -> bool {
        match self {
            Self::Idle => true,
            Self::Running(_) => false,
            Self::Finished(outcome) => outcome != Outcome::CleanupFailed,
        }
    }
}

struct Progress {
    phase: Phase,
    cancelled: bool,
}

impl Progress {
    fn check(&self) -> Result<()> {
        if self.cancelled {
            return Err("stopped".into());
        }
        Ok(())
    }
}

pub(super) struct Control {
    progress: Mutex<Progress>,
    started: Instant,
    reviewed: Option<HostPairing>,
}

impl Control {
    pub(super) fn new() -> Arc<Self> {
        Self::for_wait(None)
    }

    fn for_wait(reviewed: Option<HostPairing>) -> Arc<Self> {
        Arc::new(Self {
            progress: Mutex::new(Progress {
                phase: Phase::Preparing,
                cancelled: false,
            }),
            started: Instant::now(),
            reviewed,
        })
    }

    pub(super) fn stop(&self) {
        let mut progress = self.lock();
        progress.phase = Phase::Stopping;
        progress.cancelled = true;
    }

    // Never hold this lock over policy, network I/O, a join or a UI call.
    fn lock(&self) -> MutexGuard<'_, Progress> {
        self.progress.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub(super) fn io_phase(&self) -> io::Result<Phase> {
        let progress = self.lock();
        if progress.cancelled {
            return Err(io::ErrorKind::ConnectionAborted.into());
        }
        Ok(progress.phase)
    }

    fn update(&self, phase: Phase) -> Result<()> {
        let mut progress = self.lock();
        progress.check()?;
        progress.phase = phase;
        Ok(())
    }

    fn run(self: Arc<Self>, dir: PathBuf, window: Duration) -> Outcome {
        let result = run_host(&dir, window, &mut Events::Window(self.clone()));
        let progress = self.lock();
        if progress.cancelled {
            return Outcome::Stopped;
        }
        match (progress.phase, result) {
            (_, Ok(())) => Outcome::Disconnected,
            (_, Err(error)) if error.is::<ListenerExpired>() => Outcome::Expired,
            (Phase::Authenticating, _) => Outcome::Rejected,
            (Phase::Connected | Phase::Stopping, _) => Outcome::Interrupted,
            _ => Outcome::Unavailable,
        }
    }
}

/// One instance per window. Each Wait creates a new, single-use worker.
pub struct HostSession {
    status: Status,
    worker: Option<(Arc<Control>, JoinHandle<Outcome>)>,
}

impl Default for HostSession {
    fn default() -> Self {
        Self {
            status: Status::Idle,
            worker: None,
        }
    }
}

impl HostSession {
    /// Original one-shot entry point, without a desktop review.
    pub fn start(&mut self, dir: PathBuf, window: Duration) {
        if self.status == Status::Idle {
            self.spawn(dir, window, Control::new());
        }
    }

    /// Explicit Wait or Wait again. An in-flight attempt remains ineligible
    /// until poll joins its worker, even if Stop has already been requested.
    pub fn wait(&mut self, dir: PathBuf, window: Duration, reviewed: &HostPairing) {
        if self.status.can_wait() {
            self.spawn(dir, window, Control::for_wait(Some(reviewed.clone())));
        }
    }

    fn spawn(&mut self, dir: PathBuf, window: Duration, control: Arc<Control>) {
        let owner = control.clone();
        match thread::Builder::new().spawn(move || owner.run(dir, window)) {
            Ok(worker) => {
                self.worker = Some((control, worker));
                self.status = Status::Running(Phase::Preparing);
            }
            Err(_) => self.status = Status::Finished(Outcome::Unavailable),
        }
    }

    pub fn stop(&mut self) {
        if let Some((control, _)) = &self.worker {
            control.stop();
        }
    }

    /// Final outcomes are visible only after all worker resources are released.
    pub fn poll(&mut self) -> Status {
        if let Some((control, worker)) = &self.worker {
            if worker.is_finished() {
                let (_, worker) = self.worker.take().unwrap();
                self.status = Status::Finished(worker.join().unwrap_or(Outcome::CleanupFailed));
            } else {
                self.status = Status::Running(control.lock().phase);
            }
        }
        self.status
    }
}

impl Drop for HostSession {
    fn drop(&mut self) {
        self.stop();
        if let Some((_, worker)) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

#[test]
fn cleanup_failure_is_terminal_even_after_another_stop() {
    let mut session = HostSession {
        status: Status::Running(Phase::Stopping),
        worker: Some((Control::new(), thread::spawn(|| panic!("fixture worker")))),
    };
    let deadline = Instant::now() + Duration::from_secs(3);
    while matches!(session.poll(), Status::Running(_)) {
        assert!(Instant::now() < deadline);
        thread::yield_now();
    }
    session.stop();
    let reviewed = HostPairing(SavedPc::unreadable());
    session.wait(PathBuf::new(), Duration::ZERO, &reviewed);
    assert_eq!(session.poll(), Status::Finished(Outcome::CleanupFailed));
    assert!(!session.poll().can_wait());
}

pub(super) enum Events<'a> {
    Console(&'a mut dyn Write),
    Window(Arc<Control>),
}

#[cfg(feature = "live-test")]
#[derive(Debug)]
pub(super) struct DiscoveryAddressInUse(io::Error);

#[cfg(feature = "live-test")]
impl std::fmt::Display for DiscoveryAddressInUse {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.fmt(f)
    }
}

#[cfg(feature = "live-test")]
impl std::error::Error for DiscoveryAddressInUse {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(&self.0)
    }
}

#[cfg(feature = "live-test")]
pub(super) fn bind_discovery(
    profile: &Profile,
    opening: &[u8; 4],
    local: SocketAddr,
    deadline: Instant,
) -> Result<crate::discovery::HostDiscovery> {
    if Instant::now() >= deadline {
        return Err(Box::new(ListenerExpired));
    }
    if local.ip() != profile.host.ip() || local.port() == 0 {
        return Err("listener endpoint does not match enrolled host".into());
    }
    crate::discovery::HostDiscovery::bind(profile, opening, local.port()).map_err(|error| {
        match error.downcast::<io::Error>() {
            Ok(error) if error.kind() == io::ErrorKind::AddrInUse => {
                DiscoveryAddressInUse(*error).into()
            }
            Ok(error) => error as Box<dyn std::error::Error + Send + Sync>,
            Err(error) => error,
        }
    })
}

impl Events<'_> {
    pub(super) fn bind(
        &self,
        profile: &Profile,
        window: Duration,
        endpoint: SocketAddr,
    ) -> Result<(TcpListener, Instant)> {
        self.authorized(profile, || {
            // Profile loading and thread startup consume the desktop grant.
            // Never open a listener for a grant that has already expired.
            if let Self::Window(control) = self {
                if let Some(reviewed) = &control.reviewed
                    && !reviewed.0.matches_host(profile)
                {
                    return Err("reviewed laptop changed".into());
                }
                if control.started.elapsed() >= window {
                    return Err(Box::new(ListenerExpired));
                }
            }
            let listener = TcpListener::bind(endpoint)?;
            let start = match self {
                Self::Console(_) => Instant::now(),
                Self::Window(control) => control.started,
            };
            Ok((listener, start + window))
        })
    }

    // Set the mode explicitly on both platforms. Accepted Winsock sockets
    // inherit nonblocking mode, while Unix sockets generally do not.
    pub(super) fn prepare_io(&self, socket: &mut DeadlineSocket) -> Result<()> {
        socket.poll_control = match self {
            Self::Console(_) => None,
            Self::Window(control) => Some(control.clone()),
        };
        Ok(socket.tcp.set_nonblocking(socket.poll_control.is_some())?)
    }

    pub(super) fn stop_requested(&self) -> bool {
        matches!(self, Self::Window(control) if control.lock().cancelled)
    }

    pub(super) fn stopping(&self) -> Result<()> {
        if let Self::Window(control) = self {
            control.update(Phase::Stopping)?;
        }
        Ok(())
    }

    pub(super) fn authorized<T>(
        &self,
        profile: &Profile,
        action: impl FnOnce() -> Result<T>,
    ) -> Result<T> {
        match self {
            Self::Console(_) => profile.authorized(action),
            // Fail closed on lock contention. Stop must never wait indefinitely
            // for another process to release its enrollment lock.
            Self::Window(control) => profile.try_authorized(|| {
                control.lock().check()?;
                action()
            }),
        }
    }

    pub(super) fn waiting(&mut self, window: Duration) -> Result<()> {
        match self {
            Self::Console(out) => {
                writeln!(out, "listener open for {} seconds", window.as_secs())?;
                Ok(out.flush()?)
            }
            Self::Window(control) => control.update(Phase::Waiting),
        }
    }

    pub(super) fn authenticating(&mut self) -> Result<()> {
        match self {
            Self::Console(out) => Ok(writeln!(out, "connection received; authenticating")?),
            Self::Window(control) => control.update(Phase::Authenticating),
        }
    }

    pub(super) fn connected(&mut self) -> Result<()> {
        match self {
            Self::Console(out) => Ok(writeln!(out, "connected (TLS 1.3, no media)")?),
            Self::Window(control) => control.update(Phase::Connected),
        }
    }
}
