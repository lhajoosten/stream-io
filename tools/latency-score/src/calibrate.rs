use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::Path;

use num_bigint::{BigInt, Sign};
use num_integer::Integer;
use num_traits::Signed;
use serde_json::{Number, Value, json};

use crate::input::{
    self, LEDGER_BYTES, Outcome, Result, SECOND, array, fields, fixed, optional_uint, uint,
};
use crate::score;

const MAX_LOCAL: usize = 128;
const MAX_CAPTURES: usize = 432_000;
const MAX_PROBES: usize = 50_000;
// Each capture contributes five commas and one container, each probe six
// commas and one container; the small allowance covers the enclosing schema.
const MAX_COMMAS: usize = 5 * MAX_CAPTURES + 6 * MAX_PROBES + 100;
const MAX_CONTAINERS: usize = MAX_CAPTURES + MAX_PROBES + 10;
const MANIFEST: [&str; 15] = [
    "host_hz",
    "client_hz",
    "host_origin",
    "client_origin",
    "start",
    "end",
    "drain_ns",
    "cutoff",
    "cadence_ns",
    "max_gap_ns",
    "max_width_ns",
    "b_ns",
    "e_ns",
    "rho_ppb",
    "holdout_every",
];
const ATTESTATIONS: [&str; 3] = ["errors_justified", "rate_justified", "clocks_continuous"];

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Report,
    Audit,
    Cohort,
}

fn number(value: BigInt) -> Value {
    Value::Number(
        value
            .to_string()
            .parse::<Number>()
            .expect("BigInt is a JSON integer"),
    )
}

fn outward(lo: &BigInt, hi: &BigInt, divisor: &BigInt) -> [Value; 2] {
    [number(lo.div_floor(divisor)), number(hi.div_ceil(divisor))]
}

struct Clock {
    unit: BigInt,
    host_tick: BigInt,
    client_tick: BigInt,
    host_origin: u64,
    client_origin: u64,
    start: BigInt,
    end: BigInt,
    cutoff: BigInt,
    drain: BigInt,
    gap: BigInt,
    width: BigInt,
    b: BigInt,
    doubled_b: BigInt,
    e: BigInt,
    rho: Option<u64>,
    holdout_every: u64,
}

impl Clock {
    fn new(manifest: &Value) -> Result<Self> {
        let map = fields(manifest, &MANIFEST, "manifest")?;
        let read = |key| uint(&map[key], key);
        let host_hz = read("host_hz")?;
        let client_hz = read("client_hz")?;
        let host_origin = read("host_origin")?;
        let client_origin = read("client_origin")?;
        let start = read("start")?;
        let end = read("end")?;
        let cutoff = read("cutoff")?;
        let drain = read("drain_ns")?;
        let gap = read("max_gap_ns")?;
        let width = read("max_width_ns")?;
        let b = read("b_ns")?;
        let e = read("e_ns")?;
        let cadence = read("cadence_ns")?;
        let rho = optional_uint(&map["rho_ppb"], "rho_ppb")?;
        let holdout_every = read("holdout_every")?;
        if [host_hz, client_hz, cadence, gap, drain].contains(&0)
            || start >= end
            || holdout_every < 2
            || rho.is_some_and(|rho| rho >= SECOND)
        {
            return Err("invalid calibration limits".into());
        }

        // Common units per ns. The extra 10^9 keeps ppb drift arithmetic exact
        // across independent QPC frequencies and integer-ns limits.
        let unit = BigInt::from(host_hz) * client_hz * SECOND;
        let host_tick = &unit / host_hz * SECOND;
        let client_tick = &unit / client_hz * SECOND;
        Ok(Self {
            start: Self::ticks(start, host_origin, &host_tick)?,
            end: Self::ticks(end, host_origin, &host_tick)?,
            cutoff: Self::ticks(cutoff, client_origin, &client_tick)?,
            drain: &unit * drain,
            gap: &unit * gap,
            width: &unit * width,
            b: &unit * b,
            doubled_b: &unit * b * 2u8,
            e: &unit * e,
            unit,
            host_tick,
            client_tick,
            host_origin,
            client_origin,
            rho,
            holdout_every,
        })
    }

