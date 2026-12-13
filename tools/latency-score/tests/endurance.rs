mod support;

use std::ffi::OsStr;
use std::fs;
use std::path::Path;

use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use support::{
    MS, SECOND, Scratch, add, cli, cohort, file_cli, file_report, has, matched, output_json,
    rejects, subtract, update, values, window,
};

const HOUR: u64 = 3600 * SECOND;
const CONDITIONS: [&str; 9] = [
    "manifest",
    "machines",
    "drivers",
    "topology",
    "workload",
    "display",
    "codec",
    "protocol",
    "procedure",
];
const OBSERVATIONS: [&str; 19] = [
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
const ATTESTATIONS: [&str; 6] = [
    "manifest_approved",
    "conditions_as_declared",
    "markers_qualified",
    "clock_qualified",
    "dropout_method_recorded",
    "resource_trends_recorded",
];

fn digest(bytes: impl AsRef<[u8]>) -> String {
    format!("{:x}", Sha256::digest(bytes.as_ref()))
}

struct Bundle {
    dir: Scratch,
    summary: Value,
    window: Value,
    cohort: Value,
}

impl Bundle {
    fn new(attempt: u64) -> Self {
        let flags = |keys: &[&str]| {
            keys.iter()
                .map(|&name| (name.into(), json!(true)))
                .collect::<serde_json::Map<_, _>>()
        };
        let conditions: serde_json::Map<_, _> = CONDITIONS
            .into_iter()
            .map(|name| (name.into(), json!(digest(name))))
            .collect();
        let summary = json!({
            "scope": "simulated", "attempt": attempt, "operator": attempt, "revision": "a".repeat(40),
            "mode": {"width": 1920, "height": 1080, "fps": 60},
            "limits": {"min_fps_tenths": 588, "max_gap_ns": 100 * MS, "max_drop_percent": 1, "target_ns": 50 * MS},
            "conditions": conditions,
            "artifacts": {
                "raw": digest(format!("raw {attempt}")), "calibration": digest(format!("mapping {attempt}")),
                "cohort": null, "delivery": null,
            },
            "observations": flags(&OBSERVATIONS), "attestations": flags(&ATTESTATIONS),
            "counts": {
                "observed_ns": HOUR, "interruptions": 0, "crashes": 0, "reconnects": 0,
                "process_restarts": 0, "audio_dropouts": 0, "valid_probes": 36_020, "timing_error_ns": MS,
            },
        });
        let delay = (8 + attempt) * MS;
        let window = window(3600, [delay, SECOND / 60 + delay]);
        let cohort = cohort(
            (0..2)
                .map(|id| matched(id, delay - MS, delay + MS))
                .collect(),
        );
        Self {
            dir: Scratch::new(),
            summary,
            window,
            cohort,
        }
    }

    fn publish(&self) {
        let mut summary = self.summary.clone();
        for (name, data) in [("delivery", &self.window), ("cohort", &self.cohort)] {
            if !data.is_null() {
                let raw = serde_json::to_vec(data).unwrap();
                fs::write(self.dir.join(&format!("{name}.json")), &raw).unwrap();
                summary["artifacts"][name] = json!(digest(&raw));
            }
        }
        fs::write(
            self.dir.join("run.json"),
            serde_json::to_vec(&summary).unwrap(),
        )
        .unwrap();
    }

    fn report(&self, repeat: Option<&Bundle>) -> Value {
        let original = self.dir.join("");
        let result = if let Some(repeat) = repeat {
            output_json(cli([
                OsStr::new("endurance"),
                original.as_os_str(),
                repeat.dir.join("").as_os_str(),
            ]))
        } else {
            file_report("endurance", &original)
        };
        assert_eq!(result["hardware_acceptance"], "unverified");
        result
    }

    fn assess(&self) -> Value {
        self.publish();
        self.report(None)["original"].clone()
    }

    fn remove_ledgers(&mut self) {
        self.cohort = Value::Null;
        self.window = Value::Null;
    }
}

fn rejected(dir: &Path) {
    let stderr = rejects(file_cli("endurance", dir));
    assert!(!stderr.contains("sensitive"));
    assert!(!stderr.contains("Traceback"));
}

#[test]
fn full_simulated_pair() {
    let report = output_json(cli(["simulate-endurance"]));
    assert_eq!(
        report["comparison"],
        json!({"conditional_result": "pass", "comparison_gaps": []})
    );
    assert_eq!(report["hardware_acceptance"], "unverified");
    for (role, upper) in [("original", 10_000_000), ("repeat", 11_000_000)] {
        let attempt = &report[role];
        assert_eq!(attempt["scope"], "simulated");
        assert_eq!(attempt["conditional_result"], "pass");
        assert_eq!(attempt["delivery"]["nominal_client"]["unique"], 216_000);
        assert_eq!(attempt["latency"]["all_capture"]["p95"]["upper_ns"], upper);
    }
}

#[test]
fn standalone_scorers_agree_and_short_ledger_loses_cadence() {
    let bundle = Bundle::new(1);
    let attempt = bundle.assess();
    let latency = file_report("score", &bundle.dir.join("cohort.json"));
    let mut delivery = file_report("delivery", &bundle.dir.join("delivery.json"));
    assert_eq!(attempt["latency"], latency);
    delivery
        .as_object_mut()
        .unwrap()
        .shift_remove("observed_host_cohort_bins");
    let client = delivery["nominal_client"].as_object_mut().unwrap();
    client.shift_remove("unique_bins");
    client.shift_remove("gaps_including_edges_ns");
    assert_eq!(attempt["delivery"], delivery);
    assert_eq!(attempt["failed"], json!(["cadence", "stall"]));
    assert_eq!(
        bundle.report(None)["comparison"]["comparison_gaps"],
        json!(["missing_repeat"])
    );
}

#[test]
fn short_run_and_interrupted_cannot_be_erased_by_missing_evidence() {
    let mut bundle = Bundle::new(1);
    bundle.remove_ledgers();
    update(
        &mut bundle.summary["counts"],
        json!({
            "observed_ns": HOUR - 1, "reconnects": 1, "process_restarts": 1, "interruptions": 1, "crashes": 1,
        }),
    );
    let attempt = bundle.assess();
    assert_eq!(attempt["conditional_result"], "fail");
    assert_eq!(
        attempt["failed"],
        json!([
            "crashes",
            "interruptions",
            "process_restarts",
            "reconnects",
            "short_run"
        ])
    );
    assert!(attempt["latency"].is_null());
    assert!(attempt["delivery"].is_null());
}

#[test]
fn unavailable_fields_never_mean_zero_or_success() {
    let mut bundle = Bundle::new(1);
    bundle.remove_ledgers();
    update(
        &mut bundle.summary["counts"],
        json!({"reconnects": null, "process_restarts": null, "audio_dropouts": null}),
    );
    bundle.summary["attestations"]["resource_trends_recorded"] = Value::Null;
    bundle.summary["observations"]["paired"] = Value::Null;
    let attempt = bundle.assess();
    assert_eq!(attempt["conditional_result"], "unverified");
    for gap in [
        "artifacts.cohort",
        "artifacts.delivery",
        "counts.audio_dropouts",
        "counts.process_restarts",
        "counts.reconnects",
        "observations.paired",
        "resource_trends_recorded",
    ] {
        assert!(has(&attempt["unverified"], gap));
    }
}

#[test]
fn unknown_clock_or_unapproved_limits_do_not_promote_failures() {
    let mut bundle = Bundle::new(1);
    bundle.summary["attestations"]["clock_qualified"] = json!(false);
    bundle.summary["counts"]["valid_probes"] = json!(0);
    let attempt = bundle.assess();
    assert_eq!(attempt["conditional_result"], "unverified");
    assert!(has(&attempt["unverified"], "clock_probes"));
    bundle.summary["attestations"]["clock_qualified"] = json!(true);
    bundle.summary["counts"]["valid_probes"] = json!(36_020);
    bundle.summary["limits"]["max_drop_percent"] = json!(2);
    let attempt = bundle.assess();
    assert!(has(&attempt["unverified"], "unsupported_or_missing_limits"));
    assert_eq!(attempt["conditional_result"], "unverified");
}

#[test]
fn probe_count_must_allow_bracketing_and_holdout() {
    let mut bundle = Bundle::new(1);
    for probes in [None, Some(0), Some(1), Some(2)] {
        bundle.summary["counts"]["valid_probes"] = json!(probes);
        let attempt = bundle.assess();
        assert_eq!(attempt["conditional_result"], "unverified");
        for gap in ["clock_probes", "latency", "cadence"] {
            assert!(has(&attempt["unverified"], gap));
        }
    }
}

fn swap_display_times(window: &mut Value) {
    let [first, second] = values(&mut window["matched"]).as_mut_slice() else {
        panic!("two matched rows")
    };
    std::mem::swap(&mut first[3], &mut second[3]);
}

#[test]
fn reordered_displays_require_feasible_capture_order() {
    let mut bundle = Bundle::new(1);
    swap_display_times(&mut bundle.window);
    bundle.window["stage_bins"]["reordered_displays"][0] = json!(1);
    values(&mut bundle.cohort["frames"]).reverse();
    values(&mut bundle.window["matched"]).reverse();
    let attempt = bundle.assess();
    assert_eq!(attempt["conditional_result"], "unverified");
    assert!(has(&attempt["unverified"], "timing_mismatch"));

    update(
        &mut bundle.cohort["frames"][1],
        json!({"lower_ns": 24 * MS, "upper_ns": 26 * MS}),
    );
    assert_eq!(bundle.assess()["unverified"], json!([]));
}

#[test]
fn capture_order_is_per_epoch() {
    let mut bundle = Bundle::new(1);
    swap_display_times(&mut bundle.window);
    bundle.window["matched"][1][0] = json!(1);
    bundle.cohort["frames"][1]["stream_epoch"] = json!(1);
    assert_eq!(bundle.assess()["unverified"], json!([]));
}

#[test]
fn one_mapped_start_must_work_for_all_frames() {
    let mut bundle = Bundle::new(1);
    bundle.window["client_start_ns"] = json!([0, 5 * MS]);
    bundle.window["matched"][1][3] = json!(1_013_000_000);
    assert!(has(&bundle.assess()["unverified"], "timing_mismatch"));
    subtract(&mut bundle.window["matched"][1][3], 1);
    assert_eq!(bundle.assess()["unverified"], json!([]));
}

#[test]
fn outside_displays_respect_earliest_mapped_end() {
    let mut bundle = Bundle::new(1);
    for i in 0..2 {
        add(&mut bundle.window["matched"][i][1], 1);
        add(&mut bundle.cohort["frames"][i]["frame_id"], 1);
    }
    bundle.window["client_start_ns"] = json!([MS, 2 * MS]);
    bundle.window["other_first_displays"] = json!([[0, 0, MS], [1, 8, 2 * MS], [0, 3, HOUR]]);
    add(&mut bundle.window["evidence"]["first_displays"], 3);
    assert_eq!(bundle.assess()["unverified"], json!([]));
    subtract(&mut bundle.window["other_first_displays"][2][2], 1);
    let attempt = bundle.assess();
    assert_eq!(attempt["conditional_result"], "unverified");
    assert!(has(&attempt["unverified"], "timing_mismatch"));
}

#[test]
fn observed_failures_remain_visible() {
    let mut bundle = Bundle::new(1);
    bundle.summary["mode"]["width"] = json!(1280);
    update(
        &mut bundle.summary["observations"],
        json!({
            "paired": false, "hardware_decode": false, "audio_sustained": false,
            "mouse_motion": false, "disconnect_cleanup": false,
        }),
    );
    bundle.window["evidence"]["reconnects"] = json!(1);
    let attempt = bundle.assess();
    assert!(has(&attempt["unverified"], "reconnects_mismatch"));
    assert_eq!(
        attempt["failed"],
        json!([
            "audio_sustained",
            "continuity",
            "disconnect_cleanup",
            "hardware_decode",
            "mouse_motion",
            "paired",
            "width",
        ])
    );
}

#[test]
fn reconciled_drop_fails_both_drop_and_latency() {
    let mut bundle = Bundle::new(1);
    let mut row = values(&mut bundle.window["matched"]).pop().unwrap();
    values(&mut row).truncate(3);
    values(&mut bundle.window["dropped"]).push(row);
    subtract(&mut bundle.window["evidence"]["first_displays"], 1);
    bundle.cohort["frames"][1] = json!({"stream_epoch": 0, "frame_id": 1, "outcome": "dropped"});
    let attempt = bundle.assess();
    assert!(has(&attempt["failed"], "permanent_drop"));
    assert!(has(&attempt["failed"], "latency"));
}

#[test]
fn inconclusive_latency_bounds() {
    let mut bundle = Bundle::new(1);
    bundle.cohort["frames"][1]["upper_ns"] = json!(50 * MS + 1);
    let attempt = bundle.assess();
    assert!(has(&attempt["unverified"], "latency"));
    assert_eq!(attempt["latency"]["reason"], "bounds_straddle_target");
}

#[test]
fn same_size_and_counts_but_wrong_identity_or_outcome() {
    let mut bundle = Bundle::new(1);
    bundle.cohort["frames"][1]["frame_id"] = json!(2);
    assert!(has(&bundle.assess()["unverified"], "frame_mismatch"));
    bundle.cohort["frames"][1] = json!({"stream_epoch": 0, "frame_id": 1, "outcome": "unknown"});
    assert!(has(&bundle.assess()["unverified"], "frame_mismatch"));
}

#[test]
fn impossible_display_and_mismatched_approval() {
    let mut bundle = Bundle::new(1);
    add(&mut bundle.window["matched"][1][3], 2 * SECOND);
    bundle.cohort["evidence"]["manifest_approved"] = json!(false);
    let attempt = bundle.assess();
    assert!(has(&attempt["unverified"], "timing_mismatch"));
    assert!(has(&attempt["unverified"], "approval_mismatch"));
    assert_eq!(attempt["conditional_result"], "unverified");
}

#[test]
fn changed_conditions_and_attempt_reuse() {
    let bundle = Bundle::new(1);
    bundle.publish();
    let mut repeat = Bundle::new(2);
    repeat.summary["revision"] = json!("b".repeat(40));
    repeat.summary["scope"] = json!("windows_lan");
    repeat.summary["conditions"]["drivers"] = json!("0".repeat(64));
    repeat.publish();
    let report = bundle.report(Some(&repeat));
    assert_eq!(
        report["comparison"]["comparison_gaps"],
        json!(["drivers_changed", "revision_changed", "scope_changed"])
    );
    assert_eq!(report["comparison"]["conditional_result"], "unverified");
    assert_eq!(report["original"]["conditional_result"], "fail");
    assert_eq!(report["repeat"]["conditional_result"], "fail");
    let duplicate = bundle.report(Some(&bundle))["comparison"].clone();
    assert_eq!(duplicate["conditional_result"], "unverified");
    for name in [
        "operator",
        "attempt",
        "raw",
        "calibration",
        "delivery",
        "cohort",
    ] {
        assert!(has(
            &duplicate["comparison_gaps"],
            &format!("{name}_not_distinct")
        ));
    }
}

#[test]
fn reserialized_rows_are_not_an_independent_attempt() {
    let bundle = Bundle::new(1);
    bundle.publish();
    let mut repeat = Bundle::new(2);
    repeat.window = bundle.window.clone();
    repeat.cohort = bundle.cohort.clone();
    values(&mut repeat.window["matched"]).reverse();
    values(&mut repeat.cohort["frames"]).reverse();
    repeat.publish();
    let comparison = bundle.report(Some(&repeat))["comparison"].clone();
    assert_eq!(
        comparison["comparison_gaps"],
        json!(["cohort_not_distinct", "delivery_not_distinct"])
    );
    assert_eq!(comparison["conditional_result"], "unverified");
}

#[test]
fn wrong_window_and_unknown_cohort() {
    let mut bundle = Bundle::new(1);
    bundle.window["duration_s"] = json!(120);
    for series in bundle.window["stage_bins"]
        .as_object_mut()
        .unwrap()
        .values_mut()
    {
        values(series).truncate(120);
    }
    bundle.cohort["cohort_size"] = Value::Null;
    let attempt = bundle.assess();
    assert_eq!(attempt["conditional_result"], "unverified");
    assert!(has(&attempt["unverified"], "wrong_window"));
    assert!(has(&attempt["unverified"], "cohort_size_mismatch"));
}

#[test]
fn digest_mismatch_and_absent_ledger() {
    let bundle = Bundle::new(1);
    bundle.publish();
    fs::write(bundle.dir.join("cohort.json"), "null").unwrap();
    fs::remove_file(bundle.dir.join("delivery.json")).unwrap();
    let attempt = bundle.report(None)["original"].clone();
    assert_eq!(attempt["conditional_result"], "unverified");
    assert_eq!(
        attempt["unverified"],
        json!(["cohort_digest_mismatch", "missing_delivery"])
    );
}

#[test]
fn invalid_inputs_are_bounded_and_redacted() {
    let mut bundle = Bundle::new(1);
    bundle.publish();
    let summary = bundle.dir.join("run.json");
    let contents = fs::read_to_string(&summary).unwrap();
    for invalid in [
        contents.replacen('{', "{\"sensitive\":1,", 1),
        contents.replacen('{', "{\"scope\":\"sensitive\",", 1),
        contents.replace("\"attempt\":1", "\"attempt\":true"),
        contents.replace("\"operator\":1", "\"operator\":1.0"),
        format!("{contents}{}", " ".repeat(65_536)),
    ] {
        fs::write(&summary, invalid).unwrap();
        rejected(&bundle.dir.join(""));
    }
    bundle.cohort["frames"][0]["sensitive"] = json!("sensitive");
    bundle.publish();
    rejected(&bundle.dir.join(""));
}
