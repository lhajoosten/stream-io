use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use serde_json::{Value, json};

use crate::delivery::{self, Window};
use crate::input::{
    self, LEDGER_BYTES, Outcome, Result, SECOND, array, fields, optional_uint, uint_row,
};

const FPS: u64 = 120;
const MAX_GAP: u64 = 50_000_000;
const MAX_DEVIATION_SCALED: u128 = 2_000_000 * FPS as u128;

type Identity = (u64, u64);

fn profile_fields(data: &Value, bitrate: u16) -> Result<(bool, bool)> {
    let names = ["width", "height", "fps", "output_hz", "bitrate_mbps"];
    let expected = [2560, 1440, FPS, FPS, u64::from(bitrate)];
    let values = names
        .into_iter()
        .map(|name| optional_uint(&data[name], name))
        .collect::<Result<Vec<_>>>()?;
    let mismatch = values
        .iter()
        .zip(expected)
        .any(|(actual, expected)| actual.is_some_and(|v| v != expected));
    Ok((mismatch, values.iter().any(Option::is_none)))
}

pub(crate) fn profile(data: &Value, bitrate: u16) -> Result<&'static str> {
    fields(
        data,
        &[
            "width",
            "height",
            "fps",
            "output_hz",
            "bitrate_mbps",
            "fallback",
        ],
        "profile",
    )?;
    let (mismatch, missing) = profile_fields(data, bitrate)?;
    let fallback = if data["fallback"].is_null() {
        None
    } else {
        Some(data["fallback"].as_bool().ok_or("invalid fallback")?)
    };
    Ok(match (mismatch, missing, fallback) {
        (true, _, _) | (_, _, Some(true)) => "fail",
        (false, false, Some(false)) => "pass",
        _ => "unverified",
    })
}

pub(crate) fn motion(data: &Value) -> Result<&'static str> {
    fields(data, &["continuous", "unplanned_interruptions"], "motion")?;
    let continuous = data["continuous"]
        .as_bool()
        .ok_or("invalid motion attestation")?;
    let interruptions = optional_uint(&data["unplanned_interruptions"], "unplanned_interruptions")?;
    Ok(match (continuous, interruptions) {
        (_, Some(count)) if count > 0 => "fail",
        (true, Some(0)) => "pass",
        _ => "unverified",
    })
}

fn displays(window: &Window<'_>) -> BTreeMap<Identity, (u64, bool)> {
    window
        .rows
        .iter()
        .filter_map(|row| row.display.map(|time| (row.identity, (time, true))))
        .chain(window.other.iter().map(|&(id, time)| (id, (time, false))))
        .collect()
}

struct Credits<'a> {
    available: &'a BTreeMap<Identity, (u64, bool)>,
    seen: BTreeSet<Identity>,
    previous: Option<u64>,
    cohort: usize,
    possible: Option<[u64; 2]>,
}

impl Credits<'_> {
    fn add(&mut self, slot: &Value) -> Result<()> {
        let [epoch, id] = uint_row(slot)?;
        let identity = (epoch, id);
        let &(time, cohort) = self
            .available
            .get(&identity)
            .ok_or("unknown display identity")?;
        if !self.seen.insert(identity) || self.previous.is_some_and(|earlier| time <= earlier) {
            return Err("duplicate or unordered schedule credit".into());
        }
        if self
            .possible
            .is_some_and(|[start, end]| time < start || time >= end)
        {
            return Err("schedule credit outside possible client windows".into());
        }
        self.previous = Some(time);
        self.cohort += usize::from(cohort);
        Ok(())
    }
}

fn count_slots(slots: &[Value], window: &Window<'_>) -> Result<usize> {
    let available = displays(window);
    let possible = window
        .bounds
        .map(|[lo, hi]| [lo, hi + window.seconds * SECOND]);
    let mut credits = Credits {
        available: &available,
        seen: BTreeSet::new(),
        previous: None,
        cohort: 0,
        possible,
    };
    let mut missed = 0;
    for slot in slots {
        if slot.is_null() {
            missed += 1;
        } else {
            credits.add(slot)?;
        }
    }
    if !credits.seen.is_empty() && credits.cohort == 0 {
        return Err("schedule credits lack host cohort evidence".into());
    }
    Ok(missed)
}

pub(crate) fn slot_counts(data: &Value, window: &Window<'_>) -> Result<Option<(usize, usize)>> {
    fields(data, &["qualified", "slots"], "schedule")?;
    let qualified = data["qualified"]
        .as_bool()
        .ok_or("invalid schedule qualification")?;
    if data["slots"].is_null() {
        return Ok(None);
    }
    let slots = array(&data["slots"])?;
    if slots.len() != (window.seconds * FPS) as usize {
        return Err("invalid opportunity count".into());
    }
    let missed = count_slots(slots, window)?;
    Ok(qualified.then_some((missed, slots.len())))
}

fn disposition(pass: bool) -> &'static str {
    if pass { "pass" } else { "fail" }
}