    fn ticks(tick: u64, origin: u64, scale: &BigInt) -> Result<BigInt> {
        let delta = tick
            .checked_sub(origin)
            .ok_or("tick precedes its clock origin")?;
        Ok(scale * delta)
    }

    fn host(&self, tick: u64) -> Result<BigInt> {
        Self::ticks(tick, self.host_origin, &self.host_tick)
    }

    fn client(&self, tick: u64) -> Result<BigInt> {
        Self::ticks(tick, self.client_origin, &self.client_tick)
    }

    fn ns(&self, lo: &BigInt, hi: &BigInt) -> [Value; 2] {
        outward(lo, hi, &self.unit)
    }
}

struct Probe {
    row: usize,
    h1: BigInt,
    c2: BigInt,
    c3: BigInt,
    h4: BigInt,
}

struct Partition {
    anchors: Vec<Probe>,
    holdouts: Vec<Probe>,
    statuses: Vec<&'static str>,
}

type Faults = BTreeSet<&'static str>;

fn partition(rows: &[Value], clock: &Clock, faults: &mut Faults) -> Result<Partition> {
    let mut ids = HashMap::new();
    for row in rows {
        let [id, ..] = fixed::<6>(row)?;
        *ids.entry(uint(id, "probe id")?).or_insert(0) += 1;
    }
    let mut anchors = Vec::new();
    let mut holdouts = Vec::new();
    let mut statuses = Vec::new();
    let mut previous_id = None;
    let mut previous_send: Option<BigInt> = None;
    for (row, value) in rows.iter().enumerate() {
        let [id, status, h1, c2, c3, h4] = fixed(value)?;
        let id = uint(id, "probe id")?;
        let status = match status.as_str() {
            Some("ok") => "ok",
            Some("timeout") => "timeout",
            Some("ambiguous") => "ambiguous",
            Some("invalid") => "invalid",
            _ => return Err("unknown probe status".into()),
        };
        let h1 = optional_uint(h1, "probe tick")?;
        let c2 = optional_uint(c2, "probe tick")?;
        let c3 = optional_uint(c3, "probe tick")?;
        let h4 = optional_uint(h4, "probe tick")?;
        if status == "ok" && [h1, c2, c3, h4].contains(&None) {
            return Err("incomplete probe".into());
        }
        let status = if ids[&id] > 1 {
            "duplicate"
        } else if status == "ok" {
            let probe = Probe {
                row,
                h1: clock.host(h1.expect("complete probe"))?,
                c2: clock.client(c2.expect("complete probe"))?,
                c3: clock.client(c3.expect("complete probe"))?,
                h4: clock.host(h4.expect("complete probe"))?,
            };
            if probe.h1 > probe.h4 || probe.c2 > probe.c3 {
                faults.insert("clock_order");
                "reversed"
            } else {
                if previous_id.is_some_and(|previous| id <= previous) {
                    return Err("out of order probe number".into());
                }
                previous_id = Some(id);
                if previous_send
                    .as_ref()
                    .is_some_and(|previous| &probe.h1 < previous)
                {
                    faults.insert("clock_order");
                }
                previous_send = Some(probe.h1.clone());
                if id.is_multiple_of(clock.holdout_every) {
                    holdouts.push(probe);
                    "holdout"
                } else {
                    anchors.push(probe);
                    "anchor"
                }
            }
        } else {
            status
        };
        statuses.push(status);
    }
    // Preserve input order for equal timestamps so bound provenance is stable.
    anchors.sort_by(|first, second| first.h1.cmp(&second.h1));
    Ok(Partition {
        anchors,
        holdouts,
        statuses,
    })
}

fn ordered(mut events: Vec<(BigInt, bool, BigInt)>) -> bool {
    events.sort_unstable();
    let mut strongest = None;
    for (_, upper, value) in events {
        if upper {
            if strongest.as_ref().is_some_and(|lower| lower > &value) {
                return false;
            }
        } else if strongest.as_ref().is_none_or(|lower| lower < &value) {
            strongest = Some(value);
        }
    }
    true
}

