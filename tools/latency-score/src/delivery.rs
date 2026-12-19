use std::collections::{BTreeMap, HashMap};
use std::path::Path;

use serde_json::{Value, json};

use crate::input::{
    self, LEDGER_BYTES, Outcome, Result, SECOND, array, fields, optional_uint, uint, uint_row,
};

pub const MAX_GAP_NS: u64 = 100_000_000;
pub const MIN_FPS_TENTHS: u64 = 588;
pub const MAX_DROP_PERCENT: u64 = 1;
pub const STAGES: [&str; 7] = [
    "encoded",
    "decoded",
    "coalesced",
    "duplicate_arrivals",
    "reordered_arrivals",
    "reordered_displays",
    "repeated_displays",
];
const COUNTERS: [&str; 6] = [
    "captured",
    "first_displays",
    "trace_losses",
    "observed_ns",
    "reconnects",
    "process_restarts",
];
const ATTESTATIONS: [&str; 2] = ["manifest_approved", "measurement_qualified"];

type Bins = BTreeMap<&'static str, Option<Vec<u64>>>;
type Identity = (u64, u64);

pub struct Window<'a> {
    pub seconds: u64,
    pub bounds: Option<[u64; 2]>,
    pub evidence: &'a Value,
    pub rows: Vec<DeliveryFrame>,
    pub other: Vec<(Identity, u64)>,
    bins: Bins,
    displays: Vec<u64>,
}

pub struct DeliveryFrame {
    pub identity: Identity,
    pub second: u64,
    pub outcome: Outcome,
    pub display: Option<u64>,
}

fn check_capture_order(identities: &BTreeMap<Identity, Option<u64>>) -> Result<()> {
    // Within each epoch the fixed window selects one contiguous interval of IDs.
    let mut previous_epoch = None;
    let mut previous_second = None;
    let mut past_window = false;
    for (&(epoch, _), &second) in identities {
        if previous_epoch != Some(epoch) {
            previous_epoch = Some(epoch);
            previous_second = None;
            past_window = false;
        }
        match second {
            None => past_window = previous_second.is_some(),
            Some(_) if past_window || second < previous_second => {
                return Err("inconsistent capture order".into());
            }
            Some(_) => previous_second = second,
        }
    }
    Ok(())
}

fn check_display_order(
    displays: &BTreeMap<u64, Identity>,
    identities: &BTreeMap<Identity, Option<u64>>,
    reported: Option<&[u64]>,
) -> Result<()> {
    let Some(reported) = reported else {
        return Ok(());
    };
    let mut highest = HashMap::new();
    let mut counts = vec![0; reported.len()];
    for &identity in displays.values() {
        let (epoch, id) = identity;
        if highest.get(&epoch).is_none_or(|&previous| id > previous) {
            highest.insert(epoch, id);
        } else if let Some(second) = identities[&identity] {
            // Outside images affect order, but only host captures own bins.
            counts[second as usize] += 1;
        }
    }
    if counts != reported {
        return Err("unreconciled display order".into());
    }
    Ok(())
}

fn check_stages(bins: &Bins, seconds: usize) -> Result<()> {
    let captured = bins["captured"].as_deref().expect("captured bins");
    let matched = bins["matched"].as_deref().expect("matched bins");
    let encoded = bins["encoded"].as_deref().unwrap_or(captured);
    for second in 0..seconds {
        let counts = ["captured", "encoded", "decoded", "matched"]
            .into_iter()
            .filter_map(|stage| bins[stage].as_ref().map(|series| series[second]));
        if !counts.is_sorted_by(|earlier, later| earlier >= later) {
            return Err("inconsistent stage counts".into());
        }
        if bins["reordered_arrivals"]
            .as_ref()
            .is_some_and(|series| series[second] > encoded[second])
        {
            return Err("invalid arrival reordering count".into());
        }
        for (stage, parents) in [
            ("coalesced", captured),
            ("duplicate_arrivals", encoded),
            ("repeated_displays", matched),
        ] {
            if bins[stage]
                .as_ref()
                .is_some_and(|series| series[second] != 0)
                && parents[second] == 0
            {
                return Err("stage events without originating images".into());
            }
        }
    }
    Ok(())
}

