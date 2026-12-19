mod support;

use serde_json::{Value, json};
use support::{MS, has, input, rejects, report, subtract, update, values};

fn example() -> Value {
    serde_json::from_str(include_str!("../calibration-example.json")).unwrap()
}

fn run(data: &Value) -> Value {
    report("calibrate", data, &[])
}

fn audit(data: &Value) -> Value {
    report("calibrate", data, &["--audit"])
}

fn cohort(data: &Value) -> Value {
    report("calibrate", data, &["--cohort"])
}

#[test]
fn published_asymmetric_example_through_both_clis() {
    let data = example();
    let result = audit(&data);
    assert_eq!(result["faults"], json!([]));
    assert_eq!(
        result["frame_mapping"][0]["offset_ns"],
        json!([3 * MS, 6 * MS])
    );
    assert_eq!(result["nominal_rtt_p95_ns"], json!([3 * MS, 3 * MS]));
    assert_eq!(result["client_start_ns"], json!([1013 * MS, 1016 * MS]));
    assert_eq!(
        result["probe_counts"],
        json!({"anchor": 3, "timeout": 1, "holdout": 1})
    );
    assert_eq!(result["holdouts"][0]["compatible"], true);
    let score = report("score", &cohort(&data), &[]);
    assert_eq!(result["score"], score);
    assert_eq!(
        score["all_capture"]["p95"],
        json!({"rank": 1, "lower_ns": 48 * MS, "upper_ns": 51 * MS})
    );
    assert_eq!(score["conditional_latency_disposition"], "unverified");
    assert_eq!(score["reason"], "bounds_straddle_target");
}

#[test]
fn all_dispositions_and_cutoff() {
    let mut data = example();
    values(&mut data["frames"]).extend([
        json!([0, 1, 1011, "dropped", null]),
        json!([0, 2, 1012, "censored", null]),
        json!([1, 0, 1013, "unknown", null]),
    ]);
    data["cohort_size"] = json!(4);
    update(&mut data["manifest"], json!({"e_ns": 501, "cutoff": 1075}));
    let calibrated = cohort(&data);
    assert_eq!(
        calibrated["frames"],
        json!([
            {"stream_epoch": 0, "frame_id": 0, "outcome": "matched", "lower_ns": 48 * MS - 501, "upper_ns": 51 * MS + 501},
            {"stream_epoch": 0, "frame_id": 1, "outcome": "dropped"},
            {"stream_epoch": 0, "frame_id": 2, "outcome": "censored", "lower_ns": 57 * MS - 501},
            {"stream_epoch": 1, "frame_id": 0, "outcome": "unknown"},
        ])
    );
    assert_eq!(report("score", &calibrated, &[]), run(&data)["score"]);
    data["manifest"]["cutoff"] = json!(1074);
    assert!(has(&run(&data)["faults"], "short_drain"));
    let failed = cohort(&data);
    assert_eq!(failed["evidence"]["measurement_qualified"], false);
    assert_eq!(
        failed["frames"]
            .as_array()
            .unwrap()
            .iter()
            .map(|row| row["outcome"].as_str().unwrap())
            .collect::<Vec<_>>(),
        ["unknown", "dropped", "unknown", "unknown"]
    );
}

#[test]
fn unequal_qpc_frequencies_large_origins_outward_rounding() {
    let mut data = example();
    let (h, c) = (2u64.pow(63) + 13, 2u64.pow(61) + 51);
    update(
        &mut data["manifest"],
        json!({
            "host_hz": 3000, "host_origin": h, "client_hz": 7000, "client_origin": c,
            "start": h + 3030, "end": h + 3054, "cutoff": c + 7518,
        }),
    );
    for row in values(&mut data["probes"]) {
        for (index, base, scale) in [(2, h, 3), (5, h, 3), (3, c, 7), (4, c, 7)] {
            if let Some(tick) = row[index].as_u64() {
                row[index] = json!(base + scale * tick);
            }
        }
    }
    data["frames"] = json!([[0, 0, h + 3030, "matched", c + 7449]]);
    let result = run(&data);
    assert_eq!(
        result["score"]["all_capture"]["p95"],
        json!({"rank": 1, "lower_ns": 48_142_857, "upper_ns": 51_142_858})
    );
    assert!(!result.to_string().contains(&h.to_string()));
}