fn consistent(clock: &Clock, anchors: &[Probe], holdouts: &[Probe]) -> bool {
    let probes = || anchors.iter().chain(holdouts);
    // Compare each lower f(h4) >= c3-b with all later uppers f(h1) <= c2+b
    // when host ordering survives the error on both stamps.
    let events = probes()
        .flat_map(|p| {
            [
                (&p.h4 + &clock.doubled_b, false, &p.c3 - &clock.b),
                (p.h1.clone(), true, &p.c2 + &clock.b),
            ]
        })
        .collect();
    if !ordered(events) {
        return false;
    }
    if let Some(rho) = clock.rho {
        // Compare both directions after removing the allowed rate drift.
        for sign in [1i8, -1] {
            let events = probes()
                .flat_map(|p| {
                    [
                        (&p.h4 * sign, false, &p.c3 - &p.h4 - &clock.b),
                        (&p.h1 * sign, true, &p.c2 - &p.h1 + &clock.b),
                    ]
                })
                .map(|(stamp, upper, offset)| {
                    let allowance = (&stamp / SECOND) * rho;
                    (stamp, upper, offset + allowance)
                })
                .collect();
            if !ordered(events) {
                return false;
            }
        }
    }
    true
}

/// Cover a closed interval with (lo,hi] or [lo,hi) spans, including touching spans.
fn covers(
    start: &BigInt,
    end: &BigInt,
    spans: impl Iterator<Item = (BigInt, BigInt)>,
    open_left: bool,
) -> bool {
    let mut spans: Vec<_> = spans.collect();
    spans.sort_unstable();
    let mut through = None;
    for (lo, hi) in spans {
        if hi <= lo || &hi < start {
            continue;
        }
        if let Some(previous) = through {
            if lo > previous {
                return false;
            }
            through = Some(hi.max(previous));
        } else {
            if &lo > start || (&lo == start && open_left) {
                return false;
            }
            through = Some(hi);
        }
        let last = through.as_ref().expect("span covers start");
        if last > end || (last == end && open_left) {
            return true;
        }
    }
    false
}

struct Interval {
    lo: BigInt,
    hi: BigInt,
}

struct Bounds {
    interval: Interval,
    rows: [usize; 2],
    gaps: [BigInt; 2],
    width: BigInt,
    excess_width: bool,
}

enum Lookup {
    Missing(&'static str),
    Bounded(Bounds),
}

impl Lookup {
    fn interval(&self) -> Option<&Interval> {
        match self {
            Self::Bounded(bounds) if !bounds.excess_width => Some(&bounds.interval),
            _ => None,
        }
    }

    fn fault(&self) -> Option<&'static str> {
        match self {
            Self::Missing(reason) => Some(reason),
            Self::Bounded(bounds) if bounds.excess_width => Some("excess_width"),
            Self::Bounded(_) => None,
        }
    }

    fn detail(&self, clock: &Clock) -> Value {
        match self {
            Self::Missing(reason) => json!({"reason": reason}),
            Self::Bounded(bounds) => {
                let mut detail = json!({
                    "offset_ns": clock.ns(&bounds.interval.lo, &bounds.interval.hi),
                    "width_ns": number(bounds.width.div_ceil(&clock.unit)),
                    "rows": bounds.rows,
                    "gaps_ns": bounds.gaps.each_ref().map(|gap| number(gap.div_ceil(&clock.unit))),
                });
                if let Some(fault) = self.fault() {
                    detail["reason"] = json!(fault);
                }
                detail
            }
        }
    }
}

struct Mapping<'a> {
    clock: &'a Clock,
    anchors: &'a [Probe],
}

