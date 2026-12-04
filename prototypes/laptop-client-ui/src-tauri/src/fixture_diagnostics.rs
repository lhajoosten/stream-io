//! Offline health policy for explicitly continuous synthetic fixtures.
//!
//! The caller owns aggregation and evidence provenance. It supplies complete,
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
