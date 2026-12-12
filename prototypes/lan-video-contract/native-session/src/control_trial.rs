//! Single-use, synthetic two-window trial. The worker owns the only TLS stream.
//! The host target is just these three numbers, never an input callback.
use super::{Result, Role, host};
use std::{
    collections::VecDeque,
    path::PathBuf,
    sync::{
        Arc, Mutex, MutexGuard,
        atomic::{AtomicBool, Ordering},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

mod protocol;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Action {
    Left,
    Right,
    A(bool),
    B(bool),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Phase {
    Preparing,
    Listening,
    AwaitingApproval,
    On,
    Ended,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Status {
    pub phase: Phase,
    // These describe the host target only. The laptop never learns its state.
    pub position: i8,
    pub a: bool,
    pub b: bool,
    pub events: u32,
}

struct State {
    status: Status,
    queue: VecDeque<Action>,
    last_poll: Instant,
}

const QUEUE_LIMIT: usize = 16;
const UI_TIMEOUT: Duration = Duration::from_secs(2);

impl State {
    fn check(&self) -> Result<()> {
        if self.status.phase == Phase::Ended || self.last_poll.elapsed() >= UI_TIMEOUT {
            return Err("trial stopped or window unresponsive".into());
        }
        Ok(())
    }

    fn apply(&mut self, action: Action) -> Result<()> {
        self.check()?;
        let status = &mut self.status;
        if status.phase != Phase::On {
            return Err("host approval required".into());
        }
        status.events = status.events.checked_add(1).ok_or("event limit")?;
        match action {
            Action::Left => status.position = (status.position - 1).max(-4),
            Action::Right => status.position = (status.position + 1).min(4),
            Action::A(held) => status.a = held,
            Action::B(held) => status.b = held,
        }
        Ok(())
    }
}

struct Shared {
    state: Mutex<State>,
    listener: Arc<host::Control>,
    cancel: AtomicBool,
}

impl Shared {
    // Policy lock precedes state, never the reverse. No UI, network or file
    // calls with state held. Stop and application serialize on this one lock.
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn end(&self) {
        {
            let mut state = self.lock();
            state.status.phase = Phase::Ended;
            state.status.a = false;
            state.status.b = false;
            state.queue.clear();
        }
        self.cancel.store(true, Ordering::Release);
        self.listener.stop();
    }
}

// Release on every worker exit, including unwind before the UI next polls.
struct Worker(Arc<Shared>);

impl Drop for Worker {
    fn drop(&mut self) {
        self.0.end();
    }
}

/// One connection, one grant. Stop is terminal. Drop joins the worker.
pub struct Trial {
    role: Role,
    shared: Arc<Shared>,
    worker: Option<JoinHandle<()>>,
}

impl Trial {
    fn new(role: Role) -> Self {
        let shared = Arc::new(Shared {
            state: Mutex::new(State {
                status: Status {
                    phase: Phase::Preparing,
                    position: 0,
                    a: false,
                    b: false,
                    events: 0,
                },
                queue: VecDeque::new(),
                last_poll: Instant::now(),
            }),
            listener: host::Control::new(),
            cancel: AtomicBool::new(false),
        });
        Self {
            role,
            shared,
            worker: None,
        }
    }

    pub fn start(role: Role, profile: PathBuf) -> Result<Self> {
        let mut trial = Self::new(role);
        let owner = trial.shared.clone();
        let worker = thread::Builder::new().spawn(move || {
            let worker = Worker(owner);
            // Collapse failures to Ended. Never display paths, identities
            // or peer-provided data in the local window.
            let _ = match role {
                Role::Host => protocol::host(&worker.0, &profile),
                Role::Laptop => protocol::laptop(&worker.0, &profile),
            };
        })?;
        trial.worker = Some(worker);
        Ok(trial)
    }

    /// The local owner window must refresh regularly and stop on focus loss.
    pub fn poll(&self) -> Status {
        let listening = matches!(self.shared.listener.io_phase(), Ok(host::Phase::Waiting));
        let mut state = self.shared.lock();
        if state.last_poll.elapsed() >= UI_TIMEOUT {
            drop(state);
            self.stop();
            return self.shared.lock().status;
        }
        state.last_poll = Instant::now();
        let mut status = state.status;
        if listening && status.phase == Phase::Preparing {
            status.phase = Phase::Listening;
        }
        status
    }

    /// Only for a local host approval after this connection authenticated.
    pub fn approve(&self) -> bool {
        let mut state = self.shared.lock();
        if self.role != Role::Host
            || state.check().is_err()
            || state.status.phase != Phase::AwaitingApproval
        {
            return false;
        }
        state.status.phase = Phase::On;
        true
    }

    /// A full queue ends the trial instead of dropping a release or delaying it.
    pub fn send(&self, action: Action) -> bool {
        let mut state = self.shared.lock();
        if self.role != Role::Laptop || state.check().is_err() || state.status.phase != Phase::On {
            return false;
        }
        if state.queue.len() == QUEUE_LIMIT {
            drop(state);
            self.stop();
            return false;
        }
        state.queue.push_back(action);
        true
    }

    pub fn stop(&self) {
        self.shared.end();
    }
}

impl Drop for Trial {
    fn drop(&mut self) {
        self.stop();
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

#[cfg(all(test, feature = "loopback-fixture"))]
mod tests;

#[cfg(test)]
mod local {
    use super::*;

    #[test]
    fn full_queue_stops_instead_of_losing_a_release() {
        let trial = Trial::new(Role::Laptop);
        trial.shared.lock().status.phase = Phase::On;
        for _ in 0..QUEUE_LIMIT {
            assert!(trial.send(Action::A(true)));
        }
        assert!(!trial.send(Action::A(false)));
        assert_eq!(trial.poll().phase, Phase::Ended);
        assert!(trial.shared.lock().queue.is_empty());
    }

    #[test]
    fn stale_window_cannot_refresh_an_active_grant_or_apply_an_action() {
        let trial = Trial::new(Role::Host);
        {
            let mut state = trial.shared.lock();
            state.status.phase = Phase::On;
            for _ in 0..10 {
                state.apply(Action::Right).unwrap();
            }
            assert_eq!(state.status.position, 4);
            for _ in 0..10 {
                state.apply(Action::Left).unwrap();
            }
            state.apply(Action::A(true)).unwrap();
            state.apply(Action::B(true)).unwrap();
            state.last_poll -= UI_TIMEOUT;
            assert!(state.apply(Action::Right).is_err());
        }
        let status = trial.poll();
        assert_eq!(status.phase, Phase::Ended);
        assert!(!status.a && !status.b);
        assert_eq!(status.position, -4);
        assert!(!trial.approve());
    }
}