impl Mapping<'_> {
    fn continuous(&self) -> bool {
        let c = self.clock;
        let end = &c.end + &c.drain;
        let before = self
            .anchors
            .iter()
            .map(|p| (&p.h4 + &c.doubled_b, &p.h1 + &c.gap));
        let after = self
            .anchors
            .iter()
            .map(|p| (&p.h4 - &c.gap, &p.h1 - &c.doubled_b));
        covers(&c.start, &end, before, true)
            && covers(&c.start, &end, after, false)
            && self.anchors.iter().any(|p| {
                p.h1 > &end + &c.doubled_b && p.h4 <= &end + &c.gap && p.c2 >= &c.cutoff + &c.b
            })
    }

    fn at(&self, h: &BigInt) -> Result<Lookup> {
        let c = self.clock;
        let early = h - &c.gap;
        let late = h + &c.gap;
        let first = self.anchors.partition_point(|p| p.h1 < early);
        let stop = self.anchors.partition_point(|p| p.h1 <= late);
        if stop - first > MAX_LOCAL {
            return Err("too many local probes".into());
        }
        let mut lo: Option<(BigInt, usize)> = None;
        let mut hi: Option<(BigInt, usize)> = None;
        let mut before: Option<BigInt> = None;
        let mut after: Option<BigInt> = None;
        for p in &self.anchors[first..stop] {
            if p.h4 > late {
                continue;
            }
            let since = h - &p.h4;
            if since > c.doubled_b {
                if before.as_ref().is_none_or(|previous| &since < previous) {
                    before = Some(since);
                }
                let bound = &p.c3 - h - &c.b;
                if lo.as_ref().is_none_or(|(previous, _)| &bound > previous) {
                    lo = Some((bound, p.row));
                }
            }
            let until = &p.h1 - h;
            if until > c.doubled_b {
                if after.as_ref().is_none_or(|previous| &until < previous) {
                    after = Some(until);
                }
                let bound = &p.c2 - h + &c.b;
                if hi.as_ref().is_none_or(|(previous, _)| &bound < previous) {
                    hi = Some((bound, p.row));
                }
            }
            if let Some(rho) = c.rho {
                let lower = &p.c3 - &p.h4 - &c.b - ((h - &p.h4).abs() / SECOND) * rho;
                let upper = &p.c2 - &p.h1 + &c.b + ((h - &p.h1).abs() / SECOND) * rho;
                if lo.as_ref().is_none_or(|(previous, _)| &lower > previous) {
                    lo = Some((lower, p.row));
                }
                if hi.as_ref().is_none_or(|(previous, _)| &upper < previous) {
                    hi = Some((upper, p.row));
                }
            }
        }

        let (Some(before), Some(after)) = (before, after) else {
            return Ok(Lookup::Missing("anchor_gap"));
        };
        let (lo, lo_row) = lo.expect("earlier anchor provides lower bound");
        let (hi, hi_row) = hi.expect("later anchor provides upper bound");
        if lo > hi {
            return Ok(Lookup::Missing("empty_intersection"));
        }
        let width = &hi - &lo;
        Ok(Lookup::Bounded(Bounds {
            interval: Interval { lo, hi },
            rows: [lo_row, hi_row],
            gaps: [before, after],
            excess_width: width > c.width,
            width,
        }))
    }
}

fn calibration(mapping: &Mapping<'_>, holdouts: &[Probe], faults: &mut Faults) -> Result<Value> {
    let c = mapping.clock;
    if !mapping.continuous() {
        faults.insert("probe_coverage");
    }
    if !consistent(c, mapping.anchors, holdouts) {
        faults.insert("inconsistent_clocks");
    }
    if !holdouts.iter().any(|p| c.start <= p.h1 && p.h1 < c.end) {
        faults.insert("missing_holdout");
    }
    let mut checks = Vec::with_capacity(holdouts.len());
    for p in holdouts {
        let sent = mapping.at(&p.h1)?;
        let received = mapping.at(&p.h4)?;
        let compatible = sent
            .interval()
            .zip(received.interval())
            .is_some_and(|(first, last)| {
                &p.h1 + &first.lo <= &p.c2 + &c.b && &p.h4 + &last.hi >= &p.c3 - &c.b
            });
        if !compatible {
            faults.insert("holdout_failed");
        }
        checks.push(json!({
            "row": p.row, "compatible": compatible,
            "send": sent.detail(c), "receive": received.detail(c),
        }));
    }

    let start = mapping.at(&c.start)?;
    let end = mapping.at(&c.end)?;
    let (mut rate, mut midpoint, mut origin) = (None, None, None);
    if let (Some(first), Some(last)) = (start.interval(), end.interval()) {
        if c.cutoff < &c.end + &last.hi + &c.drain + &c.e {
            faults.insert("short_drain");
        }
        origin = Some(c.ns(&(&c.start + &first.lo), &(&c.start + &first.hi)));
        let elapsed = &c.end - &c.start;
        let change = (&last.lo + &last.hi - &first.lo - &first.hi) * SECOND;
        midpoint = Some(outward(&change, &change, &(&elapsed * 2u8)));
        rate = Some(outward(
            &((&last.lo - &first.hi) * SECOND),
            &((&last.hi - &first.lo) * SECOND),
            &elapsed,
        ));
    } else {
        faults.insert("window_mapping");
    }
    Ok(json!({
        "start": start.detail(c), "end": end.detail(c), "holdouts": checks,
        "apparent_rate_ppb": rate, "apparent_midpoint_ppb": midpoint, "client_start_ns": origin,
    }))
}

