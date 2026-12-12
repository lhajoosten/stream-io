//! Single-use owner control for the no-media listener. No UI handles cross
//! threads. The worker owns the listener, accepted socket, TLS and profile.
//! Stop only signals cancellation. Even during authentication and teardown
//! the window never needs to interrupt a blocking Winsock call.
use super::{DeadlineSocket, ListenerExpired, Profile, Result, run_host};
use std::{
    io::{self, Write},
    path::PathBuf,
    sync::{Arc, Mutex, MutexGuard},
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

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
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Idle,
    Running(Phase),
    Finished(Outcome),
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
}

impl Control {
    pub(super) fn new() -> Arc<Self> {
        Arc::new(Self {
            progress: Mutex::new(Progress {
                phase: Phase::Preparing,
                cancelled: false,
            }),
            started: Instant::now(),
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

/// One instance per window. Finished attempts cannot be restarted.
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
    pub fn start(&mut self, dir: PathBuf, window: Duration) {
        if self.status != Status::Idle {
            return;
        }
        let control = Control::new();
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
                self.status = Status::Finished(worker.join().unwrap_or(Outcome::Interrupted));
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

pub(super) enum Events<'a> {
    Console(&'a mut dyn Write),
    Window(Arc<Control>),
}

impl Events<'_> {
    pub(super) fn bind(
        &self,
        profile: &Profile,
        window: Duration,
    ) -> Result<(std::net::TcpListener, Instant)> {
        self.authorized(profile, || {
            // Profile loading and thread startup consume the desktop grant.
            // Never open a listener for a grant that has already expired.
            if let Self::Window(control) = self
                && control.started.elapsed() >= window
            {
                return Err(Box::new(ListenerExpired));
            }
            let listener = std::net::TcpListener::bind(profile.host)?;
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
