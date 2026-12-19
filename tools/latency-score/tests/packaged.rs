mod support;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::fs;
use support::{SECOND, Scratch, cli, output_json, window};

fn digest(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}
fn fixture(dir: &Scratch) -> Value {
    let keys = [
        "representative_gameplay",
        "video_active",
        "hardware_encode",
        "hardware_decode",
        "paired",
        "authenticated",
        "encrypted_media_and_control",
        "unauthorized_rejected",
        "audio_started",
        "audio_sustained",
        "audio_audible",
        "audio_stopped",
        "input_active",
        "key_press_release",
        "mouse_press_release",
        "mouse_motion",
        "disconnect_cleanup",
        "host_teardown",
        "client_teardown",
    ];
    let attestations = [
        "manifest_approved",
        "conditions_as_declared",
        "markers_qualified",
        "clock_qualified",
        "dropout_method_recorded",
        "resource_trends_recorded",
    ];
    let flags = |keys: &[&str]| {
        keys.iter()
            .map(|key| ((*key).to_owned(), json!(true)))
            .collect::<serde_json::Map<_, _>>()
    };
    let conditions = [
        "manifest",
        "machines",
        "drivers",
        "topology",
        "workload",
        "display",
        "codec",
        "protocol",
        "procedure",
    ]
    .iter()
    .map(|key| ((*key).to_owned(), json!(digest(key.as_bytes()))))
    .collect::<serde_json::Map<_, _>>();
    let count = 120 * 120;
    let delivery = json!({"profile": {"width":2560,"height":1440,"fps":120,"output_hz":120,"bitrate_mbps":60,"fallback":false},
        "delivery": window(120, (0..count).map(|i| i * SECOND / 120)),
        "schedule": {"qualified":true,"slots":(0..count).map(|i| json!([0,i])).collect::<Vec<_>>()},
        "motion":{"continuous":true,"unplanned_interruptions":0}});
    let frames: Vec<_> = (0..count).map(|i| json!({"stream_epoch":0,"frame_id":i,"outcome":"matched","lower_ns":0,"upper_ns":0})).collect();
    let cohort = json!({"cohort_size":count,"frames":frames,"evidence":{"manifest_approved":true,"measurement_qualified":true,"completeness_limits_met":true}});
    let mut summary = json!({"scope":"simulated","attempt":1,"operator":1,"revision":"a".repeat(40),
        "mode":{"width":2560,"height":1440,"fps":120},
        "limits":{"min_fps_tenths":1195,"max_gap_ns":50000000,"max_missed_per_thousand":1,"p99_deviation_ns":2000000,"p95_latency_ns":30000000,"p99_latency_ns":50000000},
        "conditions":conditions,"artifacts":{"raw":"1".repeat(64),"calibration":"2".repeat(64),"delivery":null,"cohort":null},
        "counts":{"observed_ns":120*SECOND,"reconnects":0,"process_restarts":0,"interruptions":0,"crashes":0,"audio_dropouts":0,"valid_probes":3,"timing_error_ns":0},
        "observations":flags(&keys),"attestations":flags(&attestations),
        "package":{"host_revision":"a".repeat(40),"laptop_revision":"a".repeat(40),"host_installer":"b".repeat(64),"laptop_installer":"b".repeat(64)},"qualification_record":null});
    for (name, data) in [("delivery", delivery), ("cohort", cohort)] {
        let bytes = serde_json::to_vec(&data).unwrap();
        summary["artifacts"][name] = json!(digest(&bytes));
        fs::write(dir.join(&format!("{name}.json")), bytes).unwrap();
    }
    fs::write(dir.join("run.json"), serde_json::to_vec(&summary).unwrap()).unwrap();
    summary
}
fn run(dir: &Scratch) -> Value {
    output_json(cli([
        "packaged-1440p120".as_ref(),
        dir.join("").as_os_str(),
        "60".as_ref(),
    ]))
}
fn write(dir: &Scratch, summary: &Value) {
    fs::write(dir.join("run.json"), serde_json::to_vec(summary).unwrap()).unwrap();
}
#[test]
fn short_run_is_retained_and_baseline_absence_is_explicit() {
    let dir = Scratch::new();
    fixture(&dir);
    let report = run(&dir);
    assert_eq!(report["candidate"]["conditional_result"], "fail");
    assert!(
        report["candidate"]["failed"]
            .as_array()
            .unwrap()
            .contains(&json!("short_run"))
    );
    assert_eq!(report["comparison"]["gaps"], json!(["baseline_absent"]));
    assert_eq!(report["hardware_acceptance"], "unverified");
}
#[test]
fn package_and_clock_conflicts_are_visible() {
    let dir = Scratch::new();
    let mut summary = fixture(&dir);
    summary["package"]["laptop_installer"] = json!("c".repeat(64));
    summary["attestations"]["clock_qualified"] = json!(false);
    write(&dir, &summary);
    let report = run(&dir);
    assert!(
        report["candidate"]["failed"]
            .as_array()
            .unwrap()
            .contains(&json!("package.installer_mismatch"))
    );
    assert!(
        report["candidate"]["unverified"]
            .as_array()
            .unwrap()
            .contains(&json!("clock_qualified"))
    );
}
#[test]
fn mismatched_input_is_not_scored_and_bad_schema_is_rejected() {
    let dir = Scratch::new();
    let mut summary = fixture(&dir);
    summary["artifacts"]["cohort"] = json!("f".repeat(64));
    write(&dir, &summary);
    let report = run(&dir);
    assert!(report["candidate"]["latency"].is_null());
    assert!(
        report["candidate"]["unverified"]
            .as_array()
            .unwrap()
            .contains(&json!("cohort_digest_mismatch"))
    );
    summary["extra"] = json!(true);
    write(&dir, &summary);
    support::rejects(cli([
        "packaged-1440p120".as_ref(),
        dir.join("").as_os_str(),
        "60".as_ref(),
    ]));
}
#[test]
fn mixed_profile_and_silent_fallback_fail() {
    let dir = Scratch::new();
    let mut summary = fixture(&dir);
    let mut delivery: Value =
        serde_json::from_slice(&fs::read(dir.join("delivery.json")).unwrap()).unwrap();
    delivery["profile"]["bitrate_mbps"] = json!(120);
    delivery["profile"]["fallback"] = json!(true);
    let raw = serde_json::to_vec(&delivery).unwrap();
    fs::write(dir.join("delivery.json"), &raw).unwrap();
    summary["artifacts"]["delivery"] = json!(digest(&raw));
    write(&dir, &summary);
    let report = run(&dir);
    assert_eq!(
        report["candidate"]["delivery"]["profile_disposition"],
        "fail"
    );
    assert!(
        report["candidate"]["failed"]
            .as_array()
            .unwrap()
            .contains(&json!("profile"))
    );
}

