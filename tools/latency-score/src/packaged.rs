use std::io;
use std::path::Path;

use serde_json::{Value, json};

use crate::endurance::{self, Findings};
use crate::input::{self, Outcome, Result, fields};
use crate::{delivery, delivery_1440, score, score_1440, segmented};

// A full hour contains 432,000 captures and scheduled opportunities. These
// limits apply only to this command, leaving legacy parser limits unchanged.
const SUMMARY_BYTES: usize = 65_536;
const LEDGER_BYTES: usize = 96 * 1024 * 1024;
const CONTAINERS: usize = 1_500_000;
const COMMAS: usize = 5_000_000;

struct Assessment {
    summary: Value,
    report: Value,
    fingerprints: [Option<String>; 2],
    declaration: Option<Value>,
}

fn parse(raw: &[u8], limit: usize) -> Result<Value> {
    input::check_size(raw, limit, COMMAS, CONTAINERS)?;
    input::parse(raw)
}

fn validate_summary(summary: &Value) -> Result<()> {
    endurance::validate_summary_fields(
        summary,
        &["package", "qualification_record"],
        &["width", "height", "fps"],
        &[
            "min_fps_tenths",
            "max_gap_ns",
            "max_missed_per_thousand",
            "p99_deviation_ns",
            "p95_latency_ns",
            "p99_latency_ns",
        ],
    )
}

fn expected_limits() -> Value {
    json!({"min_fps_tenths": 1195, "max_gap_ns": 50_000_000,
        "max_missed_per_thousand": 1, "p99_deviation_ns": 2_000_000,
        "p95_latency_ns": 30_000_000, "p99_latency_ns": 50_000_000})
}

fn check_package(data: &Value, failed: &mut Findings, gaps: &mut Findings) -> Result<()> {
    let keys = [
        "host_revision",
        "laptop_revision",
        "host_installer",
        "laptop_installer",
    ];
    let package = fields(&data["package"], &keys, "package")?;
    for (name, value) in package {
        let length = if name.ends_with("revision") { 40 } else { 64 };
        if !endurance::hex(value, length) {
            return Err("invalid package identity".into());
        }
        if value.is_null() {
            gaps.insert(format!("package.{name}"));
        }
    }
    if !endurance::hex(&data["qualification_record"], 64) {
        return Err("invalid qualification record".into());
    }
    check_package_identity(data, failed);
    Ok(())
}

fn check_package_identity(data: &Value, failed: &mut Findings) {
    for name in ["host_revision", "laptop_revision"] {
        if !data["revision"].is_null()
            && !data["package"][name].is_null()
            && data["revision"] != data["package"][name]
        {
            failed.insert(format!("package.{name}_mismatch"));
        }
    }
    if !data["package"]["host_revision"].is_null()
        && !data["package"]["laptop_revision"].is_null()
        && data["package"]["host_revision"] != data["package"]["laptop_revision"]
    {
        failed.insert("package.endpoint_revision_mismatch".into());
    }
    if !data["package"]["host_installer"].is_null()
        && !data["package"]["laptop_installer"].is_null()
        && data["package"]["host_installer"] != data["package"]["laptop_installer"]
    {
        failed.insert("package.installer_mismatch".into());
    }
}

fn check_mode(data: &Value, failed: &mut Findings, gaps: &mut Findings) {
    for (name, expected) in [("width", 2560), ("height", 1440), ("fps", 120)] {
        let value = &data["mode"][name];
        if value.is_null() {
            gaps.insert(format!("mode.{name}"));
        } else if value.as_u64() != Some(expected) {
            failed.insert(format!("mode.{name}"));
        }
    }
    if data["limits"] != expected_limits() {
        gaps.insert("unsupported_or_missing_limits".into());
    }
}

