mod support;

use serde_json::{Value, json};
use support::{MS, cohort, evidence, input, matched, rejects, report};

fn score(data: &Value, bitrate: &str) -> Value {
    report("score-1440p120", data, &[bitrate])
}

fn frame(id: u64, outcome: &str) -> Value {
    json!({"stream_epoch": 0, "frame_id": id, "outcome": outcome})
}

#[test]
fn separate_thresholds_and_bitrate_labels() {
    for (lo, hi, verdict) in [
        (30 * MS, 30 * MS, "pass"),
        (30 * MS, 30 * MS + 1, "unverified"),
        (30 * MS + 1, 30 * MS + 1, "fail"),
    ] {
        let mut frames: Vec<_> = (0..95).map(|i| matched(i, lo, hi)).collect();
        frames.extend((95..100).map(|i| matched(i, 50 * MS, 50 * MS)));
        for bitrate in ["60", "120"] {
            let result = score(&cohort(frames.clone()), bitrate);
            assert_eq!(
                result["selected_bitrate_mbps"],
                bitrate.parse::<u64>().unwrap()
            );
            assert_eq!(result["targets"]["p95"]["disposition"], verdict);
            assert_eq!(result["targets"]["p99"]["disposition"], "pass");
            assert_eq!(result["conditional_latency_disposition"], verdict);
            assert_eq!(result["all_capture"]["p95"]["rank"], 95);
            assert_eq!(result["all_capture"]["p99"]["rank"], 99);
        }
    }
    for (lower, upper, verdict) in [
        (50 * MS, 50 * MS, "pass"),
        (50 * MS, 50 * MS + 1, "unverified"),
        (50 * MS + 1, 50 * MS + 1, "fail"),
    ] {
        let mut frames: Vec<_> = (0..98).map(|i| matched(i, 0, 0)).collect();
        frames.extend((98..100).map(|i| matched(i, lower, upper)));
        let result = score(&cohort(frames), "60");
        assert_eq!(result["targets"]["p95"]["disposition"], "pass");
        assert_eq!(result["targets"]["p99"]["disposition"], verdict);
        assert_eq!(result["conditional_latency_disposition"], verdict);
    }
}

#[test]
fn omissions_censoring_and_independent_rankings() {
    for (count, outcome, expected95, expected99) in [
        (95, "unknown", "pass", "unverified"),
        (94, "unknown", "unverified", "unverified"),
        (94, "dropped", "fail", "fail"),
    ] {
        let frames = (0..count)
            .map(|i| matched(i, 25 * MS, 29 * MS))
            .chain((count..100).map(|i| frame(i, outcome)))
            .collect();
        let result = score(&cohort(frames), "120");
        assert_eq!(result["targets"]["p95"]["disposition"], expected95);
        assert_eq!(result["targets"]["p99"]["disposition"], expected99);
        assert!(result["all_capture"]["p99"]["upper_ns"].is_null());
    }
    let mut censored = frame(0, "censored");
    censored["lower_ns"] = json!(50 * MS + 1);
    let result = score(&cohort(vec![censored]), "60");
    assert_eq!(result["conditional_latency_disposition"], "fail");
    assert!(result["all_capture"]["p99"]["upper_ns"].is_null());
    assert!(result["matched_only"]["p99"].is_null());
    let mut frames: Vec<_> = (0..98).map(|i| matched(i, 0, 0)).collect();
    frames.push(matched(98, 30 * MS, 60 * MS));
    frames.push(matched(99, 50 * MS, 51 * MS));
    let result = score(&cohort(frames), "60");
    assert_eq!(
        result["matched_only"]["p99"],
        json!({"rank": 99, "lower_ns": 30 * MS, "upper_ns": 51 * MS, "midpoint_twice_ns": 90 * MS})
    );
}

#[test]
fn evidence_empty_unknown_and_invalid_inputs() {
    for field in evidence().as_object().unwrap().keys() {
        for bound in [0, 51 * MS] {
            let mut data = cohort(vec![matched(0, bound, bound)]);
            data["evidence"][field] = json!(false);
            let expected = if field == "completeness_limits_met" && bound > 0 {
                "fail"
            } else {
                "unverified"
            };
            assert_eq!(
                score(&data, "60")["conditional_latency_disposition"],
                expected
            );
        }
    }
    for size in [json!(0), Value::Null] {
        let mut data = cohort(vec![]);
        data["cohort_size"] = size;
        let result = score(&data, "60");
        assert_eq!(result["conditional_latency_disposition"], "unverified");
        assert!(result["all_capture"]["p99"].is_null());
    }
    let valid = cohort(vec![matched(0, 0, 0)]).to_string();
    for flags in [&[][..], &["61"][..], &["60", "120"][..]] {
        rejects(input("score-1440p120", &valid, flags));
    }
    let invalid = valid.replace("\"frame_id\":0", "\"frame_id\":0,\"frame_id\":1");
    rejects(input("score-1440p120", invalid, &["60"]));
    let invalid = valid.replace("\"upper_ns\":0", "\"upper_ns\":0.0");
    rejects(input("score-1440p120", invalid, &["120"]));
}

#[test]
fn failure_precedes_inconclusive_target_and_midpoints_are_exact() {
    let mut frames: Vec<_> = (0..95).map(|i| matched(i, 31 * MS, 31 * MS)).collect();
    frames.extend((95..100).map(|i| frame(i, "unknown")));
    let result = score(&cohort(frames), "60");
    assert_eq!(result["targets"]["p95"]["disposition"], "fail");
    assert_eq!(result["targets"]["p99"]["disposition"], "unverified");
    assert_eq!(result["conditional_latency_disposition"], "fail");

    let result = score(&cohort(vec![matched(0, u64::MAX - 1, u64::MAX)]), "120");
    assert_eq!(
        result["matched_only"]["p99"]["midpoint_twice_ns"],
        json!(2 * u128::from(u64::MAX) - 1)
    );
    let mut unknown = cohort(vec![matched(0, 0, 0)]);
    unknown["cohort_size"] = Value::Null;
    let result = score(&unknown, "60");
    assert_eq!(result["observed_rows"], 1);
    assert!(result["matched_only"]["sample_size"].is_null());
    assert!(result["matched_only"]["p95"].is_null());
    assert_eq!(result["conditional_latency_disposition"], "unverified");
}
