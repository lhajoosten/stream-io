mod support;
use serde_json::{Value, json};
use support::{SECOND, input, rejects, report, values, window};

fn fixture() -> Value {
    let times = (0..120 * 120).map(|id| id * SECOND / 120);
    let slots: Vec<_> = (0..120 * 120).map(|id| json!([0, id])).collect();
    json!({
        "profile": {"width": 2560, "height": 1440, "fps": 120,
            "output_hz": 120, "bitrate_mbps": 60, "fallback": false},
        "delivery": window(120, times),
        "schedule": {"qualified": true, "slots": slots},
        "motion": {"continuous": true, "unplanned_interruptions": 0},
    })
}
fn score(data: &Value, rate: &str) -> Value {
    report("delivery-1440p120", data, &[rate])
}
fn reject(data: &Value) {
    rejects(input("delivery-1440p120", data.to_string(), &["60"]));
}

#[test]
fn full_window_and_profile_are_scored_independently() {
    let mut data = fixture();
    for rate in ["60", "120"] {
        data["profile"]["bitrate_mbps"] = json!(rate.parse::<u64>().unwrap());
        let result = score(&data, rate);
        assert_eq!(result["profile_disposition"], "pass");
        assert_eq!(result["timing"]["cadence"], "pass");
        assert_eq!(result["timing"]["pacing"], "pass");
        assert_eq!(result["timing"]["motion_gap"], "pass");
        assert_eq!(result["scheduled_opportunities"]["disposition"], "pass");
    }
    let result = score(&data, "60");
    assert_eq!(result["profile_disposition"], "fail");
    assert!(result["timing"].is_null());
    data["profile"]["fallback"] = json!(true);
    assert_eq!(score(&data, "120")["profile_disposition"], "fail");
    data["profile"]["fallback"] = Value::Null;
    assert_eq!(score(&data, "120")["profile_disposition"], "unverified");
}

#[test]
fn missing_opportunities_are_not_inferred_from_displays() {
    let mut data = fixture();
    for i in 0..14 {
        data["schedule"]["slots"][i] = Value::Null;
    }
    assert_eq!(
        score(&data, "60")["scheduled_opportunities"]["disposition"],
        "pass"
    );
    data["schedule"]["slots"][14] = Value::Null;
    assert_eq!(
        score(&data, "60")["scheduled_opportunities"]["disposition"],
        "fail"
    );
    data["schedule"]["qualified"] = json!(false);
    let result = score(&data, "60");
    assert!(result["scheduled_opportunities"].is_null());
    assert_eq!(result["timing"]["cadence"], "pass");
}

#[test]
fn unique_fps_and_gap_boundaries() {
    let mut data = fixture();
    data["schedule"]["slots"] = Value::Null;
    // Remove 60 first displays: exactly 119.5 per second.
    for _ in 0..60 {
        values(&mut data["delivery"]["matched"]).pop();
    }
    data["delivery"]["evidence"]["captured"] = json!(14340);
    data["delivery"]["evidence"]["first_displays"] = json!(14340);
    data["delivery"]["stage_bins"]["encoded"][119] = json!(60);
    data["delivery"]["stage_bins"]["decoded"][119] = json!(60);
    let result = score(&data, "60");
    assert_eq!(result["timing"]["cadence"], "pass");
    assert_eq!(result["timing"]["motion_gap"], "fail");
    values(&mut data["delivery"]["matched"]).pop();
    data["delivery"]["evidence"]["captured"] = json!(14339);
    data["delivery"]["evidence"]["first_displays"] = json!(14339);
    data["delivery"]["stage_bins"]["encoded"][119] = json!(59);
    data["delivery"]["stage_bins"]["decoded"][119] = json!(59);
    assert_eq!(score(&data, "60")["timing"]["cadence"], "fail");
}

#[test]
fn missing_and_interrupted_evidence_cannot_pass() {
    let mut data = fixture();
    for (field, value) in [
        ("trace_losses", json!(1)),
        ("measurement_qualified", json!(false)),
        ("reconnects", json!(1)),
    ] {
        let mut candidate = data.clone();
        candidate["delivery"]["evidence"][field] = value;
        let result = score(&candidate, "60");
        assert!(result["timing"].is_null());
        assert!(result["scheduled_opportunities"].is_null());
    }
    for motion in [
        json!({"continuous": false, "unplanned_interruptions": 0}),
        json!({"continuous": true, "unplanned_interruptions": null}),
        json!({"continuous": true, "unplanned_interruptions": 1}),
    ] {
        let mut candidate = data.clone();
        candidate["motion"] = motion;
        assert!(score(&candidate, "60")["timing"].is_null());
    }
    data["delivery"]["client_start_ns"] = json!([0, 1]);
    assert!(score(&data, "60")["timing"].is_null());
}

#[test]
fn malformed_slot_ledgers_and_cli_are_rejected() {
    let mut data = fixture();
    data["schedule"]["slots"][1] = json!([0, 0]);
    reject(&data);
    data["schedule"]["slots"][1] = json!([0, 999999]);
    reject(&data);
    values(&mut data["schedule"]["slots"]).pop();
    reject(&data);
    rejects(input("delivery-1440p120", fixture().to_string(), &["61"]));
    rejects(input("delivery-1440p120", "{\"x\":1,\"x\":2}", &["60"]));
}