fn read_ledger(
    dir: &Path,
    summary: &Value,
    name: &str,
    gaps: &mut Findings,
) -> Result<Option<Value>> {
    let Some(expected) = summary["artifacts"][name].as_str() else {
        return Ok(None);
    };
    let raw = match input::read_bounded(&dir.join(format!("{name}.json")), LEDGER_BYTES, true) {
        Ok(raw) => raw,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            gaps.insert(format!("missing_{name}"));
            return Ok(None);
        }
        Err(error) => return Err(error.to_string()),
    };
    let value = parse(&raw, LEDGER_BYTES)?;
    if endurance::digest(&raw) != expected {
        gaps.insert(format!("{name}_digest_mismatch"));
        return Ok(None);
    }
    Ok(Some(value))
}

fn decision(
    name: &str,
    value: &Value,
    qualified: bool,
    failed: &mut Findings,
    gaps: &mut Findings,
) {
    if !qualified || (value != "pass" && value != "fail") {
        gaps.insert(name.into());
    } else if value == "fail" {
        failed.insert(name.into());
    }
}

fn check_counts(data: &Value, failed: &mut Findings, gaps: &mut Findings) {
    if data["counts"]["audio_dropouts"]
        .as_u64()
        .is_some_and(|count| count > 0)
    {
        failed.insert("audio_dropouts".into());
    }
    if data["counts"]["observed_ns"]
        .as_u64()
        .is_some_and(|duration| duration > endurance::SECONDS * input::SECOND)
    {
        gaps.insert("observed_duration_mismatch".into());
    }
}

fn evidence_qualified(
    window: Option<&delivery::Window<'_>>,
    cohort: Option<&score::Cohort<'_>>,
) -> bool {
    let (Some(window), Some(cohort)) = (window, cohort) else {
        return false;
    };
    delivery::evidence_status(window).1
        && window.bounds.is_some()
        && window
            .rows
            .iter()
            .all(|row| row.outcome != Outcome::Censored)
        && cohort.size.is_some_and(|size| size > 0)
        && score::EVIDENCE
            .iter()
            .all(|key| cohort.evidence[key] == true)
}

fn summary_qualified(failed: &Findings, gaps: &Findings) -> bool {
    failed.is_empty() && gaps.is_empty()
}

fn assess(dir: &Path, rate: u16, segmented_mode: bool) -> Result<Assessment> {
    let raw = input::read_bounded(&dir.join("run.json"), SUMMARY_BYTES, true)
        .map_err(|e| e.to_string())?;
    let data = parse(&raw, SUMMARY_BYTES)?;
    validate_summary(&data)?;
    let mut failed = Findings::new();
    let mut gaps = Findings::new();
    endurance::check_common_summary(&data, &mut failed, &mut gaps);
    check_package(&data, &mut failed, &mut gaps)?;
    check_mode(&data, &mut failed, &mut gaps);
    check_counts(&data, &mut failed, &mut gaps);
    let delivery = read_ledger(dir, &data, "delivery", &mut gaps)?;
    let cohort = read_ledger(dir, &data, "cohort", &mut gaps)?;
    let window = delivery
        .as_ref()
        .map(|d| delivery::validate(&d["delivery"]))
        .transpose()?;
    let frames = cohort.as_ref().map(score::validate).transpose()?;
    endurance::check_ledgers(&data, window.as_ref(), frames.as_ref(), &mut gaps);
    let declaration = load_declaration(&delivery, segmented_mode, &mut gaps)?;
    let continuous = delivery
        .as_ref()
        .map(|d| {
            if segmented_mode {
                delivery_1440::report_segmented(d, rate)
            } else {
                delivery_1440::report(d, rate)
            }
        })
        .transpose()?;
    let motion = select_motion(
        segmented_mode,
        &continuous,
        MotionInputs {
            declaration: &declaration,
            delivery: &delivery,
            window: &window,
            frames: &frames,
        },
        rate,
    )?;
    // Findings already include missing attribution and evidence, conflicting
    // metadata and direct run failures. Keep scorer results diagnostic until
    // all of those prerequisites are established.
    let qualified = promote_measurements(
        motion.as_ref(),
        scoring_qualified(
            segmented_mode,
            &failed,
            &gaps,
            window.as_ref(),
            frames.as_ref(),
        ),
    );
    let latency = frames.as_ref().map(|c| score_1440::report(c, rate));
    check_scores(
        segmented_mode,
        ScoreReports {
            motion: &motion,
            continuous: &continuous,
            latency: &latency,
        },
        qualified,
        FindingSets {
            failed: &mut failed,
            gaps: &mut gaps,
        },
    );
    let fingerprints = [
        window.as_ref().map(endurance::delivery_fingerprint),
        frames.as_ref().map(endurance::cohort_fingerprint),
    ];
    let report = json!({"summary_sha256": endurance::digest(&raw), "scope": data["scope"], "counts": data["counts"],
        "revision": data["revision"], "package": data["package"], "qualification_record": data["qualification_record"],
        "conditional_result": endurance::result(!failed.is_empty(), !gaps.is_empty()),
        "failed": failed, "unverified": gaps, "delivery": motion, "latency": latency});
    Ok(Assessment {
        summary: data,
        report,
        fingerprints,
        declaration,
    })
}

