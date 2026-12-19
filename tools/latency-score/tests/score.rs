mod support;

use serde_json::{Value, json};
use support::{MS, cohort, evidence, input, matched, rejects, report, update, values};

fn score(data: &Value) -> Value {
    report("score", data, &[])
}

fn frame(id: u64, outcome: &str) -> Value {
    json!({"stream_epoch": 0, "frame_id": id, "outcome": outcome})
}

#[test]
fn published_100_frame_examples() {
    for (matches, outcome, lower, upper, decision) in [
        (95, "unknown", Some(45 * MS), Some(49 * MS), "pass"),
        (94, "unknown", Some(45 * MS), None, "unverified"),
        (94, "dropped", None, None, "fail"),
    ] {
        let frames = (0..matches)
            .map(|i| matched(i, 45 * MS, 49 * MS))
            .chain((matches..100).map(|i| frame(i, outcome)))
            .collect();
        let result = score(&cohort(frames));
        assert_eq!(result["observed_rows"], 100);
        assert_eq!(result["outcome_counts"]["matched"], matches);
        assert_eq!(result["outcome_counts"][outcome], 100 - matches);
        assert_eq!(
            result["all_capture"],
            json!({
                "sample_size": 100, "p95": {"rank": 95, "lower_ns": lower, "upper_ns": upper},
            })
        );
        assert_eq!(
            result["matched_only"],
            json!({
                "sample_size": matches,
                "p95": {"rank": if matches == 95 { 91 } else { 90 },
                        "lower_ns": 45 * MS, "upper_ns": 49 * MS, "midpoint_twice_ns": 94 * MS},
            })
        );
        assert_eq!(result["conditional_latency_disposition"], decision);
    }
}

#[test]
fn three_independent_rankings_use_epoch_scoped_identity() {
    let mut frames: Vec<_> = (0..18).map(|i| matched(i, 20 * MS, 20 * MS)).collect();
    frames.push(matched(18, 30 * MS, 60 * MS));
    let mut other = matched(18, 50 * MS, 51 * MS);
    other["stream_epoch"] = json!(1);
    frames.push(other);
    let mut data = cohort(frames);
    let result = score(&data);
    values(&mut data["frames"]).reverse();
    assert_eq!(result, score(&data));
    assert_eq!(
        result["matched_only"]["p95"],
        json!({
            "rank": 19, "lower_ns": 30 * MS, "upper_ns": 51 * MS, "midpoint_twice_ns": 90 * MS,
        })
    );
}

#[test]
fn cutoff_censored_interval() {
    for (lower, decision) in [(50 * MS, "unverified"), (50 * MS + 1, "fail")] {
        let mut row = frame(0, "censored");
        row["lower_ns"] = json!(lower);
        let result = score(&cohort(vec![row]));
        assert_eq!(result["outcome_counts"]["censored"], 1);
        assert_eq!(
            result["all_capture"]["p95"],
            json!({"rank": 1, "lower_ns": lower, "upper_ns": null})
        );
        assert_eq!(
            result["matched_only"],
            json!({"sample_size": 0, "p95": null})
        );
        assert_eq!(result["conditional_latency_disposition"], decision);
    }
}

#[test]
fn exact_threshold_and_fractional_midpoint() {
    let target = 50 * MS;
    for (lower, upper, decision) in [
        (target, target, "pass"),
        (target - 1, target, "pass"),
        (target, target + 1, "unverified"),
        (target + 1, target + 1, "fail"),
    ] {
        let result = score(&cohort(vec![matched(0, lower, upper)]));
        assert_eq!(result["conditional_latency_disposition"], decision);
        assert_eq!(
            result["matched_only"]["p95"]["midpoint_twice_ns"],
            lower + upper
        );
    }
}

#[test]
fn exact_large_integer_bounds() {
    for bound in [(1u64 << 53) + 1, u64::MAX] {
        let result = score(&cohort(vec![matched(bound, bound - 1, bound)]));
        assert_eq!(result["all_capture"]["p95"]["upper_ns"], bound);
        assert_eq!(
            result["matched_only"]["p95"]["midpoint_twice_ns"],
            json!(2 * u128::from(bound) - 1)
        );
    }
}

