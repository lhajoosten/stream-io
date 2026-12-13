mod support;

use serde_json::{Value, json};
use support::{SECOND, input, rejects, report, subtract, uniform_window, update, values, window};

const GAP: u64 = SECOND / 10;
const DURATION: u64 = 120 * SECOND;

fn delivery(data: &Value) -> Value {
    report("delivery", data, &[])
}

fn decisions(data: &Value) -> Value {
    delivery(data)["conditional_dispositions"].clone()
}

fn reject(data: &Value) {
    rejects(input("delivery", data.to_string(), &[]));
}

fn reclassify(data: &mut Value, outcome: &str, count: u64) {
    for _ in 0..count {
        let mut row = values(&mut data["matched"]).pop().unwrap();
        values(&mut row).pop();
        values(&mut data[outcome]).push(row);
        subtract(&mut data["evidence"]["first_displays"], 1);
    }
}

#[test]
fn outside_images_cannot_split_a_capture_epoch() {
    let mut data = window(120, [1, 2, 3]);
    data["matched"] = json!([[0, 1, 0, 1], [0, 3, 0, 3]]);
    data["other_first_displays"] = json!([[0, 2, 2]]);
    data["evidence"]["captured"] = json!(2);
    for stage in ["encoded", "decoded"] {
        data["stage_bins"][stage][0] = json!(2);
    }
    reject(&data);
    for (epoch, id) in [(0, 0), (0, 4), (1, 2)] {
        data["other_first_displays"] = json!([[epoch, id, 4]]);
        assert_eq!(delivery(&data)["nominal_client"]["unique"], 3);
    }
}

#[test]
fn check_display_inversions_by_capture_bin() {
    let mut data = window(120, [SECOND - 1, SECOND, SECOND + 1]);
    data["matched"][0][3] = json!(SECOND + 2);
    reject(&data);
    data["stage_bins"]["reordered_displays"][1] = json!(1);
    reject(&data);
    data["stage_bins"]["reordered_displays"][0] = json!(1);
    data["stage_bins"]["reordered_displays"][1] = json!(0);
    assert_eq!(
        delivery(&data)["observed_host_cohort_totals"]["reordered_displays"],
        1
    );
    data["stage_bins"]["reordered_displays"] = Value::Null;
    assert_eq!(decisions(&data)["permanent_drop"], "unverified");
}

#[test]
fn reordering_includes_drain_and_resets_per_epoch() {
    let mut data = window(120, [DURATION - 2, DURATION - 1, DURATION]);
    data["matched"][0][3] = json!(DURATION + 1);
    data["matched"][1][3] = json!(DURATION + 2);
    data["stage_bins"]["reordered_displays"][119] = json!(2);
    assert_eq!(decisions(&data)["permanent_drop"], "pass");
    data["other_first_displays"][0][0] = json!(1);
    reject(&data);
    data["stage_bins"]["reordered_displays"][119] = json!(0);
    assert_eq!(decisions(&data)["permanent_drop"], "pass");
}

#[test]
fn endurance() {
    let mut data = uniform_window(3600);
    data["client_start_ns"] = json!([0, SECOND / 1000]);
    let result = delivery(&data);
    assert_eq!(
        result["conditional_dispositions"],
        json!({
            "cadence": "pass", "stall": "pass", "permanent_drop": "pass", "continuity": "pass",
        })
    );
    let client = &result["nominal_client"];
    assert_eq!(client["unique"], 215_999);
    assert_eq!(
        client["gaps_including_edges_ns"].as_array().unwrap().len(),
        216_000
    );
    assert_eq!(result["observed_host_cohort_totals"]["matched"], 216_000);
    assert_eq!(
        result["observed_host_cohort_bins"]["captured"],
        json!(vec![60; 3600])
    );
}

