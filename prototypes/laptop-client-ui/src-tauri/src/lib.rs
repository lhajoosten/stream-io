//! Native-only lifecycle policy for the fixed four-frame preview.
//!
//! The eventual window adapter owns all frames, callbacks, and HWNDs. This
//! policy gives it one session at a time and never authorizes paths, commands,
//! WebView IPC, or a live source. The adapter supplies a monotonic clock.

pub mod fixture_diagnostics;

use std::time::Duration;

const OFFSETS: [Duration; 4] = [
    Duration::ZERO,
    Duration::from_nanos(33_333_300),
    Duration::from_nanos(66_666_600),
    Duration::from_millis(100),
];

/// Identifies one start attempt, not a cursor or a native resource handle.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Session(u64);

/// A permit to present exactly one frame in one active attempt.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Paint {
    session: Session,
    serial: u64,
    index: usize,
}

impl Paint {
    /// Returns the index into the already verified fixed native clip.
    pub fn index(self) -> usize {
        self.index
    }
}

/// The adapter must release resources before acknowledging this outcome.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Outcome {
    Stopped,
    Completed,
    Failed,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Phase {
    Idle,
    Starting(Session),
    Playing(Playing),
    Cleaning(Session, Outcome),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct Playing {
    session: Session,
    next: usize,
    origin: Duration,
    hidden_since: Option<Duration>,
    pending: Option<Paint>,
}

/// Serializes starts, paint permits, and cleanup acknowledgements.
pub struct Preview {
    phase: Phase,
    next_session: u64,
    next_paint: u64,
}

impl Default for Preview {
    fn default() -> Self {
        Self {
            phase: Phase::Idle,
            next_session: 1,
            next_paint: 1,
        }
    }
}

impl Preview {
    /// Reserves an idle slot; callbacks from older attempts cannot claim it.
    pub fn start(&mut self) -> Option<Session> {
        if self.phase != Phase::Idle {
            return None;
        }
        let session = Session(self.next_session);
        self.next_session = self.next_session.checked_add(1)?;
        self.phase = Phase::Starting(session);
        Some(session)
    }

    /// Enables presentation only after the adapter establishes the new pane.
    pub fn ready(&mut self, session: Session, now: Duration) -> bool {
        if self.phase != Phase::Starting(session) {
            return false;
        }
        self.phase = Phase::Playing(Playing {
            session,
            next: 0,
            origin: now,
            hidden_since: None,
            pending: None,
        });
        true
    }

    /// Suppresses updates while hidden and forgives time spent minimized.
    /// The caller must re-establish safe geometry before reporting visible.
    pub fn visibility(&mut self, session: Session, visible: bool, now: Duration) {
        let Phase::Playing(ref mut active) = self.phase else {
            return;
        };
        if active.session != session {
            return;
        }
        match (visible, active.hidden_since) {
            (false, None) => {
                active.hidden_since = Some(now);
                active.pending = None;
            }
            (true, Some(hidden_at)) if now >= hidden_at => {
                active.origin = active.origin.saturating_add(now - hidden_at);
                active.hidden_since = None;
            }
            _ => {}
        }
    }

    /// Issues at most one permit and neither skips nor acknowledges a frame.
    pub fn next_paint(&mut self, session: Session, now: Duration) -> Option<Paint> {
        let Phase::Playing(ref mut active) = self.phase else {
            return None;
        };
        if active.session != session || active.hidden_since.is_some() || active.pending.is_some() {
            return None;
        }
        let elapsed = now.checked_sub(active.origin)?;
        if elapsed < *OFFSETS.get(active.next)? {
            return None;
        }
        let paint = Paint {
            session,
            serial: self.next_paint,
            index: active.next,
        };
        self.next_paint = self.next_paint.checked_add(1)?;
        active.pending = Some(paint);
        Some(paint)
    }

    /// Confirms the permit immediately before the adapter paints on its owner thread.
    pub fn owns_paint(&self, paint: Paint) -> bool {
        matches!(self.phase, Phase::Playing(active) if active.pending == Some(paint))
    }

    /// Advances only from the exact outstanding permit after a native paint.
    /// The final acknowledgement requests cleanup, not automatic restart.
    pub fn painted(&mut self, paint: Paint) -> bool {
        let Phase::Playing(ref mut active) = self.phase else {
            return false;
        };
        if active.pending != Some(paint) {
            return false;
        }
        active.pending = None;
        active.next += 1;
        if active.next == OFFSETS.len() {
            self.phase = Phase::Cleaning(paint.session, Outcome::Completed);
        }
        true
    }

    /// Invalidates pending work immediately and starts acknowledged teardown.
    pub fn stop(&mut self, session: Session) -> bool {
        self.clean(session, Outcome::Stopped)
    }

    /// Fences the failed attempt exactly like stop, without retrying it.
    pub fn fail(&mut self, session: Session) -> bool {
        self.clean(session, Outcome::Failed)
    }

    fn clean(&mut self, session: Session, outcome: Outcome) -> bool {
        let current = match self.phase {
            Phase::Starting(current) => current,
            Phase::Playing(active) => active.session,
            _ => return false,
        };
        if current != session {
            return false;
        }
        self.phase = Phase::Cleaning(session, outcome);
        true
    }

    /// Returns the matching teardown request until the adapter confirms it.
    pub fn cleanup(&self, session: Session) -> Option<Outcome> {
        match self.phase {
            Phase::Cleaning(current, outcome) if current == session => Some(outcome),
            _ => None,
        }
    }

    /// Makes an explicit new start possible only after exact owned cleanup.
    pub fn cleaned(&mut self, session: Session) -> bool {
        if self.cleanup(session).is_none() {
            return false;
        }
        self.phase = Phase::Idle;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ms(value: u64) -> Duration {
        Duration::from_millis(value)
    }

    #[test]
    fn exact_due_time_and_order_without_duplicate_or_catchup_ack() {
        let mut preview = Preview::default();
        let session = preview.start().unwrap();
        assert_eq!(preview.next_paint(session, ms(100)), None);
        assert!(preview.ready(session, ms(100)));
        let first = preview.next_paint(session, ms(100)).unwrap();
        assert_eq!(first.index(), 0);
        assert_eq!(preview.next_paint(session, ms(900)), None);
        assert!(preview.painted(first));
        assert!(!preview.painted(first));
        assert_eq!(preview.next_paint(session, ms(133)), None);
        let second = preview.next_paint(session, ms(100) + OFFSETS[1]).unwrap();
        assert_eq!(second.index(), 1);
        assert!(preview.painted(second));
        for expected in [2, 3] {
            let paint = preview.next_paint(session, ms(900)).unwrap();
            assert_eq!(paint.index(), expected);
            assert!(preview.painted(paint));
        }
        assert_eq!(preview.cleanup(session), Some(Outcome::Completed));
        assert_eq!(preview.next_paint(session, ms(900)), None);
        assert_eq!(preview.start(), None);
        assert!(preview.cleaned(session));
        assert!(preview.start().is_some());
    }

    #[test]
    fn stop_blocks_reentry_until_cleanup_and_fences_old_callbacks() {
        let mut preview = Preview::default();
        let before = preview.start().unwrap();
        assert_eq!(preview.start(), None);
        assert!(preview.ready(before, ms(0)));
        let paint = preview.next_paint(before, ms(0)).unwrap();
        assert!(preview.stop(before));
        assert!(!preview.stop(before));
        assert!(!preview.owns_paint(paint));
        assert!(!preview.painted(paint));
        assert_eq!(preview.start(), None);
        assert_eq!(preview.cleanup(before), Some(Outcome::Stopped));
        assert!(preview.cleaned(before));
        let after = preview.start().unwrap();
        assert_ne!(before, after);
        assert!(!preview.ready(before, ms(50)));
        assert!(!preview.cleaned(before));
        assert!(preview.ready(after, ms(50)));
        assert!(!preview.painted(paint));
        assert_eq!(preview.next_paint(after, ms(50)).unwrap().index(), 0);
    }

    #[test]
    fn minimize_invalidates_outstanding_paint_and_pauses_due_time() {
        let mut preview = Preview::default();
        let session = preview.start().unwrap();
        assert!(preview.ready(session, ms(0)));
        let interrupted = preview.next_paint(session, ms(0)).unwrap();
        preview.visibility(session, false, ms(10));
        preview.visibility(session, false, ms(90));
        assert!(!preview.owns_paint(interrupted));
        assert!(!preview.painted(interrupted));
        assert_eq!(preview.next_paint(session, ms(100)), None);
        preview.visibility(session, true, ms(110));
        let resumed = preview.next_paint(session, ms(110)).unwrap();
        assert_eq!(resumed.index(), interrupted.index());
        assert_ne!(resumed, interrupted);
        assert!(!preview.painted(interrupted));
        assert!(preview.owns_paint(resumed));
        assert!(preview.painted(resumed));
        assert_eq!(preview.next_paint(session, ms(133)), None);
        assert_eq!(preview.next_paint(session, ms(134)).unwrap().index(), 1);
    }

    #[test]
    fn failed_start_cleans_up_without_implicit_retry() {
        let mut preview = Preview::default();
        let session = preview.start().unwrap();
        assert!(preview.fail(session));
        assert!(!preview.ready(session, ms(0)));
        assert_eq!(preview.cleanup(session), Some(Outcome::Failed));
        assert_eq!(preview.start(), None);
        assert!(preview.cleaned(session));
        assert_eq!(preview.next_paint(session, ms(200)), None);
        assert_eq!(preview.cleanup(session), None);
        assert!(!preview.cleaned(session));
    }
}