#[test]
fn conflicting_frame_outcomes_prevent_measurement_promotion() {
    let dir = Scratch::new();
    let mut summary = fixture(&dir);
    let mut cohort: Value =
        serde_json::from_slice(&fs::read(dir.join("cohort.json")).unwrap()).unwrap();
    cohort["frames"][0] = json!({"stream_epoch":0,"frame_id":0,"outcome":"dropped"});
    let raw = serde_json::to_vec(&cohort).unwrap();
    fs::write(dir.join("cohort.json"), &raw).unwrap();
    summary["artifacts"]["cohort"] = json!(digest(&raw));
    write(&dir, &summary);
    let report = run(&dir);
    let gaps = report["candidate"]["unverified"].as_array().unwrap();
    assert!(gaps.contains(&json!("frame_mismatch")));
    assert!(gaps.contains(&json!("latency")));
}

#[test]
fn baseline_requires_qualification_and_distinct_evidence() {
    let candidate = Scratch::new();
    let baseline = Scratch::new();
    fixture(&candidate);
    fixture(&baseline);
    let report = output_json(cli([
        "packaged-1440p120".as_ref(),
        candidate.join("").as_os_str(),
        "60".as_ref(),
        baseline.join("").as_os_str(),
    ]));
    assert_eq!(report["comparison"]["status"], "unverified");
    let gaps = report["comparison"]["gaps"].as_array().unwrap();
    assert!(gaps.contains(&json!("baseline_qualification_record_missing")));
    assert!(gaps.contains(&json!("baseline_not_passing")));
    assert!(gaps.contains(&json!("delivery_rows_reused")));
    assert!(gaps.contains(&json!("cohort_rows_reused")));
}
#[test]
fn mixed_revisions_audio_dropouts_and_duration_are_not_hidden() {
    let dir = Scratch::new();
    let mut summary = fixture(&dir);
    summary["revision"] = Value::Null;
    summary["package"]["laptop_revision"] = json!("c".repeat(40));
    summary["counts"]["audio_dropouts"] = json!(1);
    summary["counts"]["observed_ns"] = json!(3601 * SECOND);
    write(&dir, &summary);
    let report = run(&dir);
    let failed = report["candidate"]["failed"].as_array().unwrap();
    assert!(failed.contains(&json!("package.endpoint_revision_mismatch")));
    assert!(failed.contains(&json!("audio_dropouts")));
    assert!(
        report["candidate"]["unverified"]
            .as_array()
            .unwrap()
            .contains(&json!("observed_duration_mismatch"))
    );
}
#[test]
fn selected_120_mbps_profile_is_scored_separately() {
    let dir = Scratch::new();
    let mut summary = fixture(&dir);
    let mut delivery: Value =
        serde_json::from_slice(&fs::read(dir.join("delivery.json")).unwrap()).unwrap();
    delivery["profile"]["bitrate_mbps"] = json!(120);
    let raw = serde_json::to_vec(&delivery).unwrap();
    fs::write(dir.join("delivery.json"), &raw).unwrap();
    summary["artifacts"]["delivery"] = json!(digest(&raw));
    write(&dir, &summary);
    let report = output_json(cli([
        "packaged-1440p120".as_ref(),
        dir.join("").as_os_str(),
        "120".as_ref(),
    ]));
    assert_eq!(
        report["candidate"]["delivery"]["profile_disposition"],
        "pass"
    );
    assert_eq!(report["candidate"]["latency"]["selected_bitrate_mbps"], 120);
}