#[test]
fn drift_and_read_error_intersection() {
    let mut data = example();
    update(
        &mut data["manifest"],
        json!({"b_ns": 100, "e_ns": 200, "rho_ppb": 1_000_000, "max_width_ns": 4 * MS, "cutoff": 1075}),
    );
    let result = audit(&data);
    assert_eq!(result["faults"], json!([]));
    assert_eq!(
        result["frame_mapping"][0]["offset_ns"],
        json!([2_993_900, 6_010_100])
    );
    assert_eq!(
        result["score"]["all_capture"]["p95"],
        json!({"rank": 1, "lower_ns": 47_989_700, "upper_ns": 51_006_300})
    );
    data["probes"][3][3] = json!(1024);
    data["probes"][3][4] = json!(1026);
    assert_eq!(audit(&data)["frame_mapping"][0]["rows"], json!([0, 3]));
}

#[test]
fn monotonic_only_and_padding() {
    let mut data = example();
    update(
        &mut data["manifest"],
        json!({"rho_ppb": null, "cutoff": 1076, "max_width_ns": 19 * MS}),
    );
    data["evidence"]["rate_justified"] = json!(false);
    let result = audit(&data);
    assert_eq!(result["faults"], json!([]));
    assert_eq!(
        result["frame_mapping"][0]["offset_ns"],
        json!([-3 * (MS as i64), 16 * (MS as i64)])
    );
    assert_eq!(
        result["score"]["all_capture"]["p95"],
        json!({"rank": 1, "lower_ns": 38 * MS, "upper_ns": 57 * MS})
    );
    // Padding excludes the probe ending only 1 ms before capture.
    data["probes"][1] = json!([2, "ok", 1005, 1011, 1012, 1009]);
    update(
        &mut data["manifest"],
        json!({"b_ns": 600_000, "max_width_ns": 21 * MS, "cutoff": 1077}),
    );
    let result = audit(&data);
    let detail = &result["frame_mapping"][0];
    assert_eq!(detail["offset_ns"], json!([-3_600_000, 16_600_000]));
    assert_eq!(detail["rows"], json!([0, 3]));
}

#[test]
fn holdout_never_tightens_fit_and_checks_both_ends() {
    let mut data = example();
    data["probes"][2][3] = json!(1016);
    data["probes"][2][4] = json!(1020);
    assert_eq!(run(&data)["start"]["offset_ns"], json!([3 * MS, 6 * MS]));
    for (first, last) in [(1014, 1020), (1016, 1023)] {
        data["probes"][2][3] = json!(first);
        data["probes"][2][4] = json!(last);
        let result = run(&data);
        assert!(has(&result["faults"], "holdout_failed"));
        assert_eq!(result["holdouts"][0]["compatible"], false);
        assert_eq!(result["score"]["outcome_counts"]["unknown"], 1);
    }
}

#[test]
fn rejections_and_discontinuity() {
    let mut data = example();
    let duplicate = data["probes"][0].clone();
    values(&mut data["probes"]).extend([
        json!([7, "ambiguous", 1000, 0, 1, 1001]),
        json!([8, "invalid", null, null, null, null]),
        duplicate,
    ]);
    let result = run(&data);
    assert_eq!(result["probe_counts"]["duplicate"], 2);
    let status = result["probe_status"].as_array().unwrap();
    assert_eq!(
        status[status.len() - 3..],
        [json!("ambiguous"), json!("invalid"), json!("duplicate")]
    );
    assert!(has(&result["faults"], "probe_coverage"));
    assert!(result["client_start_ns"].is_null());
    let mut data = example();
    data["probes"][2][3] = json!(1019);
    data["probes"][2][4] = json!(1018);
    let result = run(&data);
    assert!(has(&result["faults"], "clock_order"));
    assert!(has(&result["faults"], "missing_holdout"));
}

