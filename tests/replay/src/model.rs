//! Deterministic sensitivity experiment, not a reconstruction of wall time.
//! All times here are simulated microseconds on one virtual clock.
use crate::report::Trial;

const DEADLINE: u64 = 15_000_000;
const DECODER_SLOTS: usize = 16;

#[derive(Clone, Copy)]
struct Scenario {
    encode: u64,
    viewer: u64,
    rtt: u64,
    window: usize,
    stall: bool,
}

#[derive(Debug)]
struct Result {
    painted: usize,
    sender_wait: u64,
    worst_gap: u64,
}

fn simulate(s: Scenario) -> Result {
    // Offer continuous motion at 120 Hz. Skip obsolete ticks when the
    // producer is blocked. No unbounded queue between encoder and sender.
    let mut sent = 0;
    let mut ready = 0;
    let mut link_free = 0;
    let mut display_free = 0;
    let mut ack = vec![0; s.window];
    let mut released = [0; DECODER_SLOTS];
    let mut result = Result {
        painted: 0,
        sender_wait: 0,
        worst_gap: 0,
    };
    for tick in 0..1800u64 {
        let due = tick * 1_000_000 / 120;
        let next = (tick + 1) * 1_000_000 / 120;
        if ready >= next {
            continue;
        }
        let encoded = ready.max(due) + s.encode;
        let send = encoded.max(ack[sent % s.window]);
        if send >= DEADLINE {
            break;
        }
        result.sender_wait += send - encoded;
        // An optional in-order transport stall every 120 pictures.
        let delay = if s.stall && sent % 120 == 119 {
            50_000
        } else {
            0
        };
        link_free = (send + s.rtt / 2).max(link_free) + delay;
        let slot = sent % DECODER_SLOTS;
        let admitted = link_free.max(released[slot]);
        ack[sent % s.window] = admitted + s.rtt - s.rtt / 2;
        let finish = admitted.max(display_free) + s.viewer;
        released[slot] = finish;
        if finish <= DEADLINE {
            result.painted += 1;
            if sent > 0 {
                result.worst_gap = result.worst_gap.max(finish - display_free);
            }
        }
        display_free = finish;
        ready = send;
        sent += 1;
    }
    result
}

fn baseline(t: &Trial) -> Option<Scenario> {
    Some(Scenario {
        encode: t.median_encode_us?.into(),
        viewer: t.median_viewer_work_us?.into(),
        rtt: 6_000,
        window: 2,
        stall: false,
    })
}

pub fn compare(t: &Trial) {
    let Some(base) = baseline(t) else { return };
    let without_copy = Scenario {
        viewer: base
            .viewer
            .saturating_sub(t.median_readback_us.unwrap_or_default().into()),
        ..base
    };
    for (name, case) in [
        ("baseline", base),
        ("no-readback-cost", without_copy),
        ("zero-rtt", Scenario { rtt: 0, ..base }),
        ("wide-window", Scenario { window: 8, ..base }),
        (
            "50ms-stalls",
            Scenario {
                stall: true,
                ..base
            },
        ),
        (
            "high-rtt",
            Scenario {
                rtt: 40_000,
                ..base
            },
        ),
    ] {
        let r = simulate(case);
        println!(
            "  simulated {name:18} fps={:5.1} sender_wait_ms={} max_paint_gap_us={}",
            r.painted as f64 / 15.,
            r.sender_wait / 1000,
            r.worst_gap
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bottleneck_moves_with_cost_and_window() {
        let base = Scenario {
            encode: 4000,
            viewer: 15000,
            rtt: 6000,
            window: 2,
            stall: false,
        };
        let slow = simulate(base);
        assert_eq!(slow.painted, 999);
        assert!(slow.sender_wait > 9_000_000);
        assert_eq!(
            simulate(Scenario { window: 8, ..base }).painted,
            slow.painted
        );
        let fast = Scenario {
            viewer: 3000,
            ..base
        };
        assert_eq!(simulate(fast).painted, 1799);
        let stalled = simulate(Scenario {
            stall: true,
            ..fast
        });
        // Four missed opportunities per stall after accounting for queued work.
        assert_eq!(stalled.painted, 1799 - 14 * 4);
        assert_eq!(stalled.worst_gap, 58_334);
        let network = Scenario { rtt: 40000, ..fast };
        assert!(simulate(network).painted < 800);
        assert!(
            simulate(Scenario {
                window: 8,
                ..network
            })
            .painted
                > 1750
        );
    }
}
