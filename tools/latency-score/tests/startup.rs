mod support;

use serde_json::{Value, json};
use support::{input, rejects, report};

fn attempt(id: u64) -> Value {
    json!({"id": id, "group": if id.is_multiple_of(2) { "cold" } else { "warm" },
        "outcome": "success", "approval": "required", "single_clock": true, "saved_pair": true,
        "display_qualified": true, "unexpected_retries": 0, "unexpected_timeouts": 0,
        "markers": {"connect": 0, "discovery": 100, "tcp": 200, "authentication": 300,
            "approval_start": 400, "approval_end": 1_000_000_400, "helper": 1_000_000_500,
            "decode": 1_000_000_600, "display": 1_500_000_000, "end": 1_500_000_000}})
}
fn fixture() -> Value {
    json!({"bitrate_mbps": 60, "scope": "simulated", "attempts": (0..20).map(attempt).collect::<Vec<_>>()})
}
fn score(data: &Value) -> Value {
    report("startup-1440p120", data, &["60"])
}

#[test]
fn success_reports_stages_wall_human_and_group_percentiles() {
    let result = score(&fixture());
    assert_eq!(result["conditional_result"], "pass");
    assert_eq!(result["cold"]["attempts"], 10);
    assert_eq!(result["warm"]["attempts"], 10);
    assert_eq!(result["combined"]["p95_ns"], 500_000_000);
    assert_eq!(result["attempts"][0]["wall_ns"], 1_500_000_000u64);
    assert_eq!(result["attempts"][0]["human_approval_ns"], 1_000_000_000u64);
    assert_eq!(result["attempts"][0]["stages"]["discovery_ns"], 100);
    assert_eq!(result["hardware_acceptance"], "unverified");
}
#[test]
fn delayed_discovery_and_slow_startup_preserve_nearest_rank() {
    let mut data = fixture();
    for i in 0..2 {
        let m = &mut data["attempts"][i]["markers"];
        for name in [
            "discovery",
            "tcp",
            "authentication",
            "approval_start",
            "approval_end",
            "helper",
            "decode",
            "display",
            "end",
        ] {
            m[name] = json!(m[name].as_u64().unwrap() + 2_000_000_000);
        }
    }
    let result = score(&data);
    assert_eq!(
        result["attempts"][0]["stages"]["discovery_ns"],
        2_000_000_100u64
    );
    assert_eq!(result["combined"]["p95_ns"], 2_500_000_000u64);
    assert_eq!(result["conditional_result"], "fail");
}
#[test]
fn denial_timeout_retries_and_missing_evidence_are_retained() {
    let mut data = fixture();
    data["attempts"][0]["outcome"] = json!("denied");
    data["attempts"][0]["markers"]["display"] = Value::Null;
    data["attempts"][1]["outcome"] = json!("timeout");
    data["attempts"][1]["markers"]["display"] = Value::Null;
    data["attempts"][2]["unexpected_retries"] = json!(1);
    data["attempts"][3]["markers"]["discovery"] = Value::Null;
    let result = score(&data);
    assert_eq!(result["conditional_result"], "fail");
    assert_eq!(result["combined"]["scored"], 17);
    assert_eq!(result["attempts"][0]["outcome"], "denied");
    assert_eq!(result["attempts"][1]["outcome"], "timeout");
    assert!(
        result["attempts"][3]["gaps"]
            .as_array()
            .unwrap()
            .contains(&json!("discovery"))
    );
}
#[test]
fn incomplete_clock_and_approval_never_become_zero() {
    let mut data = fixture();
    data["attempts"][0]["approval"] = json!("unknown");
    data["attempts"][1]["single_clock"] = json!(false);
    data["attempts"][2]["display_qualified"] = json!(false);
    let result = score(&data);
    assert_eq!(result["conditional_result"], "unverified");
    assert!(result["attempts"][0]["adjusted_ns"].is_null());
    assert!(result["attempts"][1]["wall_ns"].is_null());
    assert!(result["attempts"][2]["stages"]["first_qualified_display_ns"].is_null());
    data["attempts"][0]["approval"] = json!("not_required");
    data["attempts"][0]["markers"]["approval_start"] = Value::Null;
    data["attempts"][0]["markers"]["approval_end"] = Value::Null;
    assert_eq!(score(&data)["attempts"][0]["adjusted_ns"], 1_500_000_000u64);
}
#[test]
fn invalid_inputs_and_extra_arguments_are_rejected() {
    let mut data = fixture();
    data["attempts"][1]["id"] = json!(0);
    rejects(input("startup-1440p120", data.to_string(), &["60"]));
    data = fixture();
    data["attempts"][0]["markers"]["discovery"] = json!(201);
    rejects(input("startup-1440p120", data.to_string(), &["60"]));
    rejects(input("startup-1440p120", fixture().to_string(), &["120"]));
    rejects(input("startup-1440p120", "{\"x\":1,\"x\":2}", &["60"]));
    let error = rejects(input(
        "startup-1440p120",
        fixture().to_string(),
        &["60", "extra"],
    ));
    assert!(error.starts_with("Usage:"));
}