#[test]
fn clock_fault_far_outside_frame_neighborhood() {
    let mut data = example();
    values(&mut data["probes"]).push(json!([7, "ok", 5000, 5000, 5001, 5004]));
    assert!(has(&run(&data)["faults"], "inconsistent_clocks"));
    data["manifest"]["rho_ppb"] = Value::Null;
    let last = values(&mut data["probes"]).last_mut().unwrap();
    last[3] = json!(500);
    last[4] = json!(501);
    assert!(has(&run(&data)["faults"], "inconsistent_clocks"));
}

#[test]
fn interior_drain_gap_even_with_bracketed_window() {
    let mut data = example();
    data["manifest"]["max_gap_ns"] = json!(40 * MS);
    let result = run(&data);
    assert!(!has(&result["faults"], "window_mapping"));
    assert!(has(&result["faults"], "probe_coverage"));
    assert_eq!(result["score"]["evidence"]["measurement_qualified"], false);
}

#[test]
fn distant_tail_cannot_hide_a_cutoff_gap() {
    let mut data = example();
    data["manifest"]["cutoff"] = json!(4000);
    values(&mut data["probes"]).push(json!([7, "ok", 5000, 5006, 5007, 5004]));
    assert!(has(&run(&data)["faults"], "probe_coverage"));
}

#[test]
fn coverage_includes_exact_gap_boundary() {
    let mut data = example();
    data["manifest"]["max_gap_ns"] = json!(64 * MS);
    assert_eq!(run(&data)["faults"], json!([]));
    subtract(&mut data["manifest"]["max_gap_ns"], 1);
    assert!(has(&run(&data)["faults"], "probe_coverage"));
}

#[test]
fn negative_latency_and_floor() {
    let mut data = example();
    data["frames"][0][4] = json!(1014);
    assert_eq!(cohort(&data)["frames"][0]["lower_ns"], 0);
    data["frames"][0][4] = json!(1012);
    let result = run(&data);
    assert!(has(&result["faults"], "negative_latency"));
    assert_eq!(
        result["score"]["conditional_latency_disposition"],
        "unverified"
    );
}

#[test]
fn evidence_and_width_gates() {
    for key in example()["evidence"].as_object().unwrap().keys() {
        let mut data = example();
        data["frames"][0][4] = json!(1062);
        data["evidence"][key] = json!(false);
        assert_eq!(
            run(&data)["score"]["conditional_latency_disposition"],
            "unverified"
        );
    }
    let mut data = example();
    subtract(&mut data["manifest"]["max_width_ns"], 1);
    assert!(has(&run(&data)["faults"], "excess_width"));
    let mut data = example();
    data["cohort_size"] = Value::Null;
    assert_eq!(run(&data)["score"]["reason"], "cohort_size_unknown");
}

#[test]
fn invalid_inputs() {
    let data = example();
    let text = data.to_string();
    let mut invalid = vec![
        "[".into(),
        text.replace("\"host_hz\":1000", "\"host_hz\":1000,\"host_hz\":1"),
    ];
    for patch in [
        json!({"private-key-example": 123}),
        json!({"cohort_size": 0}),
        json!({"cohort_size": 2, "frames": [data["frames"][0], data["frames"][0]]}),
        json!({"probes": (0..201).map(|i| json!([i, "ok", 1000, 1006, 1007, 1004])).collect::<Vec<_>>()}),
    ] {
        let mut changed = data.clone();
        update(&mut changed, patch);
        invalid.push(changed.to_string());
    }
    for (key, value) in [
        ("rho_ppb", json!(-1)),
        ("rho_ppb", json!(1_000_000_000)),
        ("rho_ppb", json!(true)),
        ("e_ns", json!(1.0)),
        ("b_ns", json!(1u128 << 64)),
        ("start", json!(1011)),
        ("end", json!(1010)),
        ("host_hz", json!(0)),
        ("holdout_every", json!(1)),
    ] {
        let mut changed = data.clone();
        changed["manifest"][key] = value;
        invalid.push(changed.to_string());
    }
    for probe in [
        json!([1, "ok", 0, 0, null, 1]),
        json!([true, "ok", 0, 0, 0, 1]),
        json!(["secret"]),
    ] {
        let mut changed = data.clone();
        changed["probes"] = json!([probe]);
        invalid.push(changed.to_string());
    }
    for row in [
        json!([0, 0, 1018, "unknown", null]),
        json!([0, 0, 1010, "matched", 1075]),
        json!([0, 0, 1010, "dropped", 1064]),
        json!([0, 0, 1010, "matched", false]),
    ] {
        let mut changed = data.clone();
        changed["frames"] = json!([row]);
        invalid.push(changed.to_string());
    }
    for bad in invalid {
        assert_eq!(
            rejects(input("calibrate", bad, &[])),
            "Invalid calibration file. Check the schema, limits and ledger.\n"
        );
    }
}