#[test]
fn every_command_rejects_excess_arguments_before_reading_input() {
    for (command, args) in [
        ("score", vec!["input", "extra"]),
        ("score-1440p120", vec!["input", "60", "extra"]),
        ("calibrate", vec!["input", "extra"]),
        ("delivery", vec!["input", "extra"]),
        ("delivery-1440p120", vec!["input", "60", "extra"]),
        ("endurance", vec!["original", "repeat", "extra"]),
        ("simulate-endurance", vec!["extra"]),
        (
            "packaged-1440p120",
            vec!["candidate", "60", "baseline", "extra"],
        ),
    ] {
        let output = cli(std::iter::once(command).chain(args));
        let diagnostic = support::rejects(output);
        assert!(
            diagnostic.starts_with(&format!("Usage: latency-score {command}")),
            "{diagnostic}"
        );
    }
}

fn save_ledger(dir: &Scratch, summary: &mut Value, name: &str, data: &Value) {
    let raw = serde_json::to_vec(data).unwrap();
    summary["artifacts"][name] = json!(digest(&raw));
    fs::write(dir.join(&format!("{name}.json")), raw).unwrap();
}

fn slow_hour(dir: &Scratch) -> Value {
    let mut summary = fixture(dir);
    summary["counts"]["observed_ns"] = json!(3600 * SECOND);
    let delivery = json!({
        "profile": {"width":2560,"height":1440,"fps":120,"output_hz":120,"bitrate_mbps":60,"fallback":false},
        "delivery": window(3600, [60_000_000]),
        "schedule": {"qualified":false,"slots":null},
        "motion":{"continuous":true,"unplanned_interruptions":0}
    });
    let cohort = json!({"cohort_size":1,"frames":[{"stream_epoch":0,"frame_id":0,"outcome":"matched","lower_ns":60_000_000,"upper_ns":60_000_000}],
        "evidence":{"manifest_approved":true,"measurement_qualified":true,"completeness_limits_met":true}});
    save_ledger(dir, &mut summary, "delivery", &delivery);
    save_ledger(dir, &mut summary, "cohort", &cohort);
    summary
}