#[test]
fn missing_attempts_do_not_make_a_sample_percentile_decisive() {
    let mut data = fixture();
    let m = &mut data["attempts"][0]["markers"];
    for name in [
        "discovery",
        "tcp",
        "authentication",
        "approval_start",
        "approval_end",
        "helper",
        "decode",
        "display",
        "end",
    ] {
        m[name] = json!(m[name].as_u64().unwrap() + 2_000_000_000);
    }
    for i in 1..20 {
        data["attempts"][i]["markers"]["discovery"] = Value::Null;
    }
    let result = score(&data);
    assert_eq!(result["combined"]["p95_ns"], 2_500_000_000u64);
    assert_eq!(result["conditional_result"], "unverified");
}

#[test]
fn exact_limit_and_profiles_are_independent() {
    let mut data = fixture();
    data["bitrate_mbps"] = json!(120);
    for row in data["attempts"].as_array_mut().unwrap() {
        row["markers"]["display"] = json!(3_000_000_000u64);
        row["markers"]["end"] = json!(3_000_000_000u64);
    }
    let result = report("startup-1440p120", &data, &["120"]);
    assert_eq!(result["combined"]["p95_ns"], 2_000_000_000u64);
    assert_eq!(result["conditional_result"], "pass");
    data["attempts"].as_array_mut().unwrap().pop();
    assert_eq!(
        report("startup-1440p120", &data, &["120"])["conditional_result"],
        "unverified"
    );
}

#[test]
fn undersized_sample_cannot_fail_on_percentile() {
    let mut data = fixture();
    let rows = data["attempts"].as_array_mut().unwrap();
    rows.truncate(1);
    rows[0]["markers"]["display"] = json!(4_000_000_000u64);
    rows[0]["markers"]["end"] = json!(4_000_000_000u64);
    let result = score(&data);
    assert_eq!(result["combined"]["p95_ns"], 3_000_000_000u64);
    assert_eq!(result["conditional_result"], "unverified");
}

#[test]
fn single_group_sample_cannot_fail_on_percentile() {
    let mut data = fixture();
    for row in data["attempts"].as_array_mut().unwrap() {
        row["group"] = json!("cold");
        row["markers"]["display"] = json!(4_000_000_000u64);
        row["markers"]["end"] = json!(4_000_000_000u64);
    }
    let result = score(&data);
    assert_eq!(result["combined"]["p95_ns"], 3_000_000_000u64);
    assert_eq!(result["conditional_result"], "unverified");
}

#[test]
fn short_samples_still_fail_for_retries_timeouts_and_denial() {
    for failure in ["retry", "timeout_count", "timeout", "denied"] {
        let mut data = fixture();
        let rows = data["attempts"].as_array_mut().unwrap();
        rows.truncate(1);
        match failure {
            "retry" => rows[0]["unexpected_retries"] = json!(1),
            "timeout_count" => rows[0]["unexpected_timeouts"] = json!(1),
            "timeout" | "denied" => {
                rows[0]["outcome"] = json!(failure);
                rows[0]["markers"]["display"] = Value::Null;
            }
            _ => unreachable!(),
        }
        assert_eq!(score(&data)["conditional_result"], "fail", "{failure}");
    }
}
