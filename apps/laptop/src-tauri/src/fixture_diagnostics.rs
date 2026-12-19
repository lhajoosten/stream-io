//! Offline fixture diagnostics. The finite clip and continuous fixture have
//! different evidence boundaries.
//!
//! For continuous fixtures the caller owns aggregation. It supplies complete,
//! deduplicated rolling windows on a one-second timeline, not paint callbacks,
//! single frame counts, or live transport metrics.

use std::{num::NonZeroU32, time::Duration};

const WINDOW: Duration = Duration::from_secs(5);
const STEP: Duration = Duration::from_secs(1);
const STALE_AFTER: Duration = Duration::from_secs(3);

/// One full synthetic-fixture observation, on the caller's monotonic clock.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct FixtureWindow {
    pub start: Duration,
    pub end: Duration,
    pub unique_presentations: u32,
    /// True only when the sampler established a stall during expected playback.
    pub stall_observed: bool,
}

/// Health describes fixture presentation symptoms, not the underlying cause.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Health {
    Unknown,
    Stable,
    Unstable,
}

/// A sanitized health reading without transport or capture measurements.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Reading {
    WaitingForWindow,
    Stale {
        age: Duration,
    },
    Fresh {
        age: Duration,
        health: Health,
        unique_presentations_in_window: u32,
    },
}

/// Exact native preview states. No URL, session ID, frame ID or error payload.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum ClipPhase {
    #[default]
    Idle,
    Preparing,
    Playing,
    Paused,
    Stopping,
    Stopped,
    Complete,
    Unavailable,
}

/// Only aggregate evidence crosses into the native menu. The four-frame
/// source never declares continuous playback or a minimum cadence.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ClipSnapshot {
    pub phase: ClipPhase,
    pub reading: Reading,
    /// Time between the first and last unique software markers, if measurable.
    pub span: Option<Duration>,
}

impl ClipSnapshot {
    /// N unique markers cover N - 1 intervals. Exclude startup and idle time.
    pub fn cadence(self) -> Option<f64> {
        match (self.reading, self.span) {
            (
                Reading::Fresh {
                    unique_presentations_in_window: n,
                    ..
                },
                Some(span),
            ) if n >= 2 && !span.is_zero() => Some(f64::from(n - 1) / span.as_secs_f64()),
            _ => None,
        }
    }
}

/// UI-thread accumulator for the pinned four-frame fixture. Reduce events
/// synchronously to two small counters and two timestamps. No queue or log.
#[derive(Default)]
pub struct ClipSampler {
    phase: ClipPhase,
    next: u8,
    count: u8,
    first: Duration,
    last: Duration,
}

impl ClipSampler {
    /// Only successful completion retains a final snapshot. New attempts,
    /// pauses and abandoned playback erase any previous evidence.
    pub fn transition(&mut self, phase: ClipPhase) {
        if !matches!(phase, ClipPhase::Playing | ClipPhase::Complete) {
            *self = Self::default();
        }
        self.phase = phase;
    }

    /// Accept only markers acknowledged by the current preview policy.
    /// Time here is unscaled monotonic elapsed time, never the media PTS.
    pub fn acknowledged(&mut self, index: usize, now: Duration) {
        // The policy issues strictly ordered permits. Ignore stale callbacks
        // even if the previous measurement has since expired.
        if self.phase != ClipPhase::Playing || index >= 4 || index < usize::from(self.next) {
            return;
        }
        self.next = index as u8 + 1;
        if now < self.last || now - self.last > STALE_AFTER {
            self.count = 0;
        }
        if self.count == 0 {
            self.first = now;
        }
        self.last = now;
        self.count += 1;
    }

    pub fn snapshot(&self, now: Duration) -> ClipSnapshot {
        let mut snapshot = ClipSnapshot {
            phase: self.phase,
            reading: Reading::WaitingForWindow,
            span: None,
        };
        if self.count == 0 {
            return snapshot;
        }
        if let Some(age) = now.checked_sub(self.last) {
            snapshot.reading = if age > STALE_AFTER {
                Reading::Stale { age }
            } else {
                let span = self.last - self.first;
                snapshot.span = (!span.is_zero()).then_some(span);
                Reading::Fresh {
                    age,
                    health: Health::Unknown,
                    unique_presentations_in_window: u32::from(self.count),
                }
            };
        }
        snapshot
    }
}

/// Tracks one continuous observation epoch and its hysteresis counters.
pub struct FixtureHealth {
    minimum_presentations: NonZeroU32,
    epoch_start: Duration,
    latest: Option<FixtureWindow>,
    health: Health,
    failures: u8,
    passes: u8,
}

impl FixtureHealth {
    /// Requires a minimum explicitly declared by the continuous fixture author.
    pub const fn new(epoch_start: Duration, minimum_presentations: NonZeroU32) -> Self {
        Self {
            minimum_presentations,
            epoch_start,
            latest: None,
            health: Health::Unknown,
            failures: 0,
            passes: 0,
        }
    }