#[test]
fn distinct_cohorts_and_half_open_bins() {
    let mut data = window(120, [0, SECOND - 1, SECOND, DURATION - 1, DURATION]);
    values(&mut data["matched"]).reverse();
    data["stage_bins"]["repeated_displays"][0] = json!(51);
    data["stage_bins"]["coalesced"][0] = json!(2);
    data["client_start_ns"] = json!([1, 2]);
    let result = delivery(&data);
    let client = &result["nominal_client"];
    assert_eq!(client["start_ns"], 1);
    let mut bins = vec![0; 120];
    bins[0] = 2;
    bins[119] = 2;
    assert_eq!(client["unique_bins"], json!(bins));
    assert_eq!(
        client["gaps_including_edges_ns"],
        json!([SECOND - 2, 1, DURATION - SECOND - 1, 1, 1])
    );
    assert_eq!(result["observed_host_cohort_totals"]["coalesced"], 2);
    assert_eq!(
        result["observed_host_cohort_totals"]["repeated_displays"],
        51
    );
    assert_eq!(
        result["observed_host_cohort_bins"]["matched"]
            .as_array()
            .unwrap()[..2],
        [json!(2), json!(1)]
    );
}

#[test]
fn empty_window() {
    let result = delivery(&window(120, []));
    assert_eq!(
        result["nominal_client"]["gaps_including_edges_ns"],
        json!([DURATION])
    );
    assert_eq!(result["conditional_dispositions"]["stall"], "fail");
    assert_eq!(result["conditional_dispositions"]["cadence"], "fail");
    assert_eq!(
        result["conditional_dispositions"]["permanent_drop"],
        "unverified"
    );
}

#[test]
fn stall_limit_at_both_edges_and_inside() {
    let times: Vec<_> = (1..DURATION / GAP).map(|i| i * GAP).collect();
    assert_eq!(
        decisions(&window(120, times.iter().copied()))["stall"],
        "pass"
    );
    for index in [0, 400, times.len() - 1] {
        let mut changed = times.clone();
        changed.remove(index);
        let result = delivery(&window(120, changed));
        assert_eq!(result["nominal_client"]["longest_gap_ns"], GAP * 2);
        assert_eq!(result["conditional_dispositions"]["stall"], "fail");
    }
}

#[test]
fn only_interior_starts_meet_stall_limit() {
    let times = (GAP + 5..DURATION - GAP)
        .step_by((GAP / 2) as usize)
        .chain([DURATION - GAP + 15]);
    let mut data = window(120, times);
    for (bounds, expected) in [
        ([0, 0], "fail"),
        ([20, 20], "fail"),
        ([5, 15], "pass"),
        ([0, 20], "unverified"),
    ] {
        data["client_start_ns"] = json!(bounds);
        assert_eq!(decisions(&data)["stall"], expected);
    }
}

#[test]
fn only_interior_starts_miss_cadence_limit() {
    let times = [3]
        .into_iter()
        .chain((1..7056).map(|i| i * DURATION / 7056))
        .chain([DURATION + 11]);
    let mut data = window(120, times);
    for (bounds, expected) in [
        ([0, 3], "pass"),
        ([4, 11], "fail"),
        ([12, 20], "pass"),
        ([0, 20], "unverified"),
    ] {
        data["client_start_ns"] = json!(bounds);
        let decision = decisions(&data);
        assert_eq!(decision["cadence"], expected);
        assert_eq!(decision["stall"], "pass");
    }
}

#[test]
fn loss_counts_only_confirmed_permanent_drops() {
    let mut data = uniform_window(120);
    reclassify(&mut data, "dropped", 72);
    assert_eq!(decisions(&data)["permanent_drop"], "pass");
    reclassify(&mut data, "dropped", 1);
    assert_eq!(decisions(&data)["permanent_drop"], "fail");
    reclassify(&mut data, "censored", 1);
    assert_eq!(decisions(&data)["permanent_drop"], "unverified");
    data["stage_bins"]["coalesced"] = Value::Null;
    reclassify(&mut data, "unknown", 1);
    let result = delivery(&data);
    assert_eq!(result["conditional_dispositions"]["cadence"], "unverified");
    assert!(result["observed_host_cohort_totals"]["coalesced"].is_null());
    assert_eq!(result["observed_host_cohort_totals"]["dropped"], 73);
}