fn frame_bounds(
    mapping: &Mapping<'_>,
    frames: &[Value],
    faults: &mut Faults,
    mut audit: Option<&mut Vec<Value>>,
) -> Result<Vec<Value>> {
    let c = mapping.clock;
    let mut last_id = HashMap::new();
    let mut displays = HashSet::new();
    let mut previous = c.start.clone();
    let mut output = Vec::with_capacity(frames.len());
    for row in frames {
        let [epoch, id, tick, outcome, display] = fixed(row)?;
        let epoch = uint(epoch, "epoch")?;
        let id = uint(id, "frame id")?;
        let host = c.host(uint(tick, "host tick")?)?;
        let outcome = Outcome::from_value(outcome)?;
        if last_id.get(&epoch).is_some_and(|&last| id <= last) || host < previous || host >= c.end {
            return Err("invalid capture ledger".into());
        }
        last_id.insert(epoch, id);
        let d = if outcome == Outcome::Matched {
            let stamp = c.client(uint(display, "client tick")?)?;
            if stamp > c.cutoff || !displays.insert(stamp.clone()) {
                return Err("invalid display".into());
            }
            stamp
        } else {
            if !display.is_null() {
                return Err("unexpected display".into());
            }
            c.cutoff.clone()
        };
        let mut frame = json!({"stream_epoch": epoch, "frame_id": id, "outcome": outcome.name()});
        let lookup = mapping.at(&host)?;
        let mut negative_latency = false;
        if let Some(fault) = lookup.fault() {
            faults.insert(fault);
        } else if let Some(interval) = lookup.interval()
            && matches!(outcome, Outcome::Matched | Outcome::Censored)
        {
            let elapsed = d - &host;
            let lo = &elapsed - &interval.hi - &c.e;
            let hi = elapsed - &interval.lo + &c.e;
            if hi.sign() == Sign::Minus {
                negative_latency = true;
                faults.insert("negative_latency");
            } else {
                frame["lower_ns"] = number(lo.max(BigInt::ZERO).div_floor(&c.unit));
                if outcome == Outcome::Matched {
                    frame["upper_ns"] = number(hi.div_ceil(&c.unit));
                }
            }
        }
        if let Some(details) = &mut audit {
            let mut detail = lookup.detail(c);
            if negative_latency {
                detail["reason"] = json!("negative_latency");
            }
            details.push(detail);
        }
        previous = host;
        output.push(frame);
    }
    if !faults.is_empty() {
        // Clock faults invalidate every timed bound while preserving the denominator.
        for frame in &mut output {
            if matches!(frame["outcome"].as_str(), Some("censored" | "matched")) {
                frame["outcome"] = json!("unknown");
                let map = frame.as_object_mut().expect("cohort frame object");
                map.shift_remove("lower_ns");
                map.shift_remove("upper_ns");
            }
        }
    }
    Ok(output)
}

fn check_row_counts(frames: usize, probes: usize) -> Result<()> {
    if frames > MAX_CAPTURES || probes > MAX_PROBES {
        return Err("invalid row count".into());
    }
    Ok(())
}

