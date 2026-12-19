use std::{fs, path::Path};

use serde_json::{Value, json};

use crate::input::{self, Outcome, Result};
use crate::score::{self, Cohort, Frame, Verdict};

struct TargetResult {
    all: Value,
    matched: Value,
    target: Value,
    verdict: Verdict,
}

fn target(
    cohort: &Cohort<'_>,
    all: &[&Frame],
    matched: &[&Frame],
    percent: usize,
    target_ns: u64,
) -> TargetResult {
    let (p, all_value) = score::statistic(all, cohort.size.is_some(), percent, false);
    let matched_value = score::statistic(matched, cohort.size.is_some(), percent, true).1;
    let decision = score::decision(cohort.size, cohort.evidence, p.as_ref(), target_ns);
    let verdict = decision.verdict();
    let target_value = json!({"target_ns": target_ns, "disposition": verdict.name(), "reason": decision.reason(false)});
    TargetResult {
        all: all_value,
        matched: matched_value,
        target: target_value,
        verdict,
    }
}

pub(crate) fn report(cohort: &Cohort<'_>, bitrate: u16) -> Value {
    let all: Vec<_> = cohort.frames.iter().collect();
    let matched: Vec<_> = all
        .iter()
        .copied()
        .filter(|frame| frame.outcome == Outcome::Matched)
        .collect();
    let p95 = target(cohort, &all, &matched, 95, 30_000_000);
    let p99 = target(cohort, &all, &matched, 99, 50_000_000);
    json!({
        "scope": "Conditional latency for one supplied reconciled cohort.",
        "selected_bitrate_mbps": bitrate,
        "observed_rows": cohort.frames.len(), "outcome_counts": score::outcome_counts(cohort),
        "evidence": cohort.evidence,
        "all_capture": {"sample_size": cohort.size, "p95": p95.all, "p99": p99.all},
        "matched_only": {"sample_size": cohort.size.map(|_| matched.len()), "p95": p95.matched, "p99": p99.matched},
        "targets": {"p95": p95.target, "p99": p99.target},
        "conditional_latency_disposition": p95.verdict.combine(p99.verdict).name(),
    })
}

pub fn run(path: &Path, bitrate: u16) -> Result<Value> {
    let raw = fs::read(path).map_err(|error| error.to_string())?;
    let data = input::parse(&raw)?;
    Ok(report(&score::validate(&data)?, bitrate))
}