#[test]
fn empty_and_unknown_cohort_sizes() {
    for size in [Some(0), None] {
        let mut data = cohort(if size.is_some() {
            vec![]
        } else {
            vec![matched(0, 0, 0)]
        });
        data["cohort_size"] = json!(size);
        let result = score(&data);
        assert_eq!(
            result["all_capture"],
            json!({"sample_size": size, "p95": null})
        );
        assert_eq!(
            result["matched_only"],
            json!({"sample_size": size, "p95": null})
        );
        assert_eq!(
            result["observed_rows"],
            data["frames"].as_array().unwrap().len()
        );
        assert_eq!(result["conditional_latency_disposition"], "unverified");
    }
}

#[test]
fn evidence_gates_decisions() {
    for field in evidence().as_object().unwrap().keys() {
        for bound in [49 * MS, 51 * MS] {
            let expected = if bound > 50 * MS && field == "completeness_limits_met" {
                "fail"
            } else {
                "unverified"
            };
            let mut data = cohort(vec![matched(0, bound, bound)]);
            data["evidence"][field] = json!(false);
            let result = score(&data);
            assert_eq!(result["all_capture"]["p95"]["lower_ns"], bound);
            assert_eq!(result["conditional_latency_disposition"], expected);
        }
    }
}

#[test]
fn invalid_cohort_inputs() {
    let valid = cohort(vec![matched(0, 0, 0)]);
    let mut strings = evidence();
    strings["measurement_qualified"] = json!("true");
    let mut cases = Vec::new();
    for patch in [
        json!({"cohort_size": 2}),
        json!({"cohort_size": true}),
        json!({"evidence": {}}),
        json!({"evidence": strings}),
        json!({"frames": {}}),
        json!({"frames": [matched(0, 1, 2), frame(0, "unknown")], "cohort_size": 2}),
    ] {
        let mut data = valid.clone();
        update(&mut data, patch);
        cases.push(data.to_string());
    }
    for (key, value) in [
        ("frame_id", json!(1u128 << 64)),
        ("stream_epoch", json!(-1)),
        ("frame_id", json!(false)),
        ("outcome", json!("late")),
        ("outcome", json!("unknown")),
        ("outcome", json!("dropped")),
        ("outcome", json!("censored")),
        ("upper_ns", Value::Null),
        ("lower_ns", json!(2)),
        ("lower_ns", json!(-1)),
        ("lower_ns", json!(0.0)),
        ("lower_ns", json!("0")),
    ] {
        let mut data = valid.clone();
        data["frames"][0][key] = value;
        cases.push(data.to_string());
    }
    cases.extend([
        cohort(vec![frame(0, "censored")]).to_string(),
        cohort(vec![
            json!({"stream_epoch": 0, "frame_id": 0, "outcome": "matched", "lower_ns": 0}),
        ])
        .to_string(),
        valid.to_string().replace(
            "\"upper_ns\":0",
            "\"upper_ns\":1000000000000000000000000000000",
        ),
        valid
            .to_string()
            .replace("\"upper_ns\":0", "\"upper_ns\":Infinity"),
        valid
            .to_string()
            .replace("\"frame_id\":0", "\"frame_id\":0,\"frame_id\":1"),
        valid
            .to_string()
            .replace("\"frame_id\":0", "\"frame_id\":0,\"frame_\\u0069d\":1"),
        valid
            .to_string()
            .replace("\"upper_ns\":0", "\"upper_ns\":0e0"),
        valid.to_string().replace(
            "\"upper_ns\":0",
            "\"upper_ns\":{\"$serde_json::private::Number\":\"0\"}",
        ),
        "[".into(),
    ]);
    for text in cases {
        rejects(input("score", text, &[]));
    }
}

#[test]
fn negative_zero_remains_an_exact_integer() {
    let data = cohort(vec![matched(0, 0, 0)]);
    let text = data
        .to_string()
        .replace("\"lower_ns\":0", "\"lower_ns\":-0");
    assert_eq!(
        support::output_json(input("score", text, &[])),
        score(&data)
    );
}

#[test]
fn legacy_decision_reasons_remain_stable() {
    for (lower, upper, reason) in [
        (50 * MS, 50 * MS, "upper_p95_at_or_below_target"),
        (50 * MS, 50 * MS + 1, "bounds_straddle_target"),
        (50 * MS + 1, 50 * MS + 1, "lower_p95_above_target"),
    ] {
        assert_eq!(
            score(&cohort(vec![matched(0, lower, upper)]))["reason"],
            reason
        );
    }
}