fn load_declaration(
    delivery: &Option<Value>,
    enabled: bool,
    gaps: &mut Findings,
) -> Result<Option<Value>> {
    if !enabled {
        return Ok(None);
    }
    let Some(delivery) = delivery else {
        return Ok(None);
    };
    let value = &delivery["segments"];
    segmented::validate(value)?;
    if value["approved"] != true {
        gaps.insert("segment_declaration_unapproved".into());
    }
    Ok(Some(value.clone()))
}

fn segmented_motion(
    declaration: &Option<Value>,
    delivery: &Option<Value>,
    window: &Option<delivery::Window<'_>>,
    frames: &Option<score::Cohort<'_>>,
    rate: u16,
) -> Result<Option<Value>> {
    let (Some(declaration), Some(delivery), Some(window), Some(frames)) =
        (declaration, delivery, window, frames)
    else {
        return Ok(None);
    };
    segmented::report(delivery, declaration, window, frames, rate).map(Some)
}

struct MotionInputs<'a, 'b> {
    declaration: &'a Option<Value>,
    delivery: &'a Option<Value>,
    window: &'a Option<delivery::Window<'b>>,
    frames: &'a Option<score::Cohort<'b>>,
}

fn select_motion(
    enabled: bool,
    continuous: &Option<Value>,
    inputs: MotionInputs<'_, '_>,
    rate: u16,
) -> Result<Option<Value>> {
    if enabled {
        segmented_motion(
            inputs.declaration,
            inputs.delivery,
            inputs.window,
            inputs.frames,
            rate,
        )
    } else {
        Ok(continuous.clone())
    }
}

struct ScoreReports<'a> {
    motion: &'a Option<Value>,
    continuous: &'a Option<Value>,
    latency: &'a Option<Value>,
}

struct FindingSets<'a> {
    failed: &'a mut Findings,
    gaps: &'a mut Findings,
}

fn check_scores(
    enabled: bool,
    reports: ScoreReports<'_>,
    qualified: bool,
    findings: FindingSets<'_>,
) {
    if enabled {
        check_segmented(
            reports.motion,
            reports.continuous,
            qualified,
            findings.failed,
            findings.gaps,
        );
    } else {
        check_decisions(
            reports.motion,
            reports.latency,
            qualified,
            findings.failed,
            findings.gaps,
        );
    }
}

fn promote_measurements(motion: Option<&Value>, qualified: bool) -> bool {
    qualified
        && motion.is_some_and(|report| {
            report["profile_disposition"] == "pass" && report["motion_continuity"] == "pass"
        })
}

fn scoring_qualified(
    segmented: bool,
    failed: &Findings,
    gaps: &Findings,
    window: Option<&delivery::Window<'_>>,
    frames: Option<&score::Cohort<'_>>,
) -> bool {
    let run_failures_only = failed.iter().all(|name| {
        matches!(
            name.as_str(),
            "audio_dropouts" | "interruptions" | "crashes"
        )
    });
    (summary_qualified(failed, gaps) || (segmented && gaps.is_empty() && run_failures_only))
        && evidence_qualified(window, frames)
}