fn validate_evidence(evidence: &Value) -> Result<&Value> {
    let evidence_fields: Vec<_> = ATTESTATIONS.into_iter().chain(COUNTERS).collect();
    fields(evidence, &evidence_fields, "evidence")?;
    for name in ATTESTATIONS {
        if !evidence[name].is_boolean() {
            return Err("invalid attestation".into());
        }
    }
    for name in COUNTERS {
        optional_uint(&evidence[name], name)?;
    }

    Ok(evidence)
}

fn validate_stage_bins(stage_bins: &Value, seconds_count: usize) -> Result<Bins> {
    let stage_bins = fields(stage_bins, &STAGES, "stage_bins")?;
    let mut bins = Bins::new();
    for stage in STAGES {
        let counts = &stage_bins[stage];
        let counts = if counts.is_null() {
            None
        } else {
            let series = array(counts)?;
            if series.len() != seconds_count {
                return Err("invalid row length".into());
            }
            Some(
                series
                    .iter()
                    .map(|count| uint(count, "row value"))
                    .collect::<Result<_>>()?,
            )
        };
        bins.insert(stage, counts);
    }

    Ok(bins)
}

struct DeliveryRows {
    frames: Vec<DeliveryFrame>,
    other: Vec<(Identity, u64)>,
    displays: BTreeMap<u64, Identity>,
    identities: BTreeMap<Identity, Option<u64>>,
}

fn parse_delivery_row(row: &Value, outcome: Outcome) -> Result<(Identity, u64, Option<u64>)> {
    if outcome == Outcome::Matched {
        let [epoch, id, second, display] = uint_row(row)?;
        Ok(((epoch, id), second, Some(display)))
    } else {
        let [epoch, id, second] = uint_row(row)?;
        Ok(((epoch, id), second, None))
    }
}

fn validate_other_displays(
    rows: &Value,
    identities: &mut BTreeMap<Identity, Option<u64>>,
    displays: &mut BTreeMap<u64, Identity>,
    other: &mut Vec<(Identity, u64)>,
) -> Result<()> {
    for row in array(rows)? {
        let [epoch, id, display] = uint_row(row)?;
        let identity = (epoch, id);
        if identities.insert(identity, None).is_some() {
            return Err("duplicate identity".into());
        }
        if displays.insert(display, identity).is_some() {
            return Err("simultaneous displays on single output".into());
        }
        other.push((identity, display));
    }
    Ok(())
}

fn validate_rows(data: &Value, seconds: u64, bins: &mut Bins) -> Result<DeliveryRows> {
    let seconds_count = seconds as usize;
    let mut captured = vec![0; seconds_count];
    let mut frames = Vec::new();
    let mut other = Vec::new();
    let mut displays = BTreeMap::new();
    let mut identities = BTreeMap::new();
    for outcome in Outcome::ALL {
        let mut counts = vec![0; seconds_count];
        for row in array(&data[outcome.name()])? {
            let (identity, second, display) = parse_delivery_row(row, outcome)?;
            if second >= seconds {
                return Err("capture outside cohort".into());
            }
            if identities.insert(identity, Some(second)).is_some() {
                return Err("duplicate identity".into());
            }
            if let Some(display) = display
                && displays.insert(display, identity).is_some()
            {
                return Err("simultaneous displays on single output".into());
            }
            captured[second as usize] += 1;
            counts[second as usize] += 1;
            frames.push(DeliveryFrame {
                identity,
                second,
                display,
                outcome,
            });
        }
        bins.insert(outcome.name(), Some(counts));
    }
    validate_other_displays(
        &data["other_first_displays"],
        &mut identities,
        &mut displays,
        &mut other,
    )?;
    bins.insert("captured", Some(captured));

    Ok(DeliveryRows {
        frames,
        other,
        displays,
        identities,
    })
}

fn validate_bounds(value: &Value, seconds: u64) -> Result<Option<[u64; 2]>> {
    let mut bounds = None;
    if !value.is_null() {
        let [lo, hi] = uint_row(value)?;
        if lo > hi || hi.checked_add(seconds * SECOND).is_none() {
            return Err("invalid window bounds".into());
        }
        bounds = Some([lo, hi]);
    }

    Ok(bounds)
}

