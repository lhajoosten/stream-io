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
        frames.push(validate_frame(frame, index, &mut seen)?);
    }
    Ok(Cohort {
        size,
        evidence,
        frames,
    })
}

fn frame_fields(outcome: Outcome) -> &'static [&'static str] {
    match outcome {
        Outcome::Matched => &[
            "stream_epoch",
            "frame_id",
            "outcome",
            "lower_ns",
            "upper_ns",
        ],
        Outcome::Censored => &["stream_epoch", "frame_id", "outcome", "lower_ns"],
        Outcome::Dropped | Outcome::Unknown => &["stream_epoch", "frame_id", "outcome"],
    }
}

fn frame_bounds(
    row: &serde_json::Map<String, Value>,
    outcome: Outcome,
    label: &str,
) -> Result<(Option<u64>, Option<u64>)> {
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
    Ok((lower, upper))
}

fn validate_frame(frame: &Value, index: usize, seen: &mut HashSet<(u64, u64)>) -> Result<Frame> {
    let label = format!("frames[{index}]");
    if !frame.is_object() {
        return Err(format!("{label} must be an object"));
    }
    let outcome =
        Outcome::from_value(&frame["outcome"]).map_err(|error| format!("{label}.{error}"))?;
    let row = fields(frame, frame_fields(outcome), &label)?;
    let identity = (
        uint(&row["stream_epoch"], &format!("{label}.stream_epoch"))?,
        uint(&row["frame_id"], &format!("{label}.frame_id"))?,
    );
    if !seen.insert(identity) {
        return Err(format!(
            "{label} duplicates stream_epoch/frame_id {identity:?}"
        ));
    }
    let (lower, upper) = frame_bounds(row, outcome, &label)?;
    Ok(Frame {
        identity,
        outcome,
        lower,
        upper,
    })
}

pub struct Percentile {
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

fn percentile(frames: &[&Frame], percent: usize) -> Option<Percentile> {
    if frames.is_empty() {
        return None;
    }
    let rank = (percent * frames.len()).div_ceil(100);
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

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Decision {
    UnknownSize,
    Empty,
    Unapproved,
    Unqualified,
    Above,
    Straddles,
    Incomplete,
    Within,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    Pass,
    Fail,
    Unverified,
}

impl Verdict {
    pub fn name(self) -> &'static str {
        match self {
            Self::Pass => "pass",
            Self::Fail => "fail",
            Self::Unverified => "unverified",
        }
    }

    pub fn combine(self, other: Self) -> Self {
        match (self, other) {
            (Self::Fail, _) | (_, Self::Fail) => Self::Fail,
            (Self::Unverified, _) | (_, Self::Unverified) => Self::Unverified,
            _ => Self::Pass,
        }
    }
}

impl Decision {
    pub fn verdict(self) -> Verdict {
        match self {
            Self::Above => Verdict::Fail,
            Self::Within => Verdict::Pass,
            _ => Verdict::Unverified,
        }
    }

    pub fn reason(self, legacy: bool) -> &'static str {
        match self {
            Self::UnknownSize => "cohort_size_unknown",
            Self::Empty => "empty_cohort",
            Self::Unapproved => "manifest_unapproved",
            Self::Unqualified => "measurement_unqualified",
            Self::Above => {
                if legacy {
                    "lower_p95_above_target"
                } else {
                    "lower_above_target"
                }
            }
            Self::Straddles => "bounds_straddle_target",
            Self::Incomplete => "completeness_limits_unmet",
            Self::Within => {
                if legacy {
                    "upper_p95_at_or_below_target"
                } else {
                    "upper_at_or_below_target"
                }
            }
        }
    }
}

