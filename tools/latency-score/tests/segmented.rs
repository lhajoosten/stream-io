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
    let count = 240;
    let delivery = json!({"profile": {"width":2560,"height":1440,"fps":120,"output_hz":120,"bitrate_mbps":60,"fallback":false},
        "delivery": window(3600, (0..count).map(|i| if i < 120 { i * SECOND / 120 } else { 2 * SECOND + (i - 120) * SECOND / 120 })),
        "schedule": {"qualified":true,"slots":(0..432000).map(|i| if i < 120 {json!([0,i])} else if (240..360).contains(&i) {json!([0,i-120])} else {Value::Null}).collect::<Vec<_>>()},
        "motion":{"continuous":false,"unplanned_interruptions":0}});
    let frames: Vec<_> = (0..count).map(|i| json!({"stream_epoch":0,"frame_id":i,"outcome":"matched","lower_ns":0,"upper_ns":0})).collect();
    let cohort = json!({"cohort_size":count,"frames":frames,"evidence":{"manifest_approved":true,"measurement_qualified":true,"completeness_limits_met":true}});
    let mut summary = json!({"scope":"simulated","attempt":1,"operator":1,"revision":"a".repeat(40),
        "mode":{"width":2560,"height":1440,"fps":120},
        "limits":{"min_fps_tenths":1195,"max_gap_ns":50000000,"max_missed_per_thousand":1,"p99_deviation_ns":2000000,"p95_latency_ns":30000000,"p99_latency_ns":50000000},
        "conditions":conditions,"artifacts":{"raw":"1".repeat(64),"calibration":"2".repeat(64),"delivery":null,"cohort":null},
        "counts":{"observed_ns":3600*SECOND,"reconnects":0,"process_restarts":0,"interruptions":0,"crashes":0,"audio_dropouts":0,"valid_probes":3,"timing_error_ns":0},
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

fn declaration(dir: &Scratch, summary: &mut Value, value: &Value) {
    let mut delivery: Value =
        serde_json::from_slice(&fs::read(dir.join("delivery.json")).unwrap()).unwrap();
    delivery["segments"] = value.clone();
    let raw = serde_json::to_vec(&delivery).unwrap();
    summary["artifacts"]["delivery"] = json!(digest(&raw));
    fs::write(dir.join("delivery.json"), raw).unwrap();
    fs::write(dir.join("run.json"), serde_json::to_vec(summary).unwrap()).unwrap();
}

fn normal() -> Value {
    json!({"approved":true, "windows":[{"start_s":0,"end_s":1,"kind":"motion"},{"start_s":2,"end_s":3,"kind":"motion"}]})
}
fn run(dir: &Scratch) -> Value {
    output_json(cli([
        "segmented-1440p120".as_ref(),
        dir.join("").as_os_str(),
        "60".as_ref(),
    ]))
}
fn update_ledger(dir: &Scratch, summary: &mut Value, name: &str, data: &Value) {
    let raw = serde_json::to_vec(data).unwrap();
    summary["artifacts"][name] = json!(digest(&raw));
    fs::write(dir.join(&format!("{name}.json")), raw).unwrap();
    fs::write(dir.join("run.json"), serde_json::to_vec(summary).unwrap()).unwrap();
}
#[test]
fn separate_motion_windows_pass_and_static_gaps_do_not_need_cadence() {
    let dir = Scratch::new();
    let mut summary = fixture(&dir);
    declaration(&dir, &mut summary, &normal());
    let result = run(&dir);
    assert_eq!(
        result["candidate"]["conditional_result"], "pass",
        "{result}"
    );
    let windows = result["candidate"]["delivery"]["windows"]
        .as_array()
        .unwrap();
    assert_eq!(windows.len(), 4);
    assert_eq!(windows[0]["timing"]["cadence"], "pass");
    assert_eq!(windows[1]["kind"], "static");
    assert!(windows[1]["timing"].is_null());
    assert_eq!(
        windows[2]["latency"]["conditional_latency_disposition"],
        "pass"
    );
    assert_eq!(result["comparison"]["gaps"], json!(["baseline_absent"]));
    assert_eq!(result["hardware_acceptance"], "unverified");
}
#[test]
fn one_bad_window_cannot_be_masked_and_audio_failure_is_retained() {
    let dir = Scratch::new();
    let mut summary = fixture(&dir);
    declaration(&dir, &mut summary, &normal());
    let mut cohort: Value =
        serde_json::from_slice(&fs::read(dir.join("cohort.json")).unwrap()).unwrap();
    for i in 120..240 {
        cohort["frames"][i]["lower_ns"] = json!(60_000_000);
        cohort["frames"][i]["upper_ns"] = json!(60_000_000);
    }
    update_ledger(&dir, &mut summary, "cohort", &cohort);
    // Timing consistency is intentionally retained by allowing the declared error.
    summary["counts"]["timing_error_ns"] = json!(60_000_000);
    summary["counts"]["audio_dropouts"] = json!(1);
    fs::write(dir.join("run.json"), serde_json::to_vec(&summary).unwrap()).unwrap();
    let result = run(&dir);
    assert_eq!(result["candidate"]["conditional_result"], "fail");
    let failed = result["candidate"]["failed"].as_array().unwrap();
    assert!(failed.contains(&json!("audio_dropouts")), "{result}");
    assert!(failed.contains(&json!("window_2.latency")), "{result}");
}
#[test]
fn invalid_declarations_and_cross_boundary_credits_are_rejected() {
    let dir = Scratch::new();
    let mut summary = fixture(&dir);
    for declaration_value in [
        json!({"approved":true,"windows":[]}),
        json!({"approved":true,"windows":[{"kind":"motion","start_s":1,"end_s":1}]}),
        json!({"approved":true,"windows":[{"kind":"motion","start_s":0,"end_s":2},{"kind":"motion","start_s":1,"end_s":3}]}),
    ] {
        declaration(&dir, &mut summary, &declaration_value);
        support::rejects(cli([
            "segmented-1440p120".as_ref(),
            dir.join("").as_os_str(),
            "60".as_ref(),
        ]));
    }
    declaration(&dir, &mut summary, &normal());
    let mut delivery: Value =
        serde_json::from_slice(&fs::read(dir.join("delivery.json")).unwrap()).unwrap();
    delivery["schedule"]["slots"][119] = Value::Null;
    delivery["schedule"]["slots"][120] = json!([0, 119]);
    update_ledger(&dir, &mut summary, "delivery", &delivery);
    support::rejects(cli([
        "segmented-1440p120".as_ref(),
        dir.join("").as_os_str(),
        "60".as_ref(),
    ]));
}
#[test]
fn uncertain_clock_membership_is_unverified_and_declaration_is_bound() {
    let dir = Scratch::new();
    let mut summary = fixture(&dir);
    declaration(&dir, &mut summary, &normal());
    let mut delivery: Value =
        serde_json::from_slice(&fs::read(dir.join("delivery.json")).unwrap()).unwrap();
    delivery["delivery"]["client_start_ns"] = json!([0, 1]);
    update_ledger(&dir, &mut summary, "delivery", &delivery);
    let result = run(&dir);
    assert_eq!(
        result["candidate"]["conditional_result"], "unverified",
        "{result}"
    );
    assert_eq!(
        result["candidate"]["delivery"]["windows"][0]["membership_ambiguous"],
        true
    );
    summary["artifacts"]["delivery"] = json!("f".repeat(64));
    fs::write(dir.join("run.json"), serde_json::to_vec(&summary).unwrap()).unwrap();
    let result = run(&dir);
    assert!(
        result["candidate"]["unverified"]
            .as_array()
            .unwrap()
            .contains(&json!("delivery_digest_mismatch"))
    );
}

#[test]
fn exact_latency_limits_and_independent_bitrate_are_enforced() {
    let dir = Scratch::new();
    let mut summary = fixture(&dir);
    declaration(&dir, &mut summary, &normal());
    let mut delivery: Value =
        serde_json::from_slice(&fs::read(dir.join("delivery.json")).unwrap()).unwrap();
    delivery["profile"]["bitrate_mbps"] = json!(120);
    update_ledger(&dir, &mut summary, "delivery", &delivery);
    let mut cohort: Value =
        serde_json::from_slice(&fs::read(dir.join("cohort.json")).unwrap()).unwrap();
    for i in 0..120 {
        let latency = if i < 114 { 30_000_000 } else { 50_000_000 };
        cohort["frames"][i]["lower_ns"] = json!(latency);
        cohort["frames"][i]["upper_ns"] = json!(latency);
    }
    update_ledger(&dir, &mut summary, "cohort", &cohort);
    summary["counts"]["timing_error_ns"] = json!(50_000_001);
    fs::write(dir.join("run.json"), serde_json::to_vec(&summary).unwrap()).unwrap();
    let run120 = || {
        output_json(cli([
            "segmented-1440p120".as_ref(),
            dir.join("").as_os_str(),
            "120".as_ref(),
        ]))
    };
    assert_eq!(run120()["candidate"]["conditional_result"], "pass");
    for i in 118..120 {
        cohort["frames"][i]["lower_ns"] = json!(50_000_001);
        cohort["frames"][i]["upper_ns"] = json!(50_000_001);
    }
    update_ledger(&dir, &mut summary, "cohort", &cohort);
    assert_eq!(
        run120()["candidate"]["delivery"]["windows"][0]["latency"]["conditional_latency_disposition"],
        "fail"
    );
    assert_eq!(
        run(&dir)["candidate"]["delivery"]["profile_disposition"],
        "fail"
    );
}

#[test]
fn edge_stall_and_missed_opportunity_fail_their_own_window() {
    let dir = Scratch::new();
    let mut summary = fixture(&dir);
    declaration(&dir, &mut summary, &normal());
    let mut delivery: Value =
        serde_json::from_slice(&fs::read(dir.join("delivery.json")).unwrap()).unwrap();
    for i in 0..7 {
        delivery["delivery"]["matched"][i][3] = json!(50_000_000 + i as u64);
    }
    summary["counts"]["timing_error_ns"] = json!(60_000_000);
    update_ledger(&dir, &mut summary, "delivery", &delivery);
    assert_eq!(
        run(&dir)["candidate"]["delivery"]["windows"][0]["timing"]["motion_gap"],
        "pass"
    );
    for i in 0..7 {
        delivery["delivery"]["matched"][i][3] = json!(50_000_001 + i as u64);
    }
    delivery["schedule"]["slots"][0] = Value::Null;
    update_ledger(&dir, &mut summary, "delivery", &delivery);
    let result = run(&dir);
    let window = &result["candidate"]["delivery"]["windows"][0];
    assert_eq!(window["timing"]["motion_gap"], "fail");
    assert_eq!(window["timing"]["pacing"], "fail");
    assert_eq!(window["scheduled_opportunities"]["disposition"], "fail");
    assert!(
        result["candidate"]["failed"]
            .as_array()
            .unwrap()
            .contains(&json!("window_0.motion_gap")),
        "{result}"
    );
}

#[test]
fn missing_clock_and_duplicate_credits_never_pass() {
    let dir = Scratch::new();
    let mut summary = fixture(&dir);
    declaration(&dir, &mut summary, &normal());
    let mut delivery: Value =
        serde_json::from_slice(&fs::read(dir.join("delivery.json")).unwrap()).unwrap();
    delivery["delivery"]["client_start_ns"] = Value::Null;
    update_ledger(&dir, &mut summary, "delivery", &delivery);
    assert_eq!(run(&dir)["candidate"]["conditional_result"], "unverified");
    delivery["schedule"]["slots"][1] = json!([0, 0]);
    update_ledger(&dir, &mut summary, "delivery", &delivery);
    support::rejects(cli([
        "segmented-1440p120".as_ref(),
        dir.join("").as_os_str(),
        "60".as_ref(),
    ]));
}

#[test]
fn baseline_compares_manifest_and_segment_declarations_independently() {
    let candidate = Scratch::new();
    let baseline = Scratch::new();
    let mut candidate_summary = fixture(&candidate);
    let mut baseline_summary = fixture(&baseline);
    let original_manifest = candidate_summary["conditions"]["manifest"].clone();
    declaration(&candidate, &mut candidate_summary, &normal());
    let different = json!({"approved":true,"windows":[{"start_s":0,"end_s":1,"kind":"motion"}]});
    declaration(&baseline, &mut baseline_summary, &different);
    assert_eq!(
        candidate_summary["conditions"]["manifest"],
        original_manifest
    );
    let result = output_json(cli([
        "segmented-1440p120".as_ref(),
        candidate.join("").as_os_str(),
        "60".as_ref(),
        baseline.join("").as_os_str(),
    ]));
    let gaps = result["comparison"]["gaps"].as_array().unwrap();
    assert!(gaps.contains(&json!("segment_declaration_changed")));
    assert!(!gaps.contains(&json!("conditions_changed")));
}

#[test]
fn direct_interruptions_remain_failures_when_ledgers_are_missing() {
    let dir = Scratch::new();
    let mut summary = fixture(&dir);
    declaration(&dir, &mut summary, &normal());
    summary["counts"]["reconnects"] = json!(1);
    summary["counts"]["audio_dropouts"] = json!(1);
    summary["artifacts"]["delivery"] = json!("f".repeat(64));
    fs::write(dir.join("run.json"), serde_json::to_vec(&summary).unwrap()).unwrap();
    let result = run(&dir);
    assert_eq!(result["candidate"]["conditional_result"], "fail");
    let failed = result["candidate"]["failed"].as_array().unwrap();
    assert!(failed.contains(&json!("reconnects")));
    assert!(failed.contains(&json!("audio_dropouts")));
}