fn check_evidence_counts(evidence: &Value, captured: usize, first_displays: usize) -> Result<()> {
    for (name, count) in [("captured", captured), ("first_displays", first_displays)] {
        if evidence[name]
            .as_u64()
            .is_some_and(|expected| expected != count as u64)
        {
            return Err("unreconciled count".into());
        }
    }
    Ok(())
}

pub fn validate(data: &Value) -> Result<Window<'_>> {
    fields(
        data,
        &[
            "duration_s",
            "client_start_ns",
            "evidence",
            "stage_bins",
            "other_first_displays",
            "matched",
            "dropped",
            "censored",
            "unknown",
        ],
        "delivery",
    )?;
    let seconds = uint(&data["duration_s"], "duration_s")?;
    if !matches!(seconds, 120 | 3600) {
        return Err("unsupported duration".into());
    }
    let bounds = validate_bounds(&data["client_start_ns"], seconds)?;

    let evidence = validate_evidence(&data["evidence"])?;

    let seconds_count = seconds as usize;
    let mut bins = validate_stage_bins(&data["stage_bins"], seconds_count)?;

    let rows = validate_rows(data, seconds, &mut bins)?;
    let DeliveryRows {
        frames,
        other,
        displays,
        identities,
    } = rows;

    check_capture_order(&identities)?;
    check_display_order(
        &displays,
        &identities,
        bins["reordered_displays"].as_deref(),
    )?;
    check_evidence_counts(evidence, frames.len(), displays.len())?;
    check_stages(&bins, seconds_count)?;
    Ok(Window {
        seconds,
        bounds,
        evidence,
        rows: frames,
        other,
        bins,
        displays: displays.into_keys().collect(),
    })
}

/// Test coverage of the possible start interval by ordered inclusive ranges.
fn across_starts(
    lo: i128,
    hi: i128,
    ranges: impl Iterator<Item = (i128, i128)>,
    inside: &'static str,
    outside: &'static str,
) -> &'static str {
    let mut covered = lo - 1;
    for (start, end) in ranges {
        if start > hi {
            break;
        }
        if start > end || end < lo {
            continue;
        }
        if start > covered + 1 {
            return "unverified";
        }
        covered = covered.max(end);
        if covered >= hi {
            return inside;
        }
    }
    if covered < lo { outside } else { "unverified" }
}

fn gaps(start: u64, end: u64, displays: &[u64]) -> impl Iterator<Item = (u64, u64)> {
    std::iter::once(start)
        .chain(displays.iter().copied())
        .zip(displays.iter().copied().chain(std::iter::once(end)))
}

fn display_metrics(
    seconds: u64,
    [lo, hi]: [u64; 2],
    displays: &[u64],
) -> (Value, &'static str, &'static str) {
    let duration = seconds * SECOND;
    let start = u64::midpoint(lo, hi);
    let times = &displays[displays.partition_point(|&time| time < lo)
        ..displays.partition_point(|&time| time < hi + duration)];
    let nominal = &times[times.partition_point(|&time| time < start)
        ..times.partition_point(|&time| time < start + duration)];
    let mut bins = vec![0; seconds as usize];
    for &time in nominal {
        bins[((time - start) / SECOND) as usize] += 1;
    }
    let nominal_gaps: Vec<_> = gaps(start, start + duration, nominal)
        .map(|(a, b)| b - a)
        .collect();

    // N displays fit [s,s+D) iff last-D < s <= first.
    let required = (seconds * MIN_FPS_TENTHS / 10) as usize;
    let passing = times
        .iter()
        .zip(times.iter().skip(required - 1))
        .map(|(&first, &last)| {
            (
                i128::from(last) - i128::from(duration) + 1,
                i128::from(first),
            )
        });
    let cadence = across_starts(lo.into(), hi.into(), passing, "pass", "fail");

    // A gap longer than G overlaps [s,s+D] by >G iff a+G-D < s < b-G.
    let failing = gaps(lo, hi + duration, times)
        .filter(|&(a, b)| b - a > MAX_GAP_NS)
        .map(|(a, b)| {
            (
                i128::from(a) + i128::from(MAX_GAP_NS) - i128::from(duration) + 1,
                i128::from(b) - i128::from(MAX_GAP_NS) - 1,
            )
        });
    let stall = across_starts(lo.into(), hi.into(), failing, "fail", "pass");
    let metrics = json!({
        "start_ns": start,
        "unique": nominal.len(),
        "unique_per_second": nominal.len() as f64 / seconds as f64,
        "unique_bins": bins,
        "gaps_including_edges_ns": nominal_gaps,
        "longest_gap_ns": nominal_gaps.iter().max(),
    });
    (metrics, cadence, stall)
}

