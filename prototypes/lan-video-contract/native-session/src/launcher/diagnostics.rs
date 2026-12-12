//! Strict receipts from synthetic_video/setup.rs and ContinuousPlayback.
//! Ignore unrelated decoder diagnostics without decoding or retaining them.
use super::WATCHDOG;

pub trait Receipt {
    fn line(&mut self, line: &[u8]) -> Option<()>;
    fn complete(&self) -> bool;
}

#[derive(Default)]
pub struct Receiver {
    pub connected: bool,
    pub received: bool,
    failed: bool,
}

impl Receiver {
    pub(super) fn failed_before_connection(&self) -> bool {
        self.failed && !self.connected
    }
}

impl Receipt for Receiver {
    fn line(&mut self, line: &[u8]) -> Option<()> {
        if self.failed || self.received {
            return None;
        }
        match line {
            b"setup test connected" if !self.connected => self.connected = true,
            b"setup test received 600 pictures" if self.connected => self.received = true,
            b"setup test failed or declined" => self.failed = true,
            _ => return None,
        }
        Some(())
    }

    fn complete(&self) -> bool {
        self.received
    }
}

#[derive(Default)]
pub struct Decoder {
    pub windowed: bool,
    pub summary: Option<Summary>,
    placed: bool,
    within_limits: Option<bool>,
    done: bool,
}

impl Decoder {
    pub fn new(windowed: bool) -> Self {
        Self {
            windowed,
            ..Self::default()
        }
    }
}

impl Receipt for Decoder {
    fn line(&mut self, line: &[u8]) -> Option<()> {
        if self.done || line.starts_with(b"window_timing=") {
            return None;
        }
        if let Some(placement) = line.strip_prefix(b"player_mode=") {
            if !self.windowed || self.within_limits.is_some() || self.summary.is_some() {
                return None;
            }
            let mut fields = std::str::from_utf8(placement).ok()?.split(' ');
            match fields.next()? {
                "windowed" => (),
                "fullscreen" if self.placed => (),
                _ => return None,
            }
            for key in ["x=", "y=", "width=", "height="] {
                let value = fields.next()?.strip_prefix(key)?;
                let n = value.parse::<i32>().ok()?;
                if value != n.to_string() || (matches!(key, "width=" | "height=") && n <= 0) {
                    return None;
                }
            }
            if fields.next().is_some() {
                return None;
            }
            self.placed = true;
        } else if let Some(value) = line.strip_prefix(b"received_timing=") {
            if self.windowed != self.placed
                || self.within_limits.is_some()
                || self.summary.is_some()
            {
                return None;
            }
            self.within_limits = Some(match value {
                b"within_limits" => true,
                b"outside_limits" => false,
                _ => return None,
            });
        } else if line.starts_with(b"continuous_summary") {
            if self.summary.is_some() {
                return None;
            }
            self.summary = Some(Summary::parse(line, self.within_limits)?);
        } else if line.starts_with(b"status=") {
            let expected: &[u8] = if self.windowed {
                b"status=received_window_complete frames=600"
            } else {
                b"status=received_complete frames=600"
            };
            if line != expected || self.summary.is_none() || self.within_limits.is_none() {
                return None;
            }
            self.done = true;
        }
        Some(())
    }

    fn complete(&self) -> bool {
        self.done
    }
}

pub struct Summary {
    pub elapsed: i64,
    pub verified: i64,
    pub blits: i64,
    pub drops: i64,
    pub stalls: i64,
    pub within: bool,
}

impl Summary {
    // Match continuous_contract.hpp. Use signed differences for interval
    // checks and bound all numbers before doing any arithmetic.
    fn parse(line: &[u8], timing: Option<bool>) -> Option<Self> {
        const SECOND: i64 = 10_000_000;
        const MAX: i64 = WATCHDOG.as_secs() as i64 * SECOND;
        const STALL: i64 = SECOND / 10;
        const SLACK: i64 = SECOND / 10;
        let pts = |index: i64| index * SECOND / 60;

        let mut fields = std::str::from_utf8(line)
            .ok()?
            .strip_prefix("continuous_summary ")?
            .split(' ');
        let mut number = |name, max| {
            let s = fields.next()?.strip_prefix(name)?.strip_prefix('=')?;
            let n = s.parse::<i64>().ok()?;
            (n >= 0 && n <= max && s == n.to_string()).then_some(n)
        };
        let elapsed = number("elapsed_100ns", MAX)?;
        let submitted = number("submitted", 600)?;
        let unsubmitted = number("unsubmitted", 600)?;
        let verified = number("verified", submitted)?;
        let early = number("pre_eos_verified", verified)?;
        let drain = number("drain_verified", verified)?;
        let blits = number("distinct_gdi_blits", verified)?;
        let early_blits = number("pre_eos_blits", early)?;
        let drain_blits = number("drain_blits", drain)?;
        let pending = number("pending", submitted)?;
        let peak = number("peak_pending", submitted.min(60))?;
        let drops = number("drops", submitted)?;
        let late = number("late_inputs", submitted)?;
        let missed = number("missed_blit_deadlines", blits)?;
        let outliers = number("cadence_outliers", (blits - 1).max(0))?;
        let stalls = number("stalls", blits + 1)?;
        let longest = number("max_gap_100ns", elapsed)?;
        let since = number("since_last_blit_100ns", elapsed)?;

        // Verification precedes synchronous paint. A failed paint ends
        // playback. All drain frames were pending at the last submission.
        if fields.next().is_some()
            || submitted + unsubmitted != 600
            || early + drain != verified
            || early_blits + drain_blits != blits
            || verified > blits + 1
            || (drain > 0 && (submitted != 600 || early != early_blits))
            || pending != submitted - verified
            || drops != submitted - blits
            || (submitted > 0 && peak == 0)
            || peak < pending + drain.max(verified - blits)
            || peak > 7 + missed + drops
        {
            return None;
        }

        // Include the unfinished tail only on interruption. Only actual
        // paints can miss deadlines, and only the first lacks a cadence gap.
        let last = elapsed - since;
        let tail = if blits < 600 { since } else { 0 };
        let paint_stalls = stalls - i64::from(tail > STALL);
        let last_due = pts((blits - 1).max(0));
        if longest < tail
            || longest > last.max(tail)
            || last > blits * longest
            || (longest > STALL) != (stalls > 0)
            || !(0..=blits).contains(&paint_stalls)
            || paint_stalls * (STALL + 1) > last
            || paint_stalls > outliers + 1
            || elapsed < pts((submitted - 1).max(0))
            || elapsed < pts(late)
            || last < last_due
            || (missed == 0 && last > last_due + SLACK)
            || (missed > 0 && last <= pts(missed - 1) + SLACK)
        {
            return None;
        }

        let within = late == 0 && missed == 0 && stalls == 0 && outliers * 20 <= 599;
        if let Some(claim) = timing
            && (blits != 600 || early_blits == 0 || claim != within)
        {
            return None;
        }
        Some(Self {
            elapsed,
            verified,
            blits,
            drops,
            stalls,
            within,
        })
    }
}
