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

/// Only the laptop's dedicated, foreground test area drives these events.
/// No scan codes, text, coordinates or arbitrary messages enter the trial.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PadEvent {
    Focus,
    Blur,
    PointerLeft,
    Input(Action),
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
    // Local to the laptop. Focus is never granted by the network.
    pub pad_focused: bool,
    // These are the local holds on each end, never remote acknowledgements.
    pub a: bool,
    pub b: bool,
    // Only the host tracks its target and received event count.
    pub position: i8,
    pub events: u32,
}

struct State {
    status: Status,
    queue: VecDeque<(Instant, Action)>,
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

    fn next_action(&mut self) -> Result<Option<Action>> {
        match self.queue.pop_front() {
            None => Ok(None),
            Some((queued, action)) if queued.elapsed() < protocol::ROUND => Ok(Some(action)),
            Some(_) => Err("stale control event".into()),
        }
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
        self.end_locked(self.lock());
    }

    fn end_locked(&self, mut state: MutexGuard<'_, State>) {
        state.status.phase = Phase::Ended;
        state.status.pad_focused = false;
        state.status.a = false;
        state.status.b = false;
        state.queue.clear();
        drop(state);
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
                    pad_focused: false,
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
            self.shared.end_locked(state);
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

    /// Focus must follow the grant. Losing it or losing a pointer hold is
    /// terminal, even with queued actions. Never drop an individual release.
    pub fn pad_event(&self, event: PadEvent) -> bool {
        let mut state = self.shared.lock();
        if self.role != Role::Laptop || state.status.phase != Phase::On {
            return false;
        }
        if state.check().is_err() {
            self.shared.end_locked(state);
            return false;
        }
        let action = match event {
            PadEvent::Focus => {
                state.status.pad_focused = true;
                return true;
            }
            _ if !state.status.pad_focused => return false,
            PadEvent::PointerLeft if !state.status.b => return false,
            PadEvent::Blur | PadEvent::PointerLeft => {
                self.shared.end_locked(state);
                return true;
            }
            PadEvent::Input(action) => action,
        };
        self.queue_action(state, action)
    }

    fn queue_action(&self, mut state: MutexGuard<'_, State>, action: Action) -> bool {
        // Ignore repeats and unmatched ups, including the click that focused
        // the pad. A release always belongs to a down from this grant.
        match action {
            Action::A(down) if state.status.a == down => return false,
            Action::B(down) if state.status.b == down => return false,
            Action::A(down) => state.status.a = down,
            Action::B(down) => state.status.b = down,
            Action::Left | Action::Right => {}
        }
        if state.queue.len() == QUEUE_LIMIT {
            self.shared.end_locked(state);
            return false;
        }
        state.queue.push_back((Instant::now(), action));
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
    use super::{Action::*, PadEvent::*, *};

    fn approved_laptop() -> Trial {
        let trial = Trial::new(Role::Laptop);
        trial.shared.lock().status.phase = Phase::On;
        assert!(trial.pad_event(Focus));
        trial
    }

    #[test]
    fn only_a_freshly_focused_approved_laptop_can_queue_actions() {
        let host = Trial::new(Role::Host);
        host.shared.lock().status.phase = Phase::On;
        let laptop = Trial::new(Role::Laptop);
        laptop.shared.lock().status.phase = Phase::AwaitingApproval;
        for trial in [&host, &laptop] {
            assert!(!trial.pad_event(Focus));
            assert!(!trial.pad_event(Input(A(true))));
            assert!(trial.shared.lock().queue.is_empty());
        }
        laptop.shared.lock().status.phase = Phase::On;
        assert!(!laptop.pad_event(Input(Right)));
        assert!(laptop.pad_event(Focus));
        assert!(!laptop.pad_event(Input(B(false))));
        assert!(!laptop.pad_event(PointerLeft));
        for action in [A(true), B(true), A(false), B(false)] {
            assert!(laptop.pad_event(Input(action)));
            assert!(!laptop.pad_event(Input(action)));
        }
        let mut state = laptop.shared.lock();
        for action in [A(true), B(true), A(false), B(false)] {
            assert_eq!(state.next_action().unwrap(), Some(action));
        }
        assert_eq!(state.next_action().unwrap(), None);
    }

    #[test]
    fn losing_focus_or_a_drag_purges_pending_events_and_disarms_both_holds() {
        for event in [Blur, PointerLeft] {
            let trial = approved_laptop();
            for action in [A(true), B(true), Right] {
                assert!(trial.pad_event(Input(action)));
            }
            assert!(trial.pad_event(event));
            assert!(!trial.pad_event(Focus));
            assert!(!trial.pad_event(Input(Right)));
            let status = trial.poll();
            assert_eq!(status.phase, Phase::Ended);
            assert!(!status.pad_focused && !status.a && !status.b);
            assert!(trial.shared.lock().queue.is_empty());
        }
    }

    #[test]
    fn delayed_actions_cannot_be_sent() {
        let trial = approved_laptop();
        assert!(trial.pad_event(Input(Right)));
        let mut state = trial.shared.lock();
        state.queue[0].0 -= protocol::ROUND;
        assert!(state.next_action().is_err());
    }

    #[test]
    fn full_queue_stops_instead_of_losing_a_release() {
        let trial = approved_laptop();
        assert!(trial.pad_event(Input(A(true))));
        for _ in 1..QUEUE_LIMIT {
            assert!(trial.pad_event(Input(Right)));
        }
        assert!(!trial.pad_event(Input(A(false))));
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