fn assert_unverified_measurement(report: &Value, name: &str) {
    assert!(
        report["candidate"]["unverified"]
            .as_array()
            .unwrap()
            .contains(&json!(name))
    );
    assert!(
        !report["candidate"]["failed"]
            .as_array()
            .unwrap()
            .contains(&json!(name))
    );
}

#[test]
fn unqualified_clock_and_missing_calibration_keep_slow_results_diagnostic() {
    for key in ["clock", "calibration"] {
        let dir = Scratch::new();
        let mut summary = slow_hour(&dir);
        if key == "clock" {
            summary["attestations"]["clock_qualified"] = json!(false);
        } else {
            summary["artifacts"]["calibration"] = Value::Null;
        }
        write(&dir, &summary);
        let report = run(&dir);
        assert_eq!(
            report["candidate"]["latency"]["conditional_latency_disposition"],
            "fail"
        );
        assert_eq!(report["candidate"]["delivery"]["timing"]["cadence"], "fail");
        assert_unverified_measurement(&report, "latency");
        assert_unverified_measurement(&report, "cadence");
        assert_eq!(report["candidate"]["conditional_result"], "unverified");
    }
}

#[test]
fn conflicting_or_missing_ledgers_prevent_measurement_failures() {
    for scenario in [
        "contradiction",
        "timing_mismatch",
        "no_delivery",
        "no_cohort",
        "incomplete",
    ] {
        let dir = Scratch::new();
        let mut summary = slow_hour(&dir);
        if scenario == "contradiction" || scenario == "incomplete" {
            let mut cohort: Value =
                serde_json::from_slice(&fs::read(dir.join("cohort.json")).unwrap()).unwrap();
            if scenario == "contradiction" {
                cohort["frames"][0]["frame_id"] = json!(1);
            } else {
                cohort["evidence"]["completeness_limits_met"] = json!(false);
            }
            save_ledger(&dir, &mut summary, "cohort", &cohort);
        } else if scenario == "timing_mismatch" {
            let mut delivery: Value =
                serde_json::from_slice(&fs::read(dir.join("delivery.json")).unwrap()).unwrap();
            delivery["delivery"]["matched"][0][3] = json!(1);
            save_ledger(&dir, &mut summary, "delivery", &delivery);
        } else {
            fs::remove_file(dir.join(if scenario == "no_delivery" {
                "delivery.json"
            } else {
                "cohort.json"
            }))
            .unwrap();
        }
        write(&dir, &summary);
        let report = run(&dir);
        if scenario == "timing_mismatch" {
            assert!(
                report["candidate"]["unverified"]
                    .as_array()
                    .unwrap()
                    .contains(&json!("timing_mismatch"))
            );
        }
        if scenario != "no_cohort" {
            assert_unverified_measurement(&report, "latency");
        }
        if scenario != "no_delivery" {
            assert_unverified_measurement(&report, "cadence");
        }
        assert_eq!(report["candidate"]["conditional_result"], "unverified");
    }
}

