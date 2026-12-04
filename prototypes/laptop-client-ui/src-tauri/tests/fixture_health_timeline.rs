//! Deterministic reference trace for the offline presentation classifier.
//!
//! Every 100 ms, a logical frame is due. Within this finite test, playback is
//! expected continuously, even where acknowledgements are deliberately absent.
//! The trace supplies no actual frame, renderer callback, or device timing.

use std::{collections::BTreeSet, num::NonZeroU32, time::Duration};

use stream_io_laptop_shell::fixture_diagnostics::{FixtureHealth, FixtureWindow, Health, Reading};

const MARKER_PERIOD_MS: u64 = 100;
const WINDOW_MS: u64 = 5_000;
const MINIMUM_PER_WINDOW: u32 = 50;
const LAST_TICK: u64 = 170;

/// Produces logical frame identifiers and marker times, including duplicate paints.
fn marker_trace() -> impl Iterator<Item = (u64, u64)> {
    (1..=LAST_TICK)
        .filter(|tick| !(51..=100).contains(tick))
        .flat_map(|tick| {
            // Both markers belong to the same 100 ms slot.
            let when = tick * MARKER_PERIOD_MS;
            [(tick, when - 1), (tick, when)]
        })
}

/// Counts unique markers in the right-closed observation interval (start, end].
fn window_ending_at(end_ms: u64) -> FixtureWindow {
    let start_ms = end_ms - WINDOW_MS;
    let unique = marker_trace()
        .filter(|&(_, time)| time > start_ms && time <= end_ms)
        .map(|(frame, _)| frame)
        .collect::<BTreeSet<_>>();
    FixtureWindow {
        start: Duration::from_millis(start_ms),
        end: Duration::from_millis(end_ms),
        unique_presentations: u32::try_from(unique.len()).expect("bounded reference trace"),
        stall_observed: false,
    }
}

#[test]
fn continuous_reference_trace_classifies_missing_and_recovering_cadence() {
    // 170 scheduled slots, 50 omitted slots, two markers per remaining slot.
    assert_eq!(marker_trace().count(), 240);
    let minimum = NonZeroU32::new(MINIMUM_PER_WINDOW).expect("positive fixture contract");
    let mut health = FixtureHealth::new(Duration::ZERO, minimum);
    for (second, count, expected) in [
        (5, 50, Health::Stable),
        (6, 40, Health::Stable),
        (7, 30, Health::Unstable),
        (8, 20, Health::Unstable),
        (9, 10, Health::Unstable),
        (10, 0, Health::Unstable),
        (11, 10, Health::Unstable),
        (12, 20, Health::Unstable),
        (13, 30, Health::Unstable),
        (14, 40, Health::Unstable),
        (15, 50, Health::Unstable),
        (16, 50, Health::Unstable),
        (17, 50, Health::Stable),
    ] {
        let now = Duration::from_secs(second);
        health.observe(now, window_ending_at(second * 1_000));
        assert_eq!(
            health.reading(now),
            Reading::Fresh {
                age: Duration::ZERO,
                health: expected,
                unique_presentations_in_window: count,
            },
            "reference observation at {second} s"
        );
    }
}