#[test]
fn exact_p99_interval_threshold_uses_rational_120_hz_period() {
    let mut data = fixture();
    for id in (1..14400).step_by(2) {
        let stamp = &mut data["delivery"]["matched"][id][3];
        *stamp = json!(stamp.as_u64().unwrap() + 1_999_999);
    }
    assert_eq!(score(&data, "60")["timing"]["pacing"], "pass");
    for id in (1..14400).step_by(2) {
        let stamp = &mut data["delivery"]["matched"][id][3];
        *stamp = json!(stamp.as_u64().unwrap() + 2);
    }
    assert_eq!(score(&data, "60")["timing"]["pacing"], "fail");
}

#[test]
fn gap_limit_includes_the_start_edge() {
    let mut data = fixture();
    data["schedule"]["slots"] = Value::Null;
    values(&mut data["delivery"]["matched"]).drain(..6);
    for count in ["captured", "first_displays"] {
        data["delivery"]["evidence"][count] = json!(14394);
    }
    for stage in ["encoded", "decoded"] {
        data["delivery"]["stage_bins"][stage][0] = json!(114);
    }
    assert_eq!(score(&data, "60")["timing"]["motion_gap"], "pass");
    values(&mut data["delivery"]["matched"]).remove(0);
    for count in ["captured", "first_displays"] {
        data["delivery"]["evidence"][count] = json!(14393);
    }
    for stage in ["encoded", "decoded"] {
        data["delivery"]["stage_bins"][stage][0] = json!(113);
    }
    assert_eq!(score(&data, "60")["timing"]["motion_gap"], "fail");
}

#[test]
fn outside_capture_and_drain_use_the_client_window() {
    let mut data = fixture();
    let first = values(&mut data["delivery"]["matched"]).remove(0);
    values(&mut data["delivery"]["other_first_displays"])
        .push(json!([first[0], first[1], first[3]]));
    data["delivery"]["evidence"]["captured"] = json!(14399);
    for stage in ["encoded", "decoded"] {
        data["delivery"]["stage_bins"][stage][0] = json!(119);
    }
    let result = score(&data, "60");
    assert_eq!(result["timing"]["unique"], 14400);
    assert_eq!(result["scheduled_opportunities"]["missed"], 0);
    data["delivery"]["matched"][14398][3] = json!(120 * SECOND);
    data["schedule"]["slots"][14399] = Value::Null;
    assert_eq!(score(&data, "60")["timing"]["unique"], 14399);
}

#[test]
fn censored_capture_blocks_decisions() {
    let mut data = fixture();
    let last = values(&mut data["delivery"]["matched"]).pop().unwrap();
    values(&mut data["delivery"]["censored"]).push(json!([last[0], last[1], last[2]]));
    data["delivery"]["evidence"]["first_displays"] = json!(14399);
    data["schedule"]["slots"][14399] = Value::Null;
    let result = score(&data, "60");
    assert!(result["timing"].is_null());
    assert!(result["scheduled_opportunities"].is_null());
}

#[test]
fn stable_uncertain_window_and_mixed_gap_verdict() {
    let mut data = fixture();
    for row in values(&mut data["delivery"]["matched"]) {
        row[3] = json!(row[3].as_u64().unwrap() + 1_000_000);
    }
    data["delivery"]["client_start_ns"] = json!([0, 500_000]);
    let result = score(&data, "60");
    assert_eq!(result["timing"]["cadence"], "pass");
    assert_eq!(result["timing"]["motion_gap"], "pass");
    assert_eq!(result["scheduled_opportunities"]["disposition"], "pass");

    let mut data = fixture();
    data["schedule"]["slots"] = Value::Null;
    values(&mut data["delivery"]["matched"]).drain(..6);
    data["delivery"]["matched"][0][3] = json!(50_000_001);
    for count in ["captured", "first_displays"] {
        data["delivery"]["evidence"][count] = json!(14394);
    }
    for stage in ["encoded", "decoded"] {
        data["delivery"]["stage_bins"][stage][0] = json!(114);
    }
    data["delivery"]["client_start_ns"] = json!([0, 1]);
    let result = score(&data, "60");
    assert_eq!(result["timing"]["motion_gap"], "unverified");
    assert_eq!(result["timing"]["longest_gap_min_ns"], 50_000_000);
    assert_eq!(result["timing"]["longest_gap_max_ns"], 50_000_001);
}

#[test]
fn outside_only_credits_cannot_establish_delivery() {
    let mut data = fixture();
    let rows = std::mem::take(values(&mut data["delivery"]["matched"]));
    data["delivery"]["other_first_displays"] = json!(
        rows.iter()
            .map(|r| json!([r[0], r[1], r[3]]))
            .collect::<Vec<_>>()
    );
    data["delivery"]["evidence"]["captured"] = json!(0);
    for stage in ["encoded", "decoded"] {
        data["delivery"]["stage_bins"][stage] = json!(vec![0; 120]);
    }
    reject(&data);
    data["schedule"]["slots"] = Value::Null;
    assert!(score(&data, "60")["timing"].is_null());
}