#[test]
fn qualified_slow_measurement_and_direct_failure_are_retained() {
    let dir = Scratch::new();
    let mut summary = slow_hour(&dir);
    write(&dir, &summary);
    let report = run(&dir);
    assert!(
        report["candidate"]["failed"]
            .as_array()
            .unwrap()
            .contains(&json!("latency"))
    );
    assert!(
        !report["candidate"]["unverified"]
            .as_array()
            .unwrap()
            .contains(&json!("latency"))
    );
    let mut delivery: Value =
        serde_json::from_slice(&fs::read(dir.join("delivery.json")).unwrap()).unwrap();
    delivery["profile"]["fallback"] = json!(true);
    save_ledger(&dir, &mut summary, "delivery", &delivery);
    write(&dir, &summary);
    let report = run(&dir);
    assert_unverified_measurement(&report, "latency");
    assert!(
        report["candidate"]["failed"]
            .as_array()
            .unwrap()
            .contains(&json!("profile"))
    );
    summary["attestations"]["clock_qualified"] = json!(false);
    summary["counts"]["interruptions"] = json!(1);
    write(&dir, &summary);
    let report = run(&dir);
    assert_unverified_measurement(&report, "latency");
    assert!(
        report["candidate"]["failed"]
            .as_array()
            .unwrap()
            .contains(&json!("interruptions"))
    );
    assert!(
        report["candidate"]["failed"]
            .as_array()
            .unwrap()
            .contains(&json!("profile"))
    );
}

#[test]
fn missing_raw_archive_keeps_fast_and_slow_results_unverified() {
    for delay in [10_000_000, 60_000_000] {
        let dir = Scratch::new();
        let mut summary = slow_hour(&dir);
        let mut delivery: Value =
            serde_json::from_slice(&fs::read(dir.join("delivery.json")).unwrap()).unwrap();
        delivery["delivery"]["matched"][0][3] = json!(delay);
        save_ledger(&dir, &mut summary, "delivery", &delivery);
        let mut cohort: Value =
            serde_json::from_slice(&fs::read(dir.join("cohort.json")).unwrap()).unwrap();
        cohort["frames"][0]["lower_ns"] = json!(delay);
        cohort["frames"][0]["upper_ns"] = json!(delay);
        save_ledger(&dir, &mut summary, "cohort", &cohort);
        summary["artifacts"]["raw"] = Value::Null;
        write(&dir, &summary);
        let report = run(&dir);
        assert_eq!(
            report["candidate"]["latency"]["conditional_latency_disposition"],
            if delay == 10_000_000 { "pass" } else { "fail" }
        );
        assert_eq!(report["candidate"]["delivery"]["timing"]["cadence"], "fail");
        assert_unverified_measurement(&report, "latency");
        assert_unverified_measurement(&report, "cadence");
        assert!(
            report["candidate"]["unverified"]
                .as_array()
                .unwrap()
                .contains(&json!("artifacts.raw"))
        );
        assert_eq!(report["candidate"]["conditional_result"], "unverified");
    }
}

#[test]
fn attribution_gaps_and_conflicts_do_not_promote_measurement_results() {
    for scenario in [
        "attempt",
        "operator",
        "revision",
        "condition",
        "package_missing",
        "package_mismatch",
        "mode",
        "observation",
    ] {
        let dir = Scratch::new();
        let mut summary = slow_hour(&dir);
        match scenario {
            "attempt" | "operator" | "revision" => summary[scenario] = Value::Null,
            "condition" => summary["conditions"]["machines"] = Value::Null,
            "package_missing" => summary["package"]["host_installer"] = Value::Null,
            "package_mismatch" => summary["package"]["laptop_installer"] = json!("c".repeat(64)),
            "mode" => summary["mode"]["fps"] = json!(60),
            "observation" => summary["observations"]["audio_audible"] = json!(false),
            _ => unreachable!(),
        }
        write(&dir, &summary);
        let report = run(&dir);
        assert_eq!(
            report["candidate"]["latency"]["conditional_latency_disposition"],
            "fail"
        );
        assert_unverified_measurement(&report, "latency");
        assert_unverified_measurement(&report, "cadence");
        if scenario == "package_mismatch" {
            assert!(
                report["candidate"]["failed"]
                    .as_array()
                    .unwrap()
                    .contains(&json!("package.installer_mismatch"))
            );
        }
        if scenario == "mode" {
            assert!(
                report["candidate"]["failed"]
                    .as_array()
                    .unwrap()
                    .contains(&json!("mode.fps"))
            );
        }
        if scenario == "observation" {
            assert!(
                report["candidate"]["failed"]
                    .as_array()
                    .unwrap()
                    .contains(&json!("audio_audible"))
            );
        }
    }
}
