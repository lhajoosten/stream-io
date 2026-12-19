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

impl Decoder {
    fn status(&mut self, line: &[u8]) -> Option<()> {
        let expected: &[u8] = if self.windowed {
            b"status=received_window_complete frames=600"
        } else {
            b"status=received_complete frames=600"
        };
        if line != expected || self.summary.is_none() || self.within_limits.is_none() {
            return None;
        }
        self.done = true;
        Some(())
    }

    fn timing(&mut self, value: &[u8]) -> Option<()> {
        if self.windowed != self.placed || self.within_limits.is_some() || self.summary.is_some() {
            return None;
        }
        self.within_limits = Some(match value {
            b"within_limits" => true,
            b"outside_limits" => false,
            _ => return None,
        });
        Some(())
    }

    fn placement(&mut self, placement: &[u8]) -> Option<()> {
        if !self.windowed || self.within_limits.is_some() || self.summary.is_some() {
            return None;
        }
        let mut fields = std::str::from_utf8(placement).ok()?.split(' ');
        match fields.next()? {
            "windowed" => (),
            "fullscreen" if self.placed => (),
            _ => return None,
        }
        placement_fields(&mut fields)?;
        self.placed = true;
        Some(())
    }
}

fn placement_fields<'a>(fields: &mut impl Iterator<Item = &'a str>) -> Option<()> {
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
    Some(())
}