#[test]
fn missing_and_unqualified_evidence() {
    for (name, value) in [
        ("captured", Value::Null),
        ("first_displays", Value::Null),
        ("trace_losses", json!(1)),
        ("manifest_approved", json!(false)),
        ("measurement_qualified", json!(false)),
    ] {
        let mut data = window(120, [1]);
        data["evidence"][name] = value;
        let result = delivery(&data);
        assert!(result["nominal_client"].is_null());
        for criterion in ["cadence", "stall", "permanent_drop"] {
            assert_eq!(result["conditional_dispositions"][criterion], "unverified");
        }
    }
    let mut data = window(120, [1]);
    data["client_start_ns"] = Value::Null;
    data["stage_bins"]["coalesced"] = Value::Null;
    assert_eq!(
        decisions(&data),
        json!({
            "cadence": "unverified", "stall": "unverified", "permanent_drop": "unverified", "continuity": "pass",
        })
    );
}

#[test]
fn interruption_and_missing_continuity() {
    for (name, value) in [
        ("reconnects", 1),
        ("process_restarts", 1),
        ("observed_ns", DURATION - 1),
    ] {
        let mut data = window(120, [1]);
        data["evidence"][name] = json!(value);
        assert_eq!(decisions(&data)["continuity"], "fail");
        data["evidence"][name] = Value::Null;
        assert!(
            decisions(&data)
                .as_object()
                .unwrap()
                .values()
                .all(|value| value == "unverified")
        );
    }
}

#[test]
fn reject_invalid_ledger_without_echoing_input() {
    let data = window(120, [1, 2]);
    let mut invalid = vec![
        json!({"duration_s": 121}),
        json!({"client_start_ns": [3, 2]}),
        json!({"client_start_ns": [0, u64::MAX]}),
        json!({"private": "private"}),
        json!({"matched": [[0, 1, 0, 2]]}),
        json!({"evidence": null}),
        json!({"matched": [[0, 1, 0, 1], [0, 1, 0, 2]]}),
        json!({"matched": [[0, 0, 0, 2], [0, 1, 0, 2]]}),
        json!({"matched": [[0, 0, 120, 1], [0, 1, 0, 2]]}),
    ];
    for (stage, value) in [
        ("decoded", json!(vec![1; 120])),
        ("encoded", json!([1])),
        ("repeated_displays", json!(vec![1; 120])),
    ] {
        let mut bins = data["stage_bins"].clone();
        bins[stage] = value;
        invalid.push(json!({"stage_bins": bins}));
    }
    for (name, value) in [
        ("manifest_approved", json!(1)),
        ("first_displays", json!(1)),
    ] {
        let mut evidence = data["evidence"].clone();
        evidence[name] = value;
        invalid.push(json!({"evidence": evidence}));
    }
    for number in [
        json!(-1),
        json!(1u128 << 64),
        json!(0.0),
        json!(false),
        json!("private"),
    ] {
        invalid.push(json!({"client_start_ns": [number, 3]}));
    }
    let mut texts: Vec<_> = invalid
        .into_iter()
        .map(|patch| {
            let mut data = data.clone();
            update(&mut data, patch);
            data.to_string()
        })
        .collect();
    texts.push(data.to_string().replacen('{', "{\"duration_s\":120,", 1));
    texts.push(
        data.to_string()
            .replace("\"client_start_ns\":[0,0]", "\"client_start_ns\":[NaN,3]"),
    );
    let mut reversed = window(120, [0, SECOND]);
    reversed["matched"][0][1] = json!(2);
    texts.push(reversed.to_string());
    for text in texts {
        assert!(!rejects(input("delivery", text, &[])).contains("private"));
    }
}

#[test]
fn exact_stage_totals_and_midpoint_at_unsigned_boundary() {
    let mut data = window(120, [0, SECOND]);
    data["stage_bins"]["coalesced"][0] = json!(u64::MAX);
    data["stage_bins"]["coalesced"][1] = json!(u64::MAX);
    let hi = u64::MAX - DURATION;
    data["client_start_ns"] = json!([hi - 1, hi]);
    let result = delivery(&data);
    assert_eq!(
        result["observed_host_cohort_totals"]["coalesced"],
        json!(2 * u128::from(u64::MAX))
    );
    assert_eq!(result["nominal_client"]["start_ns"], hi - 1);
}