fn check_decisions(
    motion: &Option<Value>,
    latency: &Option<Value>,
    qualified: bool,
    failed: &mut Findings,
    gaps: &mut Findings,
) {
    if let Some(report) = motion {
        for (name, value) in [
            ("profile", &report["profile_disposition"]),
            ("continuity", &report["continuity"]),
            ("motion_continuity", &report["motion_continuity"]),
        ] {
            decision(name, value, true, failed, gaps);
        }
        for (name, value) in [
            ("cadence", &report["timing"]["cadence"]),
            ("pacing", &report["timing"]["pacing"]),
            ("motion_gap", &report["timing"]["motion_gap"]),
            (
                "opportunities",
                &report["scheduled_opportunities"]["disposition"],
            ),
        ] {
            decision(name, value, qualified, failed, gaps);
        }
    }
    if let Some(report) = latency {
        decision(
            "latency",
            &report["conditional_latency_disposition"],
            qualified,
            failed,
            gaps,
        );
    }
}

fn compare(candidate: &Assessment, baseline: &Assessment) -> Value {
    let mut gaps = Findings::new();
    compare_inputs(candidate, baseline, &mut gaps);
    let status = if gaps.is_empty() && candidate.report["conditional_result"] == "pass" {
        "comparable"
    } else {
        "unverified"
    };
    json!({"status": status, "gaps": gaps,
        "candidate_latency": candidate.report["latency"]["all_capture"],
        "baseline_latency": baseline.report["latency"]["all_capture"],
        "candidate_delivery": candidate.report["delivery"]["timing"],
        "baseline_delivery": baseline.report["delivery"]["timing"]})
}

fn compare_inputs(candidate: &Assessment, baseline: &Assessment, gaps: &mut Findings) {
    let (a, b) = (&candidate.summary, &baseline.summary);
    for key in ["scope", "mode", "limits", "conditions"] {
        if a[key] != b[key] {
            gaps.insert(format!("{key}_changed"));
        }
    }
    if candidate.declaration != baseline.declaration {
        gaps.insert("segment_declaration_changed".into());
    }
    if b["qualification_record"].is_null() {
        gaps.insert("baseline_qualification_record_missing".into());
    }
    if baseline.report["conditional_result"] != "pass" {
        gaps.insert("baseline_not_passing".into());
    }
    if !a["revision"].is_null() && a["revision"] == b["revision"] {
        gaps.insert("revision_reused".into());
    }
    if !a["package"]["host_installer"].is_null()
        && a["package"]["host_installer"] == b["package"]["host_installer"]
    {
        gaps.insert("installer_reused".into());
    }
    compare_artifacts(candidate, baseline, gaps);
}

fn compare_artifacts(candidate: &Assessment, baseline: &Assessment, gaps: &mut Findings) {
    let (a, b) = (&candidate.summary, &baseline.summary);
    for (i, name) in ["delivery", "cohort"].into_iter().enumerate() {
        if candidate.fingerprints[i].is_some()
            && candidate.fingerprints[i] == baseline.fingerprints[i]
        {
            gaps.insert(format!("{name}_rows_reused"));
        }
    }
    for name in ["raw", "calibration", "delivery", "cohort"] {
        if !a["artifacts"][name].is_null() && a["artifacts"][name] == b["artifacts"][name] {
            gaps.insert(format!("{name}_reused"));
        }
    }
}

pub fn run(candidate: &Path, rate: u16, baseline: Option<&Path>) -> Result<Value> {
    let candidate = assess(candidate, rate, false)?;
    let baseline = baseline.map(|dir| assess(dir, rate, false)).transpose()?;
    let comparison = baseline
        .as_ref()
        .map(|b| compare(&candidate, b))
        .unwrap_or_else(|| json!({"status": "unverified", "gaps": ["baseline_absent"]}));
    Ok(
        json!({"selected_bitrate_mbps": rate, "candidate": candidate.report,
        "baseline": baseline.map(|b| b.report), "comparison": comparison, "hardware_acceptance": "unverified",
        "unverified_gates": ["connect", "motion", "pacing", "latency", "gameplay", "session_safety", "endurance", "reproduction"]}),
    )
}