    /// Discards evidence on pause, reconnect, teardown, or timestamp discontinuity.
    ///
    /// The caller must stop sampling during intentional idle and set a new epoch
    /// on resume, making any window that crosses the boundary unusable.
    pub fn reset(&mut self, epoch_start: Duration) {
        *self = Self::new(epoch_start, self.minimum_presentations);
    }

    /// Consumes one fresh, complete, strictly newer window. Ignores invalid input.
    pub fn observe(&mut self, now: Duration, window: FixtureWindow) {
        if window.start < self.epoch_start
            || window.end.checked_sub(window.start) != Some(WINDOW)
            || !matches!(now.checked_sub(window.end), Some(age) if age <= STALE_AFTER)
        {
            return;
        }

        if let Some(previous) = self.latest {
            if window.end <= previous.end {
                return;
            }

            // Missing evaluation ticks break both the state and the streak.
            if window.end - previous.end != STEP || now - previous.end > STALE_AFTER {
                self.health = Health::Unknown;
                self.failures = 0;
                self.passes = 0;
            }
        }

        self.latest = Some(window);
        self.record(window);
    }

    fn record(&mut self, window: FixtureWindow) {
        let fails =
            window.stall_observed || window.unique_presentations < self.minimum_presentations.get();
        if fails {
            self.passes = 0;
            self.failures = (self.failures + 1).min(2);
            if self.failures == 2 {
                self.health = Health::Unstable;
            }
        } else {
            self.failures = 0;
            self.passes = (self.passes + 1).min(3);
            if self.health != Health::Unstable || self.passes == 3 {
                self.health = Health::Stable;
            }
        }
    }