/// Reuse the same completeness gate for conditional delivery calculations.
pub fn evidence_status(window: &Window<'_>) -> (&'static str, bool) {
    let evidence = window.evidence;
    let elapsed = evidence["observed_ns"].as_u64();
    let interrupts = [
        evidence["reconnects"].as_u64(),
        evidence["process_restarts"].as_u64(),
    ];
    let continuity = if interrupts.iter().flatten().any(|&count| count != 0)
        || elapsed.is_some_and(|time| time < window.seconds * SECOND)
    {
        "fail"
    } else if elapsed.is_some()
        && interrupts.iter().all(Option::is_some)
        && evidence["manifest_approved"] == true
    {
        "pass"
    } else {
        "unverified"
    };
    let complete = continuity == "pass"
        && evidence["measurement_qualified"] == true
        && evidence["trace_losses"].as_u64() == Some(0)
        && !evidence["captured"].is_null()
        && !evidence["first_displays"].is_null()
        && window
            .rows
            .iter()
            .all(|row| row.outcome != Outcome::Unknown);
    (continuity, complete)
}

pub fn report(window: &Window<'_>) -> Value {
    let Window {
        seconds,
        bounds,
        evidence,
        bins,
        displays,
        ..
    } = window;
    let totals: BTreeMap<_, Option<u128>> = bins
        .iter()
        .map(|(&name, counts)| {
            (
                name,
                counts
                    .as_ref()
                    .map(|series| series.iter().map(|&count| u128::from(count)).sum()),
            )
        })
        .collect();
    let (continuity, complete) = evidence_status(window);
    let (nominal, cadence, stall) = match bounds {
        Some(bounds) if complete => display_metrics(*seconds, *bounds, displays),
        _ => (Value::Null, "unverified", "unverified"),
    };
    let loss = if complete
        && totals["captured"] != Some(0)
        && totals["censored"] == Some(0)
        && totals.values().all(Option::is_some)
    {
        if 100 * totals["dropped"].expect("defined total")
            <= u128::from(MAX_DROP_PERCENT) * totals["captured"].expect("defined total")
        {
            "pass"
        } else {
            "fail"
        }
    } else {
        "unverified"
    };

    json!({
        "duration_s": seconds,
        "client_start_ns": bounds,
        "evidence": evidence,
        "limits": {"min_fps_tenths": MIN_FPS_TENTHS, "max_gap_ns": MAX_GAP_NS, "max_drop_percent": MAX_DROP_PERCENT},
        "observed_host_cohort_bins": bins,
        "observed_host_cohort_totals": totals,
        "nominal_client": nominal,
        "conditional_dispositions": {"continuity": continuity, "cadence": cadence, "stall": stall, "permanent_drop": loss},
    })
}

pub fn run(path: &Path) -> Result<Value> {
    let raw = input::read_bounded(path, LEDGER_BYTES, false).map_err(|error| error.to_string())?;
    if raw.len() > LEDGER_BYTES {
        return Err("delivery file too large".into());
    }
    let data = input::parse(&raw)?;
    Ok(report(&validate(&data)?))
}

#[cfg(test)]
mod validation_tests {
    use super::validate;
    use serde_json::json;

    #[test]
    fn bounds_and_evidence_precede_later_validation() {
        let mut data = json!({
            "duration_s": 120, "client_start_ns": [2, 1],
            "evidence": {"manifest_approved": "invalid", "measurement_qualified": true,
                "captured": null, "first_displays": null, "trace_losses": null,
                "observed_ns": null, "reconnects": null, "process_restarts": null},
            "stage_bins": {}, "other_first_displays": [], "matched": [],
            "dropped": [], "censored": [], "unknown": []
        });
        assert_eq!(validate(&data).err().unwrap(), "invalid window bounds");
        data["client_start_ns"] = json!(null);
        assert_eq!(validate(&data).err().unwrap(), "invalid attestation");
    }
}
