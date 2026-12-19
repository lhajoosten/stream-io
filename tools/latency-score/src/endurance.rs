use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::io;
use std::path::Path;

use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::delivery::{self, Window};
use crate::input::{self, LEDGER_BYTES, Result, SECOND, fields, optional_uint};
use crate::score::{self, Cohort, Frame};

pub const SECONDS: u64 = 3600;
const SUMMARY_BYTES: usize = 65_536;
pub const CONDITIONS: [&str; 9] = [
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
const ARTIFACTS: [&str; 4] = ["raw", "calibration", "delivery", "cohort"];
const CONTINUITY: [&str; 3] = ["observed_ns", "reconnects", "process_restarts"];
const EVENTS: [&str; 2] = ["interruptions", "crashes"];
pub const OBSERVATIONS: [&str; 19] = [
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
pub const ATTESTATIONS: [&str; 6] = [
    "manifest_approved",
    "conditions_as_declared",
    "markers_qualified",
    "clock_qualified",
    "dropout_method_recorded",
    "resource_trends_recorded",
];
const IDENTITY: [&str; 2] = ["attempt", "operator"];

pub fn mode() -> Value {
    json!({"width": 1920, "height": 1080, "fps": 60})
}

pub fn limits() -> Value {
    json!({
        "min_fps_tenths": delivery::MIN_FPS_TENTHS, "max_gap_ns": delivery::MAX_GAP_NS,
        "max_drop_percent": delivery::MAX_DROP_PERCENT, "target_ns": score::TARGET_NS,
    })
}

pub fn digest(raw: &[u8]) -> String {
    format!("{:x}", Sha256::digest(raw))
}

fn read_json(raw: &[u8], limit: usize) -> Result<Value> {
    input::check_size(raw, limit, 1_500_000, 300_000)?;
    input::parse(raw)
}

pub(crate) fn hex(value: &Value, length: usize) -> bool {
    value.is_null()
        || value.as_str().is_some_and(|text| {
            text.len() == length
                && text
                    .bytes()
                    .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
        })
}

fn validate_summary(data: &Value) -> Result<()> {
    validate_summary_fields(
        data,
        &[],
        &["width", "height", "fps"],
        &[
            "min_fps_tenths",
            "max_gap_ns",
            "max_drop_percent",
            "target_ns",
        ],
    )
}

pub(crate) fn validate_summary_fields(
    data: &Value,
    extra: &[&str],
    mode: &[&str],
    limits: &[&str],
) -> Result<()> {
    let mut keys = vec![
        "attempt",
        "operator",
        "scope",
        "revision",
        "conditions",
        "artifacts",
        "observations",
        "attestations",
        "counts",
        "mode",
        "limits",
    ];
    keys.extend_from_slice(extra);
    fields(data, &keys, "run")?;
    validate_common_values(data)?;
    let count_fields: Vec<_> = CONTINUITY
        .into_iter()
        .chain(EVENTS)
        .chain(["audio_dropouts", "valid_probes", "timing_error_ns"])
        .collect();
    for (section, keys) in [
        ("counts", count_fields.as_slice()),
        ("mode", mode),
        ("limits", limits),
    ] {
        for (key, value) in fields(&data[section], keys, section)? {
            optional_uint(value, key)?;
        }
    }
    Ok(())
}

fn validate_common_values(data: &Value) -> Result<()> {
    if !matches!(data["scope"].as_str(), Some("simulated" | "windows_lan")) {
        return Err("invalid scope".into());
    }
    for (section, keys) in [
        ("conditions", CONDITIONS.as_slice()),
        ("artifacts", ARTIFACTS.as_slice()),
    ] {
        if !fields(&data[section], keys, section)?
            .values()
            .all(|value| hex(value, 64))
        {
            return Err("invalid SHA-256".into());
        }
    }
    if !hex(&data["revision"], 40) {
        return Err("invalid revision".into());
    }
    for (section, keys) in [
        ("observations", OBSERVATIONS.as_slice()),
        ("attestations", ATTESTATIONS.as_slice()),
    ] {
        if !fields(&data[section], keys, section)?
            .values()
            .all(|value| value.is_null() || value.is_boolean())
        {
            return Err("invalid attestation".into());
        }
    }
    for name in IDENTITY {
        optional_uint(&data[name], name)?;
    }
    Ok(())
}

pub(crate) type Findings = BTreeSet<String>;

fn checked_object(value: &Value) -> &serde_json::Map<String, Value> {
    value.as_object().expect("validated object")
}

fn check_summary(data: &Value, failed: &mut Findings, gaps: &mut Findings) {
    check_common_summary(data, failed, gaps);
    for (name, expected) in checked_object(&mode()) {
        if data["mode"][name].is_null() {
            gaps.insert(name.clone());
        } else if &data["mode"][name] != expected {
            failed.insert(name.clone());
        }
    }
    if data["limits"] != limits() {
        gaps.insert("unsupported_or_missing_limits".into());
    }
}

pub(crate) fn check_common_summary(data: &Value, failed: &mut Findings, gaps: &mut Findings) {
    check_missing_and_attestations(data, failed, gaps);
    let counts = &data["counts"];
    if counts["valid_probes"].as_u64().unwrap_or(0) < 3 {
        gaps.insert("clock_probes".into());
    }
    for name in EVENTS.into_iter().chain(["reconnects", "process_restarts"]) {
        if counts[name].as_u64().unwrap_or(0) != 0 {
            failed.insert(name.into());
        }
    }
    if counts["observed_ns"]
        .as_u64()
        .is_some_and(|elapsed| elapsed < SECONDS * SECOND)
    {
        failed.insert("short_run".into());
    }
}

fn check_missing_and_attestations(data: &Value, failed: &mut Findings, gaps: &mut Findings) {
    for name in IDENTITY.into_iter().chain(["revision"]) {
        if data[name].is_null() {
            gaps.insert(name.into());
        }
    }
    for section in ["conditions", "artifacts", "counts", "observations"] {
        for (name, value) in checked_object(&data[section]) {
            if value.is_null() {
                gaps.insert(format!("{section}.{name}"));
            }
        }
    }
    // False observations contradict the behavior. Missing or false
    // attestations leave gaps in qualification rather than direct failures.
    for (name, value) in checked_object(&data["observations"]) {
        if value == false {
            failed.insert(name.clone());
        }
    }
    for (name, value) in checked_object(&data["attestations"]) {
        if value != true {
            gaps.insert(name.clone());
        }
    }
}

fn read_ledger(
    summary: &Value,
    name: &str,
    read: &mut impl FnMut(&str) -> Result<Option<Vec<u8>>>,
    gaps: &mut Findings,
) -> Result<Option<Value>> {
    let Some(expected) = summary["artifacts"][name].as_str() else {
        return Ok(None);
    };
    let Some(raw) = read(name)? else {
        gaps.insert(format!("missing_{name}"));
        return Ok(None);
    };
    let ledger = read_json(&raw, LEDGER_BYTES)?;
    if digest(&raw) != expected {
        gaps.insert(format!("{name}_digest_mismatch"));
        return Ok(None);
    }
    if !ledger.is_object() {
        return Err("invalid ledger".into());
    }
    Ok(Some(ledger))
}

fn timing_possible(window: &Window<'_>, frames: &HashMap<(u64, u64), &Frame>, error: u64) -> bool {
    let [lo, hi] = window.bounds.expect("mapped window");
    let (mut lo, mut hi, error) = (i128::from(lo), i128::from(hi), i128::from(error));
    if !window.other.is_empty() {
        let mut last_ids = HashMap::new();
        for &(epoch, id) in frames.keys() {
            let last = last_ids.entry(epoch).or_insert(id);
            *last = (*last).max(id);
        }
        let duration = i128::from(window.seconds * SECOND);
        for &((epoch, id), display) in &window.other {
            if last_ids.get(&epoch).is_some_and(|&last| id > last) {
                hi = hi.min(i128::from(display) - duration + error);
            }
        }
    }

    let mut matched: Vec<_> = window
        .rows
        .iter()
        .filter(|row| row.display.is_some())
        .collect();
    matched.sort_unstable_by_key(|row| row.identity);
    let mut previous_epoch = None;
    let mut previous_start = 0;
    for row in matched {
        let display = i128::from(row.display.expect("matched display"));
        let frame = frames[&row.identity];
        let mut earliest = display - i128::from(frame.upper.expect("matched upper")) - error;
        let latest = display - i128::from(frame.lower.expect("matched lower")) + error;
        let epoch = row.identity.0;
        if previous_epoch == Some(epoch) {
            earliest = earliest.max(previous_start);
        }
        if earliest > latest {
            return false;
        }
        previous_epoch = Some(epoch);
        previous_start = earliest;
        let start = i128::from(row.second * SECOND);
        lo = lo.max(earliest - (start + i128::from(SECOND) - 1));
        hi = hi.min(latest - start);
    }
    lo <= hi
}

pub(crate) fn check_ledgers(
    data: &Value,
    window: Option<&Window<'_>>,
    cohort: Option<&Cohort<'_>>,
    gaps: &mut Findings,
) {
    for (name, evidence) in [
        ("delivery", window.map(|window| window.evidence)),
        ("cohort", cohort.map(|cohort| cohort.evidence)),
    ] {
        let Some(evidence) = evidence else { continue };
        if evidence["manifest_approved"] != data["attestations"]["manifest_approved"] {
            gaps.insert("approval_mismatch".into());
        }
        if evidence["measurement_qualified"] == false {
            gaps.insert(format!("{name}_unqualified"));
        }
    }
    let Some(window) = window else { return };
    if window.seconds != SECONDS {
        gaps.insert("wrong_window".into());
    }
    for key in CONTINUITY {
        if window.evidence[key] != data["counts"][key] {
            gaps.insert(format!("{key}_mismatch"));
        }
    }
    let Some(cohort) = cohort else { return };
    check_frame_ledgers(data, window, cohort, gaps);
}

fn check_frame_ledgers(
    data: &Value,
    window: &Window<'_>,
    cohort: &Cohort<'_>,
    gaps: &mut Findings,
) {
    if window.evidence["captured"].as_u64() != cohort.size {
        gaps.insert("cohort_size_mismatch".into());
    }
    let frames: HashMap<_, _> = cohort
        .frames
        .iter()
        .map(|frame| (frame.identity, frame))
        .collect();
    if frames.len() != window.rows.len()
        || window.rows.iter().any(|row| {
            frames
                .get(&row.identity)
                .is_none_or(|frame| row.outcome != frame.outcome)
        })
    {
        gaps.insert("frame_mismatch".into());
        return;
    }
    if window.bounds.is_some()
        && let Some(error) = data["counts"]["timing_error_ns"].as_u64()
        && !timing_possible(window, &frames, error)
    {
        gaps.insert("timing_mismatch".into());
    }
}

pub(crate) fn delivery_fingerprint(window: &Window<'_>) -> String {
    let mut rows: Vec<_> = window.rows.iter().collect();
    rows.sort_unstable_by_key(|row| (row.outcome.name(), row.identity));
    let mut digest = Sha256::new();
    for row in rows {
        let (epoch, id) = row.identity;
        let outcome = row.outcome.name();
        let second = row.second;
        // Keep the established tuple encoding so fingerprints recognize repackaged rows.
        let encoded = match row.display {
            Some(display) => format!("('{outcome}', {epoch}, {id}, {second}, {display})"),
            None => format!("('{outcome}', {epoch}, {id}, {second})"),
        };
        digest.update(encoded.as_bytes());
    }
    format!("{:x}", digest.finalize())
}

pub(crate) fn cohort_fingerprint(cohort: &Cohort<'_>) -> String {
    let mut rows: Vec<_> = cohort.frames.iter().collect();
    rows.sort_unstable_by_key(|row| row.identity);
    let mut digest = Sha256::new();
    let endpoint =
        |value: Option<u64>| value.map_or_else(|| "None".to_owned(), |ns| ns.to_string());
    for row in rows {
        let (epoch, id) = row.identity;
        let outcome = row.outcome.name();
        let (lo, hi) = (endpoint(row.lower), endpoint(row.upper));
        digest.update(format!("({epoch}, {id}, '{outcome}', {lo}, {hi})").as_bytes());
    }
    format!("{:x}", digest.finalize())
}

fn compact(mut report: Value) -> Value {
    report
        .as_object_mut()
        .expect("delivery report")
        .shift_remove("observed_host_cohort_bins");
    if let Some(client) = report["nominal_client"].as_object_mut() {
        client.shift_remove("unique_bins");
        client.shift_remove("gaps_including_edges_ns");
    }
    report
}

pub(crate) fn result(failed: bool, gaps: bool) -> &'static str {
    if failed {
        "fail"
    } else if gaps {
        "unverified"
    } else {
        "pass"
    }
}

pub struct Assessed {
    data: Value,
    report: Value,
    observations: BTreeMap<&'static str, String>,
}

fn evidence_qualified(data: &Value, gaps: &Findings, coherent: bool) -> bool {
    coherent
        && data["limits"] == limits()
        && !data["conditions"]["manifest"].is_null()
        && !data["artifacts"]["calibration"].is_null()
        && !gaps.contains("clock_probes")
        && !data["counts"]["timing_error_ns"].is_null()
        && [
            "manifest_approved",
            "conditions_as_declared",
            "markers_qualified",
            "clock_qualified",
        ]
        .iter()
        .all(|key| data["attestations"][key] == true)
}

pub fn assess(
    raw: &[u8],
    mut read: impl FnMut(&str) -> Result<Option<Vec<u8>>>,
) -> Result<Assessed> {
    let data = read_json(raw, SUMMARY_BYTES)?;
    validate_summary(&data)?;
    let mut failed = Findings::new();
    let mut gaps = Findings::new();
    check_summary(&data, &mut failed, &mut gaps);
    let mut observations = BTreeMap::new();

    let window = read_ledger(&data, "delivery", &mut read, &mut gaps)?;
    let window = window.as_ref().map(delivery::validate).transpose()?;
    let client = window.as_ref().map(|window| {
        observations.insert("delivery", delivery_fingerprint(window));
        compact(delivery::report(window))
    });
    let cohort = read_ledger(&data, "cohort", &mut read, &mut gaps)?;
    let cohort = cohort.as_ref().map(score::validate).transpose()?;
    let latency = cohort.as_ref().map(|cohort| {
        observations.insert("cohort", cohort_fingerprint(cohort));
        score::report(cohort)
    });

    let mut contradictions = Findings::new();
    check_ledgers(&data, window.as_ref(), cohort.as_ref(), &mut contradictions);
    let coherent = contradictions.is_empty();
    gaps.append(&mut contradictions);
    // Keep diagnostic scores but only promote qualifying evidence.
    let qualified = evidence_qualified(&data, &gaps, coherent);
    let client_decisions = client
        .as_ref()
        .into_iter()
        .flat_map(|report| checked_object(&report["conditional_dispositions"]))
        .map(|(criterion, decision)| (criterion.as_str(), decision));
    let latency_decision = latency
        .as_ref()
        .map(|report| ("latency", &report["conditional_latency_disposition"]));
    for (criterion, decision) in client_decisions.chain(latency_decision) {
        if decision == "unverified" || (criterion != "continuity" && !qualified) {
            gaps.insert(criterion.into());
        } else if decision == "fail" {
            failed.insert(criterion.into());
        }
    }
    let report = json!({
        "summary_sha256": digest(raw), "scope": data["scope"], "counts": data["counts"],
        "conditional_result": result(!failed.is_empty(), !gaps.is_empty()),
        "failed": failed, "unverified": gaps, "latency": latency, "delivery": client,
    });
    Ok(Assessed {
        data,
        report,
        observations,
    })
}

fn compare_artifacts(first: &Assessed, second: &Assessed, gaps: &mut Findings) {
    let (a, b) = (&first.data, &second.data);
    for name in ARTIFACTS {
        let matching_input =
            !a["artifacts"][name].is_null() && a["artifacts"][name] == b["artifacts"][name];
        let matching_rows = first
            .observations
            .get(name)
            .is_some_and(|first| second.observations.get(name) == Some(first));
        if matching_input || matching_rows {
            gaps.insert(format!("{name}_not_distinct"));
        }
    }
}

fn compare(first: &Assessed, second: &Assessed) -> Value {
    let (a, b) = (&first.data, &second.data);
    let mut gaps = Findings::new();
    for name in ["scope", "revision", "mode", "limits"] {
        if a[name] != b[name] {
            gaps.insert(format!("{name}_changed"));
        }
    }
    for name in CONDITIONS {
        if a["conditions"][name] != b["conditions"][name] {
            gaps.insert(format!("{name}_changed"));
        }
    }
    for name in IDENTITY {
        if !a[name].is_null() && a[name] == b[name] {
            gaps.insert(format!("{name}_not_distinct"));
        }
    }
    compare_artifacts(first, second, &mut gaps);

    let outcomes = [
        &first.report["conditional_result"],
        &second.report["conditional_result"],
    ];
    let decision = if gaps.is_empty() {
        result(
            outcomes.iter().any(|decision| *decision == "fail"),
            outcomes.iter().any(|decision| *decision == "unverified"),
        )
    } else {
        "unverified"
    };
    json!({"conditional_result": decision, "comparison_gaps": gaps})
}

pub fn combined(original: Assessed, repeat: Option<Assessed>) -> Value {
    let comparison = repeat
        .as_ref()
        .map(|repeat| compare(&original, repeat))
        .unwrap_or_else(
            || json!({"conditional_result": "unverified", "comparison_gaps": ["missing_repeat"]}),
        );
    json!({
        "original": original.report, "repeat": repeat.map(|run| run.report),
        "comparison": comparison, "hardware_acceptance": "unverified",
    })
}

fn assess_directory(directory: &Path) -> Result<Assessed> {
    let raw = input::read_bounded(&directory.join("run.json"), SUMMARY_BYTES, true)
        .map_err(|error| error.to_string())?;
    assess(&raw, |name| {
        match input::read_bounded(&directory.join(format!("{name}.json")), LEDGER_BYTES, true) {
            Ok(raw) => Ok(Some(raw)),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(error.to_string()),
        }
    })
}

pub fn run(original: &Path, repeat: Option<&Path>) -> Result<Value> {
    let original = assess_directory(original)?;
    let repeat = repeat.map(assess_directory).transpose()?;
    Ok(combined(original, repeat))
}