    /// Reads age independently of health; a stale frame count is never shown as zero.
    pub fn reading(&self, now: Duration) -> Reading {
        let Some(window) = self.latest else {
            return Reading::WaitingForWindow;
        };
        let Some(age) = now.checked_sub(window.end) else {
            return Reading::WaitingForWindow;
        };
        if age > STALE_AFTER {
            return Reading::Stale { age };
        }

        Reading::Fresh {
            age,
            health: self.health,
            unique_presentations_in_window: window.unique_presentations,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seconds(value: u64) -> Duration {
        Duration::from_secs(value)
    }

    fn policy() -> FixtureHealth {
        FixtureHealth::new(Duration::ZERO, NonZeroU32::new(8).unwrap())
    }

    fn window(end: u64, count: u32, stall_observed: bool) -> FixtureWindow {
        FixtureWindow {
            start: seconds(end - 5),
            end: seconds(end),
            unique_presentations: count,
            stall_observed,
        }
    }

    fn fresh(age: u64, health: Health, count: u32) -> Reading {
        Reading::Fresh {
            age: seconds(age),
            health,
            unique_presentations_in_window: count,
        }
    }

    #[test]
    fn finite_clip_counts_only_distinct_accepted_markers_on_elapsed_time() {
        let mut clip = ClipSampler::default();
        clip.acknowledged(0, seconds(1));
        assert_eq!(clip.snapshot(seconds(1)).reading, Reading::WaitingForWindow);
        clip.transition(ClipPhase::Playing);
        clip.acknowledged(0, seconds(2));
        clip.acknowledged(0, seconds(2));
        clip.acknowledged(usize::MAX, seconds(2));
        assert_eq!(
            clip.snapshot(seconds(2)).reading,
            fresh(0, Health::Unknown, 1)
        );
        assert_eq!(clip.snapshot(seconds(2)).cadence(), None);
        // Two markers with the same timestamp do not imply an infinite rate.
        clip.acknowledged(1, seconds(2));
        assert_eq!(clip.snapshot(seconds(2)).cadence(), None);
        clip.acknowledged(2, seconds(3));
        clip.acknowledged(3, Duration::from_millis(3500));
        clip.transition(ClipPhase::Complete);
        let end = clip.snapshot(Duration::from_millis(3500));
        assert_eq!(end.phase, ClipPhase::Complete);
        assert_eq!(end.reading, fresh(0, Health::Unknown, 4));
        assert_eq!(end.span, Some(Duration::from_millis(1500)));
        assert_eq!(end.cadence(), Some(2.0));
        clip.transition(ClipPhase::Preparing);
        assert_eq!(clip.snapshot(seconds(4)).reading, Reading::WaitingForWindow);
    }

    #[test]
    fn finite_clip_expiry_and_discontinuity_cannot_refresh_an_old_rate() {
        let mut clip = ClipSampler::default();
        clip.transition(ClipPhase::Playing);
        clip.acknowledged(0, seconds(1));
        clip.acknowledged(1, seconds(2));
        assert_eq!(clip.snapshot(seconds(5)).cadence(), Some(1.0));
        clip.acknowledged(1, seconds(6));
        let stale = clip.snapshot(seconds(6));
        assert_eq!(stale.reading, Reading::Stale { age: seconds(4) });
        assert_eq!(stale.cadence(), None);
        assert_eq!(stale.span, None);
        clip.acknowledged(2, seconds(6));
        assert_eq!(
            clip.snapshot(seconds(6)).reading,
            fresh(0, Health::Unknown, 1)
        );
        assert_eq!(clip.snapshot(seconds(5)).reading, Reading::WaitingForWindow);
        clip.acknowledged(3, seconds(5));
        assert_eq!(clip.snapshot(seconds(5)).cadence(), None);
    }

    #[test]
    fn pause_stop_failure_and_restart_isolate_marker_history() {
        let mut clip = ClipSampler::default();
        for phase in [
            ClipPhase::Paused,
            ClipPhase::Stopping,
            ClipPhase::Stopped,
            ClipPhase::Unavailable,
            ClipPhase::Preparing,
        ] {
            clip.transition(ClipPhase::Playing);
            clip.acknowledged(0, seconds(0));
            clip.acknowledged(1, seconds(1));
            assert_eq!(clip.snapshot(seconds(1)).cadence(), Some(1.0));
            clip.transition(phase);
            clip.acknowledged(2, seconds(2));
            assert_eq!(clip.snapshot(seconds(2)).reading, Reading::WaitingForWindow);
            clip.transition(ClipPhase::Playing);
            assert_eq!(clip.snapshot(seconds(2)).cadence(), None);
        }
    }

    #[test]
    fn waits_for_a_full_fresh_window_and_keeps_real_zero() {
        let mut policy = policy();
        assert_eq!(policy.reading(seconds(4)), Reading::WaitingForWindow);
        let mut partial = window(5, 0, false);
        partial.start = seconds(1);
        policy.observe(seconds(5), partial);
        policy.observe(seconds(4), window(5, 0, false));
        policy.observe(seconds(9), window(5, 0, false));
        assert_eq!(policy.reading(seconds(9)), Reading::WaitingForWindow);
        policy.observe(seconds(6), window(6, 0, false));
        assert_eq!(policy.reading(seconds(6)), fresh(0, Health::Unknown, 0));
    }

    #[test]
    fn cadence_and_stall_drive_hysteresis_without_double_counting() {
        let mut policy = policy();
        for (end, count, stall, expected) in [
            (5, 8, false, Health::Stable),
            (6, 7, false, Health::Stable),
            (7, 9, true, Health::Unstable),
            (8, 8, false, Health::Unstable),
            (9, 8, false, Health::Unstable),
            (10, 0, false, Health::Unstable),
            (11, 8, false, Health::Unstable),
            (12, 8, false, Health::Unstable),
            (13, 8, false, Health::Stable),
        ] {
            policy.observe(seconds(end), window(end, count, stall));
            policy.observe(seconds(end), window(end, count + 1, false));
            policy.observe(seconds(end), window(5, 0, true));
            assert_eq!(policy.reading(seconds(end)), fresh(0, expected, count));
        }
    }

    #[test]
    fn freshness_has_an_exact_boundary_and_a_gap_clears_the_previous_streak() {
        let mut policy = policy();
        policy.observe(seconds(5), window(5, 8, false));
        policy.observe(seconds(6), window(6, 0, false));
        assert_eq!(policy.reading(seconds(9)), fresh(3, Health::Stable, 0));
        assert_eq!(
            policy.reading(seconds(9) + Duration::from_nanos(1)),
            Reading::Stale {
                age: seconds(3) + Duration::from_nanos(1)
            }
        );
        policy.observe(seconds(10), window(10, 0, false));
        assert_eq!(policy.reading(seconds(10)), fresh(0, Health::Unknown, 0));
        policy.observe(seconds(11), window(11, 0, false));
        assert_eq!(policy.reading(seconds(11)), fresh(0, Health::Unstable, 0));
    }

    #[test]
    fn delayed_adjacent_window_cannot_restore_stale_health() {
        let mut policy = policy();
        policy.observe(seconds(5), window(5, 8, false));
        policy.observe(seconds(9), window(6, 0, false));
        assert_eq!(policy.reading(seconds(9)), fresh(3, Health::Unknown, 0));
    }

    #[test]
    fn reset_rejects_windows_that_include_the_previous_epoch() {
        let mut policy = policy();
        policy.observe(seconds(5), window(5, 8, false));
        policy.reset(seconds(6));
        policy.observe(seconds(10), window(10, 8, false));
        assert_eq!(policy.reading(seconds(10)), Reading::WaitingForWindow);
        policy.observe(seconds(11), window(11, 8, false));
        assert_eq!(policy.reading(seconds(11)), fresh(0, Health::Stable, 8));
    }
}
