use std::ffi::OsStr;
use std::fs;

use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use super::support::{MS, SECOND, Scratch, cli, output_json, update};

const COUNT: u64 = 432_000;

fn digest(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

fn flags(keys: &[&str]) -> Value {
    keys.iter()
        .map(|key| ((*key).to_owned(), json!(true)))
        .collect()
}

fn generate(dir: &Scratch, bitrate: u64, baseline: bool) {
    let epoch = u64::from(baseline) + bitrate;
    let delay_ticks = if baseline { 1440 } else { 1320 };
    let delay_ns = delay_ticks * SECOND / 120_000;
    let mut calibration: Value =
        serde_json::from_str(include_str!("../../calibration-example.json")).unwrap();
    let (start, end) = (120_000u64, 432_120_000u64);
    update(
        &mut calibration["manifest"],
        json!({
            "host_hz": 120_000, "client_hz": 120_000, "start": start, "end": end,
            "drain_ns": 2000 * MS, "cutoff": end + 240_120, "cadence_ns": 100 * MS,
            "max_gap_ns": 300 * MS, "holdout_every": 5,
        }),
    );
    calibration["probes"] = (0..end + 276_120)
        .step_by(12_000)
        .enumerate()
        .map(|(i, time)| json!([i + 1, "ok", time, time + 120, time + 240, time + 360]))
        .collect();
    calibration["frames"] = (0..COUNT)
        .map(|id| {
            let host = start + id * 1000;
            json!([epoch, id, host, "matched", host + delay_ticks])
        })
        .collect();
    calibration["cohort_size"] = json!(COUNT);
    let raw = serde_json::to_vec(&calibration).unwrap();
    let raw_digest = digest(&raw);
    fs::write(dir.join("raw.json"), raw).unwrap();
    drop(calibration);
    let output = cli([
        OsStr::new("calibrate"),
        dir.join("raw.json").as_os_str(),
        OsStr::new("--cohort"),
    ]);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(output.stderr.is_empty());
    let cohort_digest = digest(&output.stdout);
    fs::write(dir.join("cohort.json"), &output.stdout).unwrap();
    drop(output);

    let delivery = json!({
        "profile": {"width":2560,"height":1440,"fps":120,"output_hz":120,"bitrate_mbps":bitrate,"fallback":false},
        "delivery": {
            "duration_s":3600,"client_start_ns":[0,0],
            "evidence":{"manifest_approved":true,"measurement_qualified":true,"trace_losses":0,
                "captured":COUNT,"first_displays":COUNT,"observed_ns":3600*SECOND,"reconnects":0,"process_restarts":0},
            "stage_bins": {"encoded":vec![120;3600],"decoded":vec![120;3600],"coalesced":vec![0;3600],
                "duplicate_arrivals":vec![0;3600],"reordered_arrivals":vec![0;3600],
                "reordered_displays":vec![0;3600],"repeated_displays":vec![0;3600]},
            "matched":(0..COUNT).map(|id| json!([epoch,id,id/120,id*SECOND/120+delay_ns])).collect::<Vec<_>>(),
            "other_first_displays":[],"dropped":[],"censored":[],"unknown":[]
        },
        "schedule":{"qualified":true,"slots":std::iter::once(Value::Null).chain((0..COUNT-1).map(|id| json!([epoch,id]))).collect::<Vec<_>>()},
        "motion":{"continuous":true,"unplanned_interruptions":0}
    });
    let raw = serde_json::to_vec(&delivery).unwrap();
    let delivery_digest = digest(&raw);
    fs::write(dir.join("delivery.json"), raw).unwrap();
    drop(delivery);
    let condition_keys = [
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
    let conditions: serde_json::Map<_, _> = condition_keys
        .iter()
        .map(|key| ((*key).to_owned(), json!(digest(key.as_bytes()))))
        .collect();
    let observations = flags(&[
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
    ]);
    let attestations = flags(&[
        "manifest_approved",
        "conditions_as_declared",
        "markers_qualified",
        "clock_qualified",
        "dropout_method_recorded",
        "resource_trends_recorded",
    ]);
    let revision = if baseline { "a" } else { "b" }.repeat(40);
    let installer = if baseline { "c" } else { "d" }.repeat(64);
    let summary = json!({"scope":"simulated","attempt":if baseline {1} else {2},"operator":1,"revision":revision,
        "mode":{"width":2560,"height":1440,"fps":120},
        "limits":{"min_fps_tenths":1195,"max_gap_ns":50000000,"max_missed_per_thousand":1,"p99_deviation_ns":2000000,"p95_latency_ns":30000000,"p99_latency_ns":50000000},
        "conditions":conditions,"artifacts":{"raw":raw_digest,"calibration":digest(format!("calibration-{bitrate}-{baseline}").as_bytes()),"delivery":delivery_digest,"cohort":cohort_digest},
        "counts":{"observed_ns":3600*SECOND,"reconnects":0,"process_restarts":0,"interruptions":0,"crashes":0,"audio_dropouts":0,"valid_probes":36034,"timing_error_ns":0},
        "observations":observations,"attestations":attestations,
        "package":{"host_revision":revision,"laptop_revision":revision,"host_installer":installer,"laptop_installer":installer},
        "qualification_record":if baseline {Some(digest(b"simulated qualification"))} else {None}});
    fs::write(dir.join("run.json"), serde_json::to_vec(&summary).unwrap()).unwrap();
}

pub fn run(bitrate: u64) {
    let baseline = Scratch::new();
    let candidate = Scratch::new();
    generate(&baseline, bitrate, true);
    generate(&candidate, bitrate, false);
    let rate = bitrate.to_string();
    for dir in [&baseline, &candidate] {
        let score = output_json(cli([
            OsStr::new("score-1440p120"),
            dir.join("cohort.json").as_os_str(),
            OsStr::new(&rate),
        ]));
        assert_eq!(score["selected_bitrate_mbps"], bitrate);
        assert_eq!(score["all_capture"]["sample_size"], COUNT);
        assert_eq!(score["conditional_latency_disposition"], "pass");
        let delivery = output_json(cli([
            OsStr::new("delivery-1440p120"),
            dir.join("delivery.json").as_os_str(),
            OsStr::new(&rate),
        ]));
        assert_eq!(delivery["profile_disposition"], "pass");
        assert_eq!(delivery["timing"]["unique"], COUNT - 1);
        assert_eq!(delivery["timing"]["cadence"], "pass");
        assert_eq!(delivery["scheduled_opportunities"]["disposition"], "pass");
    }
    let report = output_json(cli([
        OsStr::new("packaged-1440p120"),
        candidate.join("").as_os_str(),
        OsStr::new(&rate),
        baseline.join("").as_os_str(),
    ]));
    assert_eq!(report["selected_bitrate_mbps"], bitrate);
    assert_eq!(
        report["candidate"]["conditional_result"], "pass",
        "{report}"
    );
    assert_eq!(report["baseline"]["conditional_result"], "pass", "{report}");
    assert_eq!(report["comparison"]["status"], "comparable", "{report}");
    assert_eq!(report["hardware_acceptance"], "unverified");
}
