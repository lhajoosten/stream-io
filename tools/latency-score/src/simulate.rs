use std::collections::BTreeMap;

use serde_json::{Value, json};

use crate::cli::spaced_json;
use crate::delivery;
use crate::endurance::{self, SECONDS, digest};
use crate::input::{Result, SECOND};

fn simulation(attempt: u64, images: u64) -> (Value, Value, Value) {
    let flags = |keys: &[&'static str]| {
        keys.iter()
            .map(|&name| (name, true))
            .collect::<BTreeMap<_, _>>()
    };
    let conditions: BTreeMap<_, _> = endurance::CONDITIONS
        .into_iter()
        .map(|name| (name, digest(name.as_bytes())))
        .collect();
    let summary = json!({
        "scope": "simulated", "attempt": attempt, "operator": attempt, "revision": "a".repeat(40),
        "mode": endurance::mode(), "limits": endurance::limits(), "conditions": conditions,
        "artifacts": {
            "raw": digest(format!("raw {attempt}").as_bytes()),
            "calibration": digest(format!("mapping {attempt}").as_bytes()),
            "delivery": null, "cohort": null,
        },
        "observations": flags(&endurance::OBSERVATIONS), "attestations": flags(&endurance::ATTESTATIONS),
        "counts": {
            "observed_ns": SECONDS * SECOND, "interruptions": 0, "crashes": 0,
            "reconnects": 0, "process_restarts": 0, "audio_dropouts": 0,
            "valid_probes": 36_020, "timing_error_ns": 1_000_000,
        }
    });
    let mut frames = Vec::with_capacity(images as usize);
    let mut matched = Vec::with_capacity(images as usize);
    let mut counts = vec![0; SECONDS as usize];
    let delay = (8 + attempt) * 1_000_000;
    for image in 0..images {
        counts[(image / 60) as usize] += 1;
        matched.push([0, image, image / 60, image * SECOND / 60 + delay]);
        frames.push(json!({
            "stream_epoch": 0, "frame_id": image, "outcome": "matched",
            "lower_ns": delay - 1_000_000, "upper_ns": delay + 1_000_000,
        }));
    }
    let stage_bins: serde_json::Map<_, _> = delivery::STAGES
        .into_iter()
        .map(|name| {
            let counts = if matches!(name, "encoded" | "decoded") {
                json!(counts)
            } else {
                json!(vec![0; SECONDS as usize])
            };
            (name.into(), counts)
        })
        .collect();
    let window = json!({
        "duration_s": SECONDS, "client_start_ns": [0, 0],
        "evidence": {
            "manifest_approved": true, "measurement_qualified": true, "captured": images,
            "first_displays": images, "trace_losses": 0, "observed_ns": SECONDS * SECOND,
            "reconnects": 0, "process_restarts": 0,
        },
        "matched": matched, "dropped": [], "censored": [], "unknown": [], "other_first_displays": [],
        "stage_bins": stage_bins,
    });
    let cohort = json!({
        "cohort_size": images, "frames": frames,
        "evidence": {
            "manifest_approved": true, "measurement_qualified": true, "completeness_limits_met": true,
        }
    });
    (summary, window, cohort)
}

fn assess(attempt: u64) -> Result<endurance::Assessed> {
    let (mut summary, window, cohort) = simulation(attempt, SECONDS * 60);
    // Reconcile exactly the bytes the synthetic bundles used on disk. Keeping
    // those bytes in memory avoids leaving transient bundle files behind.
    let mut ledgers = BTreeMap::new();
    for (name, data) in [("delivery", window), ("cohort", cohort)] {
        let raw = serde_json::to_vec(&data).map_err(|error| error.to_string())?;
        summary["artifacts"][name] = json!(digest(&raw));
        ledgers.insert(name, raw);
    }
    let mut raw = Vec::new();
    spaced_json(&summary, &mut raw).map_err(|error| error.to_string())?;
    endurance::assess(&raw, |name| Ok(ledgers.remove(name)))
}

pub fn run() -> Result<Value> {
    Ok(endurance::combined(assess(1)?, Some(assess(2)?)))
}
