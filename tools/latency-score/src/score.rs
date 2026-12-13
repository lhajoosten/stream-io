use std::collections::HashSet;
use std::{fs, path::Path};

use serde_json::{Value, json};

use crate::input::{self, Outcome, Result, array, fields, optional_uint, uint};

pub const TARGET_NS: u64 = 50_000_000;
pub const EVIDENCE: [&str; 3] = [
    "manifest_approved",
    "measurement_qualified",
    "completeness_limits_met",
];

pub struct Cohort<'a> {
    pub size: Option<u64>,
    pub evidence: &'a Value,
    pub frames: Vec<Frame>,
}

pub struct Frame {
    pub identity: (u64, u64),
    pub outcome: Outcome,
    pub lower: Option<u64>,
    pub upper: Option<u64>,
}

pub fn validate(data: &Value) -> Result<Cohort<'_>> {
    let data = fields(data, &["cohort_size", "evidence", "frames"], "cohort")?;
    let size = optional_uint(&data["cohort_size"], "cohort_size")?;
    let evidence = &data["evidence"];
    for field in EVIDENCE {
        if !fields(evidence, &EVIDENCE, "evidence")?[field].is_boolean() {
            return Err(format!("evidence.{field} must be a boolean"));
        }
    }
    let rows = array(&data["frames"]).map_err(|_| "frames must be an array".to_string())?;
    if size.is_some_and(|size| size != rows.len() as u64) {
        return Err("cohort_size must equal the number of frame rows".into());
    }

    let mut frames = Vec::with_capacity(rows.len());
    let mut seen = HashSet::with_capacity(rows.len());
    for (index, frame) in rows.iter().enumerate() {
        let label = format!("frames[{index}]");
        if !frame.is_object() {
            return Err(format!("{label} must be an object"));
        }
        let outcome =
            Outcome::from_value(&frame["outcome"]).map_err(|error| format!("{label}.{error}"))?;
        let expected: &[_] = match outcome {
            Outcome::Matched => &[
                "stream_epoch",
                "frame_id",
                "outcome",
                "lower_ns",
                "upper_ns",
            ],
            Outcome::Censored => &["stream_epoch", "frame_id", "outcome", "lower_ns"],
            Outcome::Dropped | Outcome::Unknown => &["stream_epoch", "frame_id", "outcome"],
        };
        let row = fields(frame, expected, &label)?;
        let identity = (
            uint(&row["stream_epoch"], &format!("{label}.stream_epoch"))?,
            uint(&row["frame_id"], &format!("{label}.frame_id"))?,
        );
        if !seen.insert(identity) {
            return Err(format!(
                "{label} duplicates stream_epoch/frame_id {identity:?}"
            ));
        }
        let lower = match outcome {
            Outcome::Matched | Outcome::Censored => {
                Some(uint(&row["lower_ns"], &format!("{label}.lower_ns"))?)
            }
            Outcome::Dropped | Outcome::Unknown => None,
        };
        let upper = if outcome == Outcome::Matched {
            let upper = uint(&row["upper_ns"], &format!("{label}.upper_ns"))?;
            if lower > Some(upper) {
                return Err(format!("{label}.lower_ns must not exceed upper_ns"));
            }
            Some(upper)
        } else {
            None
        };
        frames.push(Frame {
            identity,
            outcome,
            lower,
            upper,
        });
    }
    Ok(Cohort {
        size,
        evidence,
        frames,
    })
}

struct Percentile {
    rank: usize,
    lower: Option<u64>,
    upper: Option<u64>,
}

fn ranked<T: Ord>(mut finite: Vec<T>, rank: usize) -> Option<T> {
    if rank <= finite.len() {
        finite.sort_unstable();
        finite.into_iter().nth(rank - 1)
    } else {
        None
    }
}

fn percentile(frames: &[&Frame]) -> Option<Percentile> {
    if frames.is_empty() {
        return None;
    }
    let rank = (95 * frames.len()).div_ceil(100);
    // Missing endpoints are +infinity, except that unknowns have lower bound 0.
    let lower = frames.iter().filter_map(|row| match row.outcome {
        Outcome::Unknown => Some(0),
        _ => row.lower,
    });
    let upper = frames.iter().filter_map(|row| row.upper);
    Some(Percentile {
        rank,
        lower: ranked(lower.collect(), rank),
        upper: ranked(upper.collect(), rank),
    })
}

fn disposition(
    size: Option<u64>,
    evidence: &Value,
    p95: Option<&Percentile>,
) -> (&'static str, &'static str) {
    match size {
        None => ("unverified", "cohort_size_unknown"),
        Some(0) => ("unverified", "empty_cohort"),
        _ if evidence["manifest_approved"] == false => ("unverified", "manifest_unapproved"),
        _ if evidence["measurement_qualified"] == false => {
            ("unverified", "measurement_unqualified")
        }
        _ => {
            let p95 = p95.expect("a known nonempty cohort has a percentile");
            if p95.lower.is_none_or(|lower| lower > TARGET_NS) {
                ("fail", "lower_p95_above_target")
            } else if p95.upper.is_none_or(|upper| upper > TARGET_NS) {
                ("unverified", "bounds_straddle_target")
            } else if evidence["completeness_limits_met"] == false {
                ("unverified", "completeness_limits_unmet")
            } else {
                ("pass", "upper_p95_at_or_below_target")
            }
        }
    }
}

pub fn report(cohort: &Cohort<'_>) -> Value {
    let counts = Outcome::ALL.map(|outcome| {
        cohort
            .frames
            .iter()
            .filter(|frame| frame.outcome == outcome)
            .count()
    });
    let mut all_p95 = Value::Null;
    let mut matched_p95 = Value::Null;
    let mut matched_size = None;
    let mut overall = None;
    if cohort.size.is_some() {
        overall = percentile(&cohort.frames.iter().collect::<Vec<_>>());
        if let Some(p) = &overall {
            all_p95 = json!({"rank": p.rank, "lower_ns": p.lower, "upper_ns": p.upper});
        }
        let matched: Vec<_> = cohort
            .frames
            .iter()
            .filter(|frame| frame.outcome == Outcome::Matched)
            .collect();
        matched_size = Some(matched.len());
        if let Some(p) = percentile(&matched) {
            let doubled = matched.iter().map(|frame| {
                u128::from(frame.lower.expect("matched lower bound"))
                    + u128::from(frame.upper.expect("matched upper bound"))
            });
            matched_p95 = json!({
                "rank": p.rank, "lower_ns": p.lower, "upper_ns": p.upper,
                "midpoint_twice_ns": ranked(doubled.collect(), p.rank),
            });
        }
    }
    let (decision, reason) = disposition(cohort.size, cohort.evidence, overall.as_ref());
    let outcome_counts = Outcome::ALL
        .into_iter()
        .zip(counts)
        .map(|(outcome, count)| (outcome.name(), count))
        .collect::<std::collections::BTreeMap<_, _>>();
    json!({
        "all_capture": {"sample_size": cohort.size, "p95": all_p95},
        "matched_only": {"sample_size": matched_size, "p95": matched_p95},
        "observed_rows": cohort.frames.len(),
        "outcome_counts": outcome_counts,
        "target_ns": TARGET_NS,
        "evidence": cohort.evidence,
        "conditional_latency_disposition": decision,
        "reason": reason,
    })
}

pub fn run(path: &Path) -> Result<Value> {
    let raw = fs::read(path).map_err(|error| error.to_string())?;
    let data = input::parse(&raw)?;
    Ok(report(&validate(&data)?))
}
