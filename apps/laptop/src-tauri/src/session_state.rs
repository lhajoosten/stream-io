//! GUI-thread session transition policy. Network workers hold only a token.
use std::{
    error::Error,
    io,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

pub type Token = Arc<AtomicBool>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Connect,
    Retry,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stop {
    Cancel,
    Disconnect,
}

struct Attempt<P> {
    token: Token,
    pc: Option<P>,
    action: Action,
    connected: bool,
}

// P is the opaque saved approval, including the local display name. A refresh
// may replace the displayed PC but must never retarget an attempt or its retry.
pub struct SessionState<P> {
    active: Option<Attempt<P>>,
    retry: Option<P>,
    closing: bool,
    reviewing: bool,
}

impl<P> Default for SessionState<P> {
    fn default() -> Self {
        Self {
            active: None,
            retry: None,
            closing: false,
            reviewing: false,
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    Clean,
    HostStopped,
    TimedOut,
    Failed,
}

impl Outcome {
    pub fn failure(error: &(dyn Error + 'static)) -> Self {
        // Never parse or display transport, TLS or profile error messages.
        match error.downcast_ref::<io::Error>() {
            Some(e) if e.kind() == io::ErrorKind::TimedOut => Self::TimedOut,
            _ => Self::Failed,
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum Completion {
    Ignore,
    Closed,
    Cancelled,
    Disconnected,
    CloseFailed,
    HostStopped,
    PairingChanged,
    TimedOut,
    Lost,
    Failed,
}

impl<P: Eq> SessionState<P> {
    pub fn idle(&self) -> bool {
        !self.closing && self.active.is_none() && !self.reviewing
    }

    // A native dialog pumps messages. Fence reentrant menu events without
    // holding a mutex over the prompt, then recheck before applying Forget.
    pub fn begin_review(&mut self) -> bool {
        if !self.idle() {
            return false;
        }
        self.reviewing = true;
        true
    }

    pub fn may_apply_review(&self) -> bool {
        self.reviewing && !self.closing && self.active.is_none()
    }

    pub fn end_review(&mut self) {
        self.reviewing = false;
    }

    pub fn refresh(&mut self, current: &P) {
        if let Some(active) = &mut self.active
            && active.pc.as_ref() != Some(current)
        {
            // An observed replacement cannot be undone by restoring a name.
            active.pc = None;
        }
        if self.retry.as_ref() != Some(current) {
            self.retry = None;
        }
    }

    pub fn can_start(&self, action: Action, approved: Option<&P>) -> bool {
        self.idle()
            && approved.is_some()
            && match action {
                Action::Connect => self.retry.is_none(),
                Action::Retry => self.retry.as_ref() == approved,
            }
    }

    pub fn start(&mut self, action: Action, approved: Option<P>) -> Option<Token> {
        if !self.can_start(action, approved.as_ref()) {
            return None;
        }
        self.retry = None;
        let token = Arc::new(AtomicBool::new(false));
        self.active = Some(Attempt {
            token: token.clone(),
            pc: approved,
            action,
            connected: false,
        });
        Some(token)
    }

    pub fn connected(&mut self, token: &Token) -> bool {
        let Some(active) = &mut self.active else {
            return false;
        };
        if !Arc::ptr_eq(&active.token, token) || active.connected || token.load(Ordering::Acquire) {
            return false;
        }
        active.connected = true;
        true
    }

    /// Return the phase only for the first stop. Closing the window must
    /// still wait for teardown even if the owner already pressed Cancel.
    pub fn disconnect(&mut self) -> Option<Stop> {
        let active = self.active.as_ref()?;
        if active.token.swap(true, Ordering::AcqRel) {
            return None;
        }
        Some(if active.connected {
            Stop::Disconnect
        } else {
            Stop::Cancel
        })
    }

    pub fn close_requested(&mut self) -> bool {
        self.closing = true;
        self.disconnect();
        self.active.is_some()
    }

    /// Called only after connect returns and drops the socket and reservation.
    pub fn complete(&mut self, token: &Token, outcome: Outcome, current: &P) -> Completion {
        let Some(active) = self.active.take_if(|a| Arc::ptr_eq(&a.token, token)) else {
            return Completion::Ignore;
        };
        if self.closing {
            return Completion::Closed;
        }
        if active.pc.as_ref() != Some(current) {
            return Completion::PairingChanged;
        }
        if let Some(completion) = stopped_completion(token, &active, &outcome) {
            return completion;
        }
        if active.action == Action::Connect {
            self.retry = active.pc;
        }
        match outcome {
            Outcome::TimedOut => Completion::TimedOut,
            _ if active.connected => Completion::Lost,
            _ => Completion::Failed,
        }
    }
}

fn stopped_completion<P>(
    token: &Token,
    active: &Attempt<P>,
    outcome: &Outcome,
) -> Option<Completion> {
    if token.load(Ordering::Acquire) {
        if !active.connected {
            return Some(Completion::Cancelled);
        }
        if *outcome != Outcome::Clean {
            return Some(Completion::CloseFailed);
        }
    }
    match outcome {
        Outcome::Clean => Some(Completion::Disconnected),
        Outcome::HostStopped => Some(Completion::HostStopped),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::{Action::*, Completion::*, *};
    const PC: u8 = 1;
    const OTHER: u8 = 2;

    #[test]
    fn owner_changes_require_idle_even_while_cancelling_or_in_a_modal_loop() {
        let mut state = SessionState::default();
        let token = state.start(Connect, Some(PC)).unwrap();
        assert!(!state.begin_review());
        assert!(state.connected(&token));
        assert!(!state.begin_review());
        assert_eq!(state.disconnect(), Some(Stop::Disconnect));
        assert!(!state.begin_review());
        assert_eq!(state.complete(&token, Outcome::Clean, &PC), Disconnected);
        assert!(state.begin_review());
        assert!(state.start(Connect, Some(PC)).is_none());
        assert!(!state.begin_review());
        assert!(state.may_apply_review());
        state.end_review();
        assert!(!state.may_apply_review());
        assert!(state.begin_review());
        assert!(!state.close_requested());
        assert!(!state.may_apply_review());
        state.end_review();
        assert!(!state.begin_review());
    }

    #[test]
    fn timeout_requires_typed_evidence_and_differs_from_interruption() {
        assert_eq!(
            Outcome::failure(&io::Error::from(io::ErrorKind::TimedOut)),
            Outcome::TimedOut
        );
        assert_eq!(
            Outcome::failure(&io::Error::other("timed out")),
            Outcome::Failed
        );
        for (connected, outcome, expected) in [
            (false, Outcome::Failed, Failed),
            (false, Outcome::TimedOut, TimedOut),
            (true, Outcome::Failed, Lost),
            (true, Outcome::TimedOut, TimedOut),
        ] {
            let mut state = SessionState::default();
            let first = state.start(Connect, Some(PC)).unwrap();
            if connected {
                assert!(state.connected(&first));
                assert!(!state.connected(&first));
            }
            assert_eq!(state.complete(&first, outcome, &PC), expected);
            assert!(state.idle());
            assert!(state.can_start(Retry, Some(&PC)));
        }
    }

    #[test]
    fn one_manual_retry_after_teardown_ignores_old_workers() {
        let mut state = SessionState::default();
        assert!(state.start(Connect, None).is_none());
        assert!(state.start(Retry, Some(PC)).is_none());
        let first = state.start(Connect, Some(PC)).unwrap();
        assert!(state.start(Retry, Some(PC)).is_none());
        assert_eq!(state.complete(&first, Outcome::TimedOut, &PC), TimedOut);
        assert!(state.start(Connect, Some(PC)).is_none());
        assert!(state.start(Retry, None).is_none());
        assert!(state.start(Retry, Some(OTHER)).is_none());
        assert!(state.begin_review());
        assert!(state.start(Retry, Some(PC)).is_none());
        state.end_review();
        let retry = state.start(Retry, Some(PC)).unwrap();
        assert!(!Arc::ptr_eq(&retry, &first));
        assert!(state.start(Retry, Some(PC)).is_none());
        assert!(!state.connected(&first));
        assert_eq!(state.complete(&first, Outcome::Clean, &PC), Ignore);
        assert!(state.connected(&retry));
        assert_eq!(state.complete(&retry, Outcome::Failed, &PC), Lost);
        assert!(state.start(Retry, Some(PC)).is_none());
        assert!(state.start(Connect, Some(PC)).is_some());
    }

    #[test]
    fn changed_pairing_at_completion_or_refresh_invalidates_retry() {
        let mut state = SessionState::default();
        let first = state.start(Connect, Some(PC)).unwrap();
        assert_eq!(
            state.complete(&first, Outcome::Failed, &OTHER),
            PairingChanged
        );
        assert!(state.start(Retry, Some(OTHER)).is_none());
        let interrupted = state.start(Connect, Some(PC)).unwrap();
        state.refresh(&OTHER);
        state.refresh(&PC);
        assert_eq!(
            state.complete(&interrupted, Outcome::Failed, &PC),
            PairingChanged
        );
        assert!(state.start(Retry, Some(PC)).is_none());
        let second = state.start(Connect, Some(PC)).unwrap();
        assert_eq!(state.complete(&second, Outcome::Failed, &PC), Failed);
        state.refresh(&OTHER);
        state.refresh(&PC);
        assert!(state.start(Retry, Some(PC)).is_none());
    }

    #[test]
    fn cancelling_retry_waits_for_teardown_and_suppresses_late_success() {
        let mut state = SessionState::default();
        assert_eq!(state.disconnect(), None);
        let token = state.start(Connect, Some(PC)).unwrap();
        assert_eq!(state.complete(&token, Outcome::Failed, &PC), Failed);
        let retry = state.start(Retry, Some(PC)).unwrap();
        assert_eq!(state.disconnect(), Some(Stop::Cancel));
        assert_eq!(state.disconnect(), None);
        assert!(!state.connected(&retry));
        assert!(state.start(Connect, Some(PC)).is_none());
        assert!(state.start(Retry, Some(PC)).is_none());
        assert_eq!(state.complete(&retry, Outcome::TimedOut, &PC), Cancelled);
        assert!(!state.connected(&retry));
        assert!(state.start(Retry, Some(PC)).is_none());
        assert!(state.start(Connect, Some(PC)).is_some());
    }

    #[test]
    fn close_fences_new_sessions_even_after_cancel() {
        let mut state = SessionState::default();
        let token = state.start(Connect, Some(PC)).unwrap();
        assert_eq!(state.disconnect(), Some(Stop::Cancel));
        assert!(state.close_requested());
        assert!(state.close_requested());
        assert!(!state.connected(&token));
        assert!(state.start(Connect, Some(PC)).is_none());
        assert_eq!(state.complete(&token, Outcome::Clean, &PC), Closed);
        assert!(state.start(Connect, Some(PC)).is_none());
        assert_eq!(state.complete(&token, Outcome::Clean, &PC), Ignore);
    }

    #[test]
    fn authenticated_stop_consumes_the_attempt_even_before_the_connected_callback() {
        for action in [Connect, Retry] {
            let mut state = SessionState::default();
            if action == Retry {
                let first = state.start(Connect, Some(PC)).unwrap();
                assert_eq!(state.complete(&first, Outcome::Failed, &PC), Failed);
            }
            let token = state.start(action, Some(PC)).unwrap();
            if action == Connect {
                assert!(state.connected(&token));
            }
            assert_eq!(
                state.complete(&token, Outcome::HostStopped, &PC),
                HostStopped
            );
            assert!(!state.can_start(Retry, Some(&PC)));
            let next = state.start(Connect, Some(PC)).unwrap();
            assert!(!state.connected(&token));
            assert_eq!(state.complete(&token, Outcome::HostStopped, &PC), Ignore);
            assert!(state.connected(&next));
            // An observed local revocation takes priority over a peer notice.
            assert_eq!(
                state.complete(&next, Outcome::HostStopped, &OTHER),
                PairingChanged
            );
            assert!(!state.can_start(Retry, Some(&PC)));
            assert!(!state.can_start(Connect, None));
        }
    }

    #[test]
    fn deliberate_stops_never_offer_retry_or_assume_a_successful_close() {
        for (outcome, expected) in [
            (Outcome::Failed, CloseFailed),
            (Outcome::HostStopped, CloseFailed),
            (Outcome::Clean, Disconnected),
        ] {
            let mut state = SessionState::default();
            let token = state.start(Connect, Some(PC)).unwrap();
            assert!(state.connected(&token));
            assert_eq!(state.disconnect(), Some(Stop::Disconnect));
            assert_eq!(state.complete(&token, outcome, &PC), expected);
            assert!(state.start(Retry, Some(PC)).is_none());
        }
    }
}