fn analyze(data: &Value, mode: Mode) -> Result<Value> {
    fields(
        data,
        &["manifest", "evidence", "cohort_size", "frames", "probes"],
        "run",
    )?;
    let frames = array(&data["frames"])?;
    let probes = array(&data["probes"])?;
    check_row_counts(frames.len(), probes.len())?;
    let mut clock = Clock::new(&data["manifest"])?;
    let evidence_fields: Vec<_> = ATTESTATIONS.into_iter().chain(score::EVIDENCE).collect();
    let evidence = fields(&data["evidence"], &evidence_fields, "evidence")?;
    if !evidence.values().all(Value::is_boolean) {
        return Err("invalid evidence".into());
    }
    let mut faults = Faults::new();
    let Partition {
        anchors,
        holdouts,
        statuses,
    } = partition(probes, &clock, &mut faults)?;
    if evidence["clocks_continuous"] == false {
        faults.insert("clock_discontinuity");
    }
    if evidence["errors_justified"] == false {
        faults.insert("unjustified_errors");
    }
    if clock.rho.is_some() && evidence["rate_justified"] == false {
        faults.insert("unjustified_rate");
        clock.rho = None;
    }
    let mapping = Mapping {
        clock: &clock,
        anchors: &anchors,
    };
    let mut report = calibration(&mapping, &holdouts, &mut faults)?;
    let mut counts = BTreeMap::new();
    for &status in &statuses {
        *counts.entry(status).or_insert(0) += 1;
    }
    report["probe_counts"] = json!(counts);
    report["probe_status"] = json!(statuses);
    let mut rtts: Vec<_> = anchors
        .iter()
        .chain(&holdouts)
        .map(|p| (&p.h4 - &p.h1) - (&p.c3 - &p.c2))
        .collect();
    rtts.sort_unstable();
    report["nominal_rtt_p95_ns"] = if rtts.is_empty() {
        Value::Null
    } else {
        let p95 = &rtts[(95 * rtts.len() - 1) / 100];
        json!(clock.ns(p95, p95))
    };

    let mut details = (mode == Mode::Audit).then(Vec::new);
    let output = frame_bounds(&mapping, frames, &mut faults, details.as_mut())?;
    if let Some(details) = details {
        report["frame_mapping"] = json!(details);
    }
    report["faults"] = json!(faults);
    let mut attestations: serde_json::Map<_, _> = score::EVIDENCE
        .into_iter()
        .map(|name| (name.into(), evidence[name].clone()))
        .collect();
    if !faults.is_empty() {
        report["client_start_ns"] = Value::Null;
        attestations["measurement_qualified"] = json!(false);
    }
    let cohort =
        json!({"cohort_size": data["cohort_size"], "evidence": attestations, "frames": output});
    let validated = score::validate(&cohort)?;
    if mode == Mode::Cohort {
        Ok(cohort)
    } else {
        report["score"] = score::report(&validated);
        Ok(report)
    }
}

pub fn run(path: &Path, mode: Mode) -> Result<Value> {
    let raw = input::read_bounded(path, LEDGER_BYTES, true).map_err(|error| error.to_string())?;
    input::check_size(&raw, LEDGER_BYTES, MAX_COMMAS, MAX_CONTAINERS)?;
    analyze(&input::parse(&raw)?, mode)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn row_count_limits_are_inclusive() {
        assert!(check_row_counts(MAX_CAPTURES, MAX_PROBES).is_ok());
        assert!(check_row_counts(MAX_CAPTURES + 1, MAX_PROBES).is_err());
        assert!(check_row_counts(MAX_CAPTURES, MAX_PROBES + 1).is_err());
    }

    #[test]
    fn structural_and_byte_limits_are_inclusive() {
        for (byte, limit) in [
            (b',', MAX_COMMAS),
            (b'[', MAX_CONTAINERS),
            (b' ', LEDGER_BYTES),
        ] {
            let mut raw = vec![byte; limit];
            assert!(input::check_size(&raw, LEDGER_BYTES, MAX_COMMAS, MAX_CONTAINERS).is_ok());
            raw.push(byte);
            assert!(input::check_size(&raw, LEDGER_BYTES, MAX_COMMAS, MAX_CONTAINERS).is_err());
        }
    }
}