fn stable_times(window: &Window<'_>, [lo, hi]: [u64; 2]) -> Option<Vec<u64>> {
    let duration = window.seconds * SECOND;
    let mut times: Vec<_> = displays(window).values().map(|&(time, _)| time).collect();
    times.sort_unstable();
    if times
        .iter()
        .any(|&t| (lo..hi).contains(&t) || (lo + duration..hi + duration).contains(&t))
    {
        return None;
    }
    Some(
        times
            .into_iter()
            .filter(|&t| t >= hi && t < lo + duration)
            .collect(),
    )
}

fn longest(times: &[u64], start: u64, duration: u64) -> u64 {
    std::iter::once(start)
        .chain(times.iter().copied())
        .zip(
            times
                .iter()
                .copied()
                .chain(std::iter::once(start + duration)),
        )
        .map(|(a, b)| b - a)
        .max()
        .unwrap_or(duration)
}

pub(crate) fn gap_disposition(
    times: &[u64],
    [lo, hi]: [u64; 2],
    duration: u64,
) -> (&'static str, u64, u64) {
    let worst = longest(times, lo, duration).max(longest(times, hi, duration));
    let best = if let (Some(first), Some(last)) = (times.first(), times.last()) {
        // Equalize the two edge gaps; evaluate both integers around the midpoint.
        let center = (i128::from(*first) + i128::from(*last) - i128::from(duration)).div_euclid(2);
        let start = center.clamp(i128::from(lo), i128::from(hi)) as u64;
        longest(times, start, duration).min(longest(
            times,
            start.saturating_add(1).min(hi),
            duration,
        ))
    } else {
        duration
    };
    let verdict = if worst <= MAX_GAP {
        "pass"
    } else if best > MAX_GAP {
        "fail"
    } else {
        "unverified"
    };
    (verdict, best, worst)
}

fn timing(window: &Window<'_>, bounds: [u64; 2]) -> Option<Value> {
    let times = stable_times(window, bounds)?;
    Some(timing_times(&times, bounds, window.seconds))
}

pub(crate) fn timing_times(times: &[u64], bounds: [u64; 2], seconds: u64) -> Value {
    let mut deviations: Vec<u128> = times
        .windows(2)
        .map(|pair| (u128::from(pair[1] - pair[0]) * u128::from(FPS)).abs_diff(u128::from(SECOND)))
        .collect();
    deviations.sort_unstable();
    let p99 =
        (!deviations.is_empty()).then(|| deviations[(99 * deviations.len()).div_ceil(100) - 1]);
    let (gap, best, worst) = gap_disposition(times, bounds, seconds * SECOND);
    json!({
        "unique": times.len(), "longest_gap_min_ns": best, "longest_gap_max_ns": worst,
        "p99_deviation_ns_times_120": p99,
        "cadence": disposition(times.len() as u128 * 10 >= u128::from(seconds) * 1195),
        "pacing": p99.map(|value| disposition(value <= MAX_DEVIATION_SCALED)).unwrap_or("unverified"),
        "motion_gap": gap,
    })
}

pub(crate) fn report(data: &Value, bitrate: u16) -> Result<Value> {
    fields(
        data,
        &["profile", "delivery", "schedule", "motion"],
        "1440p120 delivery",
    )?;
    report_validated(data, bitrate)
}

pub(crate) fn report_segmented(data: &Value, bitrate: u16) -> Result<Value> {
    fields(
        data,
        &["profile", "delivery", "schedule", "motion", "segments"],
        "segmented delivery",
    )?;
    report_validated(data, bitrate)
}

fn report_validated(data: &Value, bitrate: u16) -> Result<Value> {
    let profile = profile(&data["profile"], bitrate)?;
    let motion = motion(&data["motion"])?;
    let window = delivery::validate(&data["delivery"])?;
    let slots = slot_counts(&data["schedule"], &window)?;
    let (continuity, complete) = delivery::evidence_status(&window);
    let ready = profile == "pass"
        && motion == "pass"
        && complete
        && !window.rows.is_empty()
        && window
            .rows
            .iter()
            .all(|row| row.outcome != Outcome::Censored);
    let timing = if ready {
        window.bounds.and_then(|bounds| timing(&window, bounds))
    } else {
        None
    };
    let missed = if timing.is_some() {
        slots.map(|(missed, total)| {
            json!({"missed": missed, "scheduled": total,
            "disposition": disposition((missed as u128) * 1000 <= total as u128)})
        })
    } else {
        None
    };
    Ok(json!({
        "scope": "Conditional delivery and cadence for one supplied motion window; not overall qualification.",
        "selected_bitrate_mbps": bitrate, "profile_disposition": profile,
        "continuity": continuity, "motion_continuity": motion, "timing": timing, "scheduled_opportunities": missed,
        "limits": {"min_unique_fps_tenths": 1195, "max_missed_per_thousand": 1,
            "p99_deviation_ns": 2_000_000, "max_gap_ns": MAX_GAP},
    }))
}

pub fn run(path: &Path, bitrate: u16) -> Result<Value> {
    let raw = input::read_bounded(path, LEDGER_BYTES, false).map_err(|error| error.to_string())?;
    if raw.len() > LEDGER_BYTES {
        return Err("delivery file too large".into());
    }
    report(&input::parse(&raw)?, bitrate)
}