pub fn decision(
    size: Option<u64>,
    evidence: &Value,
    p: Option<&Percentile>,
    target: u64,
) -> Decision {
    match size {
        None => Decision::UnknownSize,
        Some(0) => Decision::Empty,
        _ if evidence["manifest_approved"] == false => Decision::Unapproved,
        _ if evidence["measurement_qualified"] == false => Decision::Unqualified,
        _ => {
            let p = p.expect("a known nonempty cohort has a percentile");
            if p.lower.is_none_or(|lower| lower > target) {
                Decision::Above
            } else if p.upper.is_none_or(|upper| upper > target) {
                Decision::Straddles
            } else if evidence["completeness_limits_met"] == false {
                Decision::Incomplete
            } else {
                Decision::Within
            }
        }
    }
}

pub fn statistic(
    frames: &[&Frame],
    size_known: bool,
    percent: usize,
    matched: bool,
) -> (Option<Percentile>, Value) {
    let result = size_known.then(|| percentile(frames, percent)).flatten();
    let value = result.as_ref().map_or(Value::Null, |p| {
        let mut value = json!({"rank": p.rank, "lower_ns": p.lower, "upper_ns": p.upper});
        if matched {
            let doubled = frames.iter().map(|frame| {
                u128::from(frame.lower.expect("matched lower bound"))
                    + u128::from(frame.upper.expect("matched upper bound"))
            });
            value["midpoint_twice_ns"] = json!(ranked(doubled.collect(), p.rank));
        }
        value
    });
    (result, value)
}

pub fn outcome_counts(cohort: &Cohort<'_>) -> std::collections::BTreeMap<&'static str, usize> {
    Outcome::ALL
        .into_iter()
        .map(|outcome| {
            (
                outcome.name(),
                cohort
                    .frames
                    .iter()
                    .filter(|frame| frame.outcome == outcome)
                    .count(),
            )
        })
        .collect()
}

pub fn report(cohort: &Cohort<'_>) -> Value {
    let all: Vec<_> = cohort.frames.iter().collect();
    let matched: Vec<_> = all
        .iter()
        .copied()
        .filter(|frame| frame.outcome == Outcome::Matched)
        .collect();
    let (overall, all_p95) = statistic(&all, cohort.size.is_some(), 95, false);
    let matched_p95 = statistic(&matched, cohort.size.is_some(), 95, true).1;
    let decision = decision(cohort.size, cohort.evidence, overall.as_ref(), TARGET_NS);
    json!({
        "all_capture": {"sample_size": cohort.size, "p95": all_p95},
        "matched_only": {"sample_size": cohort.size.map(|_| matched.len()), "p95": matched_p95},
        "observed_rows": cohort.frames.len(),
        "outcome_counts": outcome_counts(cohort),
        "target_ns": TARGET_NS,
        "evidence": cohort.evidence,
        "conditional_latency_disposition": decision.verdict().name(),
        "reason": decision.reason(true),
    })
}

pub fn run(path: &Path) -> Result<Value> {
    let raw = fs::read(path).map_err(|error| error.to_string())?;
    let data = input::parse(&raw)?;
    Ok(report(&validate(&data)?))
}

#[cfg(test)]
mod validation_tests {
    use super::validate;
    use serde_json::json;

    #[test]
    fn duplicate_identity_precedes_invalid_bounds() {
        let mut data = json!({
            "cohort_size": 2,
            "evidence": {"manifest_approved": true, "measurement_qualified": true, "completeness_limits_met": true},
            "frames": [
                {"stream_epoch": 0, "frame_id": 0, "outcome": "matched", "lower_ns": 0, "upper_ns": 0},
                {"stream_epoch": 0, "frame_id": 0, "outcome": "matched", "lower_ns": 2, "upper_ns": 1}
            ]
        });
        assert!(
            validate(&data)
                .err()
                .unwrap()
                .contains("frames[1] duplicates stream_epoch/frame_id")
        );
        data["cohort_size"] = json!(1);
        assert_eq!(
            validate(&data).err().unwrap(),
            "cohort_size must equal the number of frame rows"
        );
    }
}