impl Receipt for Decoder {
    fn line(&mut self, line: &[u8]) -> Option<()> {
        if self.done || line.starts_with(b"window_timing=") {
            return None;
        }
        if let Some(placement) = line.strip_prefix(b"player_mode=") {
            self.placement(placement)?;
        } else if let Some(value) = line.strip_prefix(b"received_timing=") {
            self.timing(value)?;
        } else if line.starts_with(b"continuous_summary") {
            if self.summary.is_some() {
                return None;
            }
            self.summary = Some(Summary::parse(line, self.within_limits)?);
        } else if line.starts_with(b"status=") {
            self.status(line)?;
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

const SECOND: i64 = 10_000_000;
const MAX: i64 = WATCHDOG.as_secs() as i64 * SECOND;
const STALL: i64 = SECOND / 10;
const SLACK: i64 = SECOND / 10;

#[derive(Default)]
struct Measurements {
    elapsed: i64,
    submitted: i64,
    unsubmitted: i64,
    verified: i64,
    early: i64,
    drain: i64,
    blits: i64,
    early_blits: i64,
    drain_blits: i64,
    pending: i64,
    peak: i64,
    drops: i64,
    late: i64,
    missed: i64,
    outliers: i64,
    stalls: i64,
    longest: i64,
    since: i64,
}

impl Measurements {
    fn read(fields: &mut std::str::Split<'_, char>) -> Option<Self> {
        let mut number = |name: &str, max: i64| {
            let s = fields.next()?.strip_prefix(name)?.strip_prefix('=')?;
            let n = s.parse::<i64>().ok()?;
            (n >= 0 && n <= max && s == n.to_string()).then_some(n)
        };
        let mut m = Measurements::default();
        m.read_submission(&mut number)?;
        m.read_painting(&mut number)?;
        m.read_timing(&mut number)?;
        Some(m)
    }

    fn read_submission(&mut self, number: &mut impl FnMut(&str, i64) -> Option<i64>) -> Option<()> {
        self.elapsed = number("elapsed_100ns", MAX)?;
        self.submitted = number("submitted", 600)?;
        self.unsubmitted = number("unsubmitted", 600)?;
        self.verified = number("verified", self.submitted)?;
        self.early = number("pre_eos_verified", self.verified)?;
        self.drain = number("drain_verified", self.verified)?;
        Some(())
    }
    fn read_painting(&mut self, number: &mut impl FnMut(&str, i64) -> Option<i64>) -> Option<()> {
        self.blits = number("distinct_gdi_blits", self.verified)?;
        self.early_blits = number("pre_eos_blits", self.early)?;
        self.drain_blits = number("drain_blits", self.drain)?;
        self.pending = number("pending", self.submitted)?;
        self.peak = number("peak_pending", self.submitted.min(60))?;
        self.drops = number("drops", self.submitted)?;
        Some(())
    }
    fn read_timing(&mut self, number: &mut impl FnMut(&str, i64) -> Option<i64>) -> Option<()> {
        self.late = number("late_inputs", self.submitted)?;
        self.missed = number("missed_blit_deadlines", self.blits)?;
        self.outliers = number("cadence_outliers", (self.blits - 1).max(0))?;
        self.stalls = number("stalls", self.blits + 1)?;
        self.longest = number("max_gap_100ns", self.elapsed)?;
        self.since = number("since_last_blit_100ns", self.elapsed)?;
        Some(())
    }
    fn validate_claim(&self, timing: Option<bool>) -> Option<bool> {
        let within =
            self.late == 0 && self.missed == 0 && self.stalls == 0 && self.outliers * 20 <= 599;
        if let Some(claim) = timing
            && (self.blits != 600 || self.early_blits == 0 || claim != within)
        {
            return None;
        }
        Some(within)
    }

    fn validate_counts(&self) -> Option<()> {
        if self.submitted + self.unsubmitted != 600
            || self.early + self.drain != self.verified
            || self.early_blits + self.drain_blits != self.blits
            || self.verified > self.blits + 1
            || (self.drain > 0 && (self.submitted != 600 || self.early != self.early_blits))
        {
            return None;
        }
        self.validate_queue()
    }

    fn validate_queue(&self) -> Option<()> {
        if self.pending != self.submitted - self.verified
            || self.drops != self.submitted - self.blits
            || (self.submitted > 0 && self.peak == 0)
            || self.peak < self.pending + self.drain.max(self.verified - self.blits)
            || self.peak > 7 + self.missed + self.drops
        {
            return None;
        }
        Some(())
    }

    fn validate_timing(&self) -> Option<()> {
        // Include the unfinished tail only on interruption. Only actual
        // paints can miss deadlines, and only the first lacks a cadence gap.
        let pts = |index: i64| index * SECOND / 60;
        let last = self.elapsed - self.since;
        let tail = if self.blits < 600 { self.since } else { 0 };
        let paint_stalls = self.stalls - i64::from(tail > STALL);
        let last_due = pts((self.blits - 1).max(0));
        if self.longest < tail
            || self.longest > last.max(tail)
            || last > self.blits * self.longest
            || (self.longest > STALL) != (self.stalls > 0)
            || !(0..=self.blits).contains(&paint_stalls)
            || paint_stalls * (STALL + 1) > last
            || paint_stalls > self.outliers + 1
        {
            return None;
        }
        self.validate_deadlines(last, last_due)
    }

    fn validate_deadlines(&self, last: i64, last_due: i64) -> Option<()> {
        let pts = |index: i64| index * SECOND / 60;
        if self.elapsed < pts((self.submitted - 1).max(0))
            || self.elapsed < pts(self.late)
            || last < last_due
            || (self.missed == 0 && last > last_due + SLACK)
            || (self.missed > 0 && last <= pts(self.missed - 1) + SLACK)
        {
            return None;
        }
        Some(())
    }
}

impl Summary {
    // Match continuous_contract.hpp. Use signed differences for interval
    // checks and bound all numbers before doing any arithmetic.
    fn parse(line: &[u8], timing: Option<bool>) -> Option<Self> {
        let mut fields = std::str::from_utf8(line)
            .ok()?
            .strip_prefix("continuous_summary ")?
            .split(' ');
        let m = Measurements::read(&mut fields)?;
        if fields.next().is_some() {
            return None;
        }
        m.validate_counts()?;
        m.validate_timing()?;
        let within = m.validate_claim(timing)?;
        let Measurements {
            elapsed,
            verified,
            blits,
            drops,
            stalls,
            ..
        } = m;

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
