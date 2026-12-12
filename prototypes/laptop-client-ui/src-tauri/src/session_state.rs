//! GUI-thread session transition policy. Network workers hold only a token.
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

pub type Token = Arc<AtomicBool>;
#[derive(Default)]
pub struct SessionState {
    active: Option<Token>,
    closing: bool,
    reviewing: bool,
}
#[derive(Debug, PartialEq, Eq)]
pub enum Completion {
    Ignore,
    Closed,
    Disconnected,
    Failed,
}
impl SessionState {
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

    pub fn can_connect(&self, approved: bool) -> bool {
        approved && self.idle()
    }
    pub fn start(&mut self, approved: bool) -> Option<Token> {
        if !self.can_connect(approved) {
            return None;
        }
        let token = Arc::new(AtomicBool::new(false));
        self.active = Some(token.clone());
        Some(token)
    }
    fn current(&self, token: &Token) -> bool {
        self.active
            .as_ref()
            .is_some_and(|active| Arc::ptr_eq(active, token))
    }
    pub fn may_show_connected(&self, token: &Token) -> bool {
        !self.closing && self.current(token) && !token.load(Ordering::Acquire)
    }
    pub fn disconnect(&mut self) -> bool {
        if let Some(token) = &self.active {
            token.store(true, Ordering::Release);
            true
        } else {
            false
        }
    }
    /// A close request permanently fences further connects, even before teardown completes.
    pub fn close_requested(&mut self) -> bool {
        self.closing = true;
        self.disconnect()
    }
    pub fn complete(&mut self, token: &Token, success: bool) -> Completion {
        if !self.current(token) {
            return Completion::Ignore;
        }
        self.active = None;
        if self.closing {
            Completion::Closed
        } else if success {
            Completion::Disconnected
        } else {
            Completion::Failed
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn owner_changes_require_idle_even_while_cancelling_or_in_a_modal_loop() {
        let mut state = SessionState::default();
        let token = state.start(true).unwrap();
        assert!(!state.begin_review());
        assert!(state.may_show_connected(&token));
        assert!(!state.begin_review());
        assert!(state.disconnect());
        assert!(!state.begin_review());
        assert_eq!(state.complete(&token, true), Completion::Disconnected);
        assert!(state.begin_review());
        assert!(state.start(true).is_none());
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
    fn stale_menu_approval_cannot_start_a_worker() {
        let mut state = SessionState::default();
        assert!(!state.can_connect(false));
        assert!(state.can_connect(true));
        assert!(state.start(false).is_none());
        let token = state.start(true).unwrap();
        assert!(!state.can_connect(true));
        assert_eq!(state.complete(&token, false), Completion::Failed);
        assert!(state.start(false).is_none());
        assert!(state.can_connect(true));
    }
    #[test]
    fn delayed_connected_after_cancel_or_completion_is_ignored() {
        let mut state = SessionState::default();
        let first = state.start(true).unwrap();
        assert!(state.may_show_connected(&first));
        assert!(state.disconnect());
        assert!(!state.may_show_connected(&first));
        assert_eq!(state.complete(&first, true), Completion::Disconnected);
        let second = state.start(true).unwrap();
        assert!(!state.may_show_connected(&first));
        assert_eq!(state.complete(&first, false), Completion::Ignore);
        assert!(state.may_show_connected(&second));
    }
    #[test]
    fn close_fences_new_sessions_and_old_completions() {
        let mut state = SessionState::default();
        let token = state.start(true).unwrap();
        assert!(state.close_requested());
        assert!(!state.may_show_connected(&token));
        assert!(state.start(true).is_none());
        assert_eq!(state.complete(&token, true), Completion::Closed);
        assert!(state.start(true).is_none());
        assert_eq!(state.complete(&token, true), Completion::Ignore);
    }
    #[test]
    fn repeated_requests_cannot_overlap_a_worker() {
        let mut state = SessionState::default();
        assert!(!state.disconnect());
        let token = state.start(true).unwrap();
        assert!(state.start(true).is_none());
        assert!(state.disconnect());
        assert!(state.disconnect());
        assert!(state.start(true).is_none());
        assert_eq!(state.complete(&token, true), Completion::Disconnected);
        assert!(state.start(true).is_some());
    }

    #[test]
    fn failed_close_is_not_reported_as_disconnected() {
        let mut state = SessionState::default();
        let token = state.start(true).unwrap();
        assert!(state.disconnect());
        assert_eq!(state.complete(&token, false), Completion::Failed);
    }
}