#[test]
fn synthetic_hour() {
    let mut data = example();
    let (start, end) = (1000u64, 3_601_000u64);
    update(
        &mut data["manifest"],
        json!({
            "start": start, "end": end, "drain_ns": 2000 * MS, "cutoff": end + 2001,
            "cadence_ns": 100 * MS, "max_gap_ns": 300 * MS, "holdout_every": 5,
        }),
    );
    data["probes"] = (0..end + 2301)
        .step_by(100)
        .enumerate()
        .map(|(i, time)| json!([i + 1, "ok", time, time + 1, time + 2, time + 3]))
        .collect();
    data["frames"] = (0..216_000)
        .map(|i| {
            let h = start + i * 1000 / 60;
            json!([0, i, h, "matched", h + 12])
        })
        .collect();
    data["cohort_size"] = json!(216_000);
    let result = run(&data);
    assert_eq!(result["faults"], json!([]));
    assert_eq!(
        result["score"]["all_capture"],
        json!({
            "sample_size": 216_000,
            "p95": {"rank": 205_200, "lower_ns": 11 * MS, "upper_ns": 13 * MS},
        })
    );
    assert_eq!(result["score"]["conditional_latency_disposition"], "pass");
}

#[test]
fn rescaling_to_near_unsigned_limit_preserves_exact_mapping() {
    let mut data = example();
    let expected = audit(&data);
    let scale = 16_000_000_000_000_000u64;
    let rescale = |value: &mut Value| {
        if let Some(tick) = value.as_u64() {
            *value = json!(tick * scale);
        }
    };
    for key in ["host_hz", "client_hz", "start", "end", "cutoff"] {
        rescale(&mut data["manifest"][key]);
    }
    for row in values(&mut data["probes"]) {
        for value in &mut values(row)[2..] {
            rescale(value);
        }
    }
    rescale(&mut data["frames"][0][2]);
    rescale(&mut data["frames"][0][4]);
    assert_eq!(audit(&data), expected);
}

#[test]
fn audit_and_cohort_are_mutually_exclusive() {
    rejects(input(
        "calibrate",
        example().to_string(),
        &["--audit", "--cohort"],
    ));
}

#[test]
#[ignore = "full 120 Hz hour characterization; run explicitly"]
fn synthetic_120hz_hour_cohort() {
    let mut data = example();
    let (start, end) = (120_000u64, 432_120_000u64);
    update(
        &mut data["manifest"],
        json!({
            "host_hz": 120_000, "client_hz": 120_000,
            "start": start, "end": end, "drain_ns": 2000 * MS, "cutoff": end + 240_120,
            "cadence_ns": 100 * MS, "max_gap_ns": 300 * MS, "holdout_every": 5,
        }),
    );
    data["probes"] = (0..end + 276_120)
        .step_by(12_000)
        .enumerate()
        .map(|(i, time)| json!([i + 1, "ok", time, time + 120, time + 240, time + 360]))
        .collect();
    data["frames"] = (0..432_000)
        .map(|id| {
            let h = start + id * 1000;
            json!([0, id, h, "matched", h + 1440])
        })
        .collect();
    data["cohort_size"] = json!(432_000);
    let result = cohort(&data);
    assert_eq!(result["frames"].as_array().unwrap().len(), 432_000);
    for i in [0, 215_999, 431_999] {
        assert_eq!(
            result["frames"][i],
            json!({
                "stream_epoch": 0, "frame_id": i, "outcome": "matched",
                "lower_ns": 11 * MS, "upper_ns": 13 * MS,
            })
        );
    }
    assert_eq!(result["evidence"]["measurement_qualified"], true);
}