fn check_segmented(
    motion: &Option<Value>,
    continuous: &Option<Value>,
    qualified: bool,
    failed: &mut Findings,
    gaps: &mut Findings,
) {
    if let Some(report) = continuous {
        for (name, value) in [
            ("profile", &report["profile_disposition"]),
            ("continuity", &report["continuity"]),
        ] {
            decision(name, value, true, failed, gaps);
        }
        if report["motion_continuity"] == "fail" {
            failed.insert("motion_continuity".into());
        }
    }
    let Some(report) = motion else {
        gaps.insert("segments_unavailable".into());
        return;
    };
    decision(
        "motion_continuity",
        &report["motion_continuity"],
        true,
        failed,
        gaps,
    );
    if let Some(windows) = report["windows"].as_array() {
        for (index, window) in windows
            .iter()
            .enumerate()
            .filter(|(_, w)| w["kind"] == "motion")
        {
            for (name, value) in [
                ("cadence", &window["timing"]["cadence"]),
                ("pacing", &window["timing"]["pacing"]),
                ("motion_gap", &window["timing"]["motion_gap"]),
                (
                    "opportunities",
                    &window["scheduled_opportunities"]["disposition"],
                ),
                (
                    "latency",
                    &window["latency"]["conditional_latency_disposition"],
                ),
            ] {
                decision(
                    &format!("window_{index}.{name}"),
                    value,
                    qualified,
                    failed,
                    gaps,
                );
            }
        }
    }
}

pub fn run_segmented(candidate: &Path, rate: u16, baseline: Option<&Path>) -> Result<Value> {
    let candidate = assess(candidate, rate, true)?;
    let baseline = baseline.map(|dir| assess(dir, rate, true)).transpose()?;
    let comparison = baseline
        .as_ref()
        .map(|b| {
            let mut result = compare(&candidate, b);
            result["candidate_windows"] = candidate.report["delivery"]["windows"].clone();
            result["baseline_windows"] = b.report["delivery"]["windows"].clone();
            result
        })
        .unwrap_or_else(|| json!({"status":"unverified", "gaps":["baseline_absent"]}));
    Ok(
        json!({"selected_bitrate_mbps":rate, "candidate":candidate.report, "baseline":baseline.map(|b| b.report), "comparison":comparison, "hardware_acceptance":"unverified", "unverified_gates":["connect", "motion", "pacing", "latency", "gameplay", "session_safety", "endurance", "reproduction"]}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn assessment(revision: &str, installer: &str, label: &str) -> Assessment {
        let summary = json!({"scope":"simulated", "mode":{"fps":120}, "limits":{}, "conditions":{},
            "revision":revision, "package":{"host_installer":installer},
            "qualification_record":"record", "artifacts":{"raw":label,"calibration":label,"delivery":label,"cohort":label}});
        let report = json!({"conditional_result":"pass","latency":{"all_capture":{"p95":{"upper_ns":4}}},"delivery":{"timing":{"unique":432000}}});
        Assessment {
            summary,
            report,
            fingerprints: [Some(label.into()), Some(label.into())],
            declaration: None,
        }
    }

    #[test]
    fn comparison_needs_distinct_builds_and_matching_conditions() {
        let candidate = assessment("new", "new-installer", "new-data");
        let mut baseline = assessment("old", "old-installer", "old-data");
        assert_eq!(compare(&candidate, &baseline)["status"], "comparable");
        baseline.summary["conditions"]["workload"] = json!("changed");
        let result = compare(&candidate, &baseline);
        assert_eq!(result["status"], "unverified");
        assert!(
            result["gaps"]
                .as_array()
                .unwrap()
                .contains(&json!("conditions_changed"))
        );
        baseline.summary["conditions"] = json!({});
        baseline.summary["revision"] = json!("new");
        baseline.summary["package"]["host_installer"] = json!("new-installer");
        let result = compare(&candidate, &baseline);
        assert!(
            result["gaps"]
                .as_array()
                .unwrap()
                .contains(&json!("revision_reused"))
        );
        assert!(
            result["gaps"]
                .as_array()
                .unwrap()
                .contains(&json!("installer_reused"))
        );
    }
}
