use serde_json::{Value, json};
use std::{cell::Cell, fs, io::Write, path::PathBuf, process::Command};

static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

struct Pair {
    dir: PathBuf,
    host: Value,
    laptop: Value,
    next_run: Cell<usize>,
}

impl Pair {
    fn new(rate: u32) -> Self {
        let report = |host, stages: &[u8]| {
            let events: Vec<_> = [0, 3]
                .into_iter()
                .flat_map(|tick| {
                    stages.iter().map(move |&code| {
                        json!([
                            code,
                            tick,
                            if tick == 3 && code == 3 {
                                9000
                            } else if tick == 0 && code == 5 {
                                12000
                            } else if matches!(code, 6 | 20) {
                                0
                            } else {
                                1000
                            },
                            match code {
                                1 => u32::from(tick == 3),
                                11 =>
                                    if tick == 0 {
                                        1
                                    } else {
                                        2
                                    },
                                12 => u32::from(tick == 0),
                                20 => 1,
                                _ => 0,
                            }
                        ])
                    })
                })
                .collect();
            json!({"version":1,"paired":true,"run":vec![42; 16],"host":host,"height":1440,"fps":120,"mbps":rate,"seconds":15,"outcome":"complete","observed":events.len(),"events":events,"incident":null,"secret":"private-sentinel"})
        };
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../.swarm");
        fs::create_dir_all(&root).unwrap();
        let dir = loop {
            let candidate = root.join(format!(
                "stream-replay-stages-{}-{rate}-{}",
                std::process::id(),
                NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
            ));
            match fs::create_dir(&candidate) {
                Ok(()) => break candidate,
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(error) => panic!("cannot create test directory: {error}"),
            }
        };
        let mut host = report(true, &[1, 20, 3, 11, 12]);
        let events = host["events"].as_array_mut().unwrap();
        let first_ack = events.remove(4);
        events.insert(8, first_ack);
        Self {
            dir,
            host,
            laptop: report(false, &[13, 19, 5, 6, 7]),
            next_run: Cell::new(0),
        }
    }

    fn run(&self, command: &str) -> std::process::Output {
        let run = self.next_run.get();
        self.next_run.set(run + 1);
        let h = self.dir.join(format!("host-{run}.json"));
        let l = self.dir.join(format!("laptop-{run}.json"));
        for (path, report) in [(&h, &self.host), (&l, &self.laptop)] {
            let mut file = fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(path)
                .unwrap();
            file.write_all(report.to_string().as_bytes()).unwrap();
        }
        Command::new(env!("CARGO_BIN_EXE_stream-replay"))
            .args([command, h.to_str().unwrap(), l.to_str().unwrap()])
            .output()
            .unwrap()
    }
}

impl Drop for Pair {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.dir).unwrap();
    }
}

fn find<'a>(summary: &'a Value, side: &str, name: &str) -> &'a Value {
    summary[side]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["name"] == name)
        .unwrap()
}

#[test]
fn stages_report_actual_numeric_observations_and_reject_bad_pairs() {
    for rate in [60, 120] {
        let mut pair = Pair::new(rate);
        let output = pair.run("stages");
        assert!(output.status.success());
        let text = String::from_utf8(output.stdout).unwrap();
        assert!(!text.contains("private-sentinel"));
        let summary: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(summary["fps"], 120);
        assert_eq!(summary["mbps"], rate);
        assert_eq!(summary["outcome"], "complete");
        assert_eq!(summary["new_captures"], 1);
        assert_eq!(summary["refresh_captures"], 1);
        assert_eq!(
            summary["peak_outstanding_after_send"],
            json!({"pictures":2,"tick":3})
        );
        assert_eq!(
            find(&summary, "laptop", "bgra_conversion")["max_duration"],
            json!({"us":0,"tick":0})
        );
        assert!(find(&summary, "host", "encoder_input")["max_duration"].is_null());
        assert_eq!(
            find(&summary, "host", "encoder_input_to_output")["max_duration"],
            json!({"us":9000,"tick":3})
        );
        assert_eq!(
            find(&summary, "laptop", "texture_readback")["max_duration"],
            json!({"us":12000,"tick":0})
        );
        assert_eq!(
            find(&summary, "host", "capture_poll")["last_observed_tick"],
            3
        );
        assert_eq!(find(&summary, "host", "full_window_ack_wait")["count"], 0);
        assert!(find(&summary, "host", "full_window_ack_wait")["max_duration"].is_null());
        // Optional helper rows can arrive out of execution order. Their last tick
        // follows receipt order, while equal maximum durations choose the earlier tick.
        pair.host["events"]
            .as_array_mut()
            .unwrap()
            .extend([json!([2, 3, 7000, 0]), json!([2, 0, 7000, 0])]);
        pair.host["observed"] = json!(12);
        let reordered = pair.run("stages");
        assert!(reordered.status.success());
        let reordered: Value = serde_json::from_slice(&reordered.stdout).unwrap();
        let conversion = find(&reordered, "host", "conversion_submission");
        assert_eq!(conversion["last_observed_tick"], 0);
        assert_eq!(conversion["max_duration"], json!({"us":7000,"tick":0}));
        let legacy = pair.run("import");
        assert!(legacy.status.success());
        let legacy: Value = serde_json::from_slice(&legacy.stdout).unwrap();
        assert!(legacy["schedule"][0].as_str().unwrap().starts_with("N..R"));
        pair.laptop["events"][1][1] = json!(2);
        assert!(!pair.run("stages").status.success());
        pair.laptop["events"][1][1] = json!(0);
        pair.laptop["observed"] = json!(999);
        assert!(!pair.run("stages").status.success());
        pair.laptop["observed"] = json!(10);
        pair.laptop["run"][0] = json!(43);
        assert!(!pair.run("stages").status.success());
    }
}

#[test]
fn interruption_and_cancellation_remain_distinct() {
    let mut pair = Pair::new(60);
    pair.host["outcome"] = json!("failed");
    pair.laptop["outcome"] = json!("failed");
    pair.host["incident"] =
        json!({"encoder_category":"mismatch","helper_exit":4,"cause":"private-sentinel"});
    pair.laptop["incident"] = json!({"cause":"unexpected_eof"});
    pair.host["events"]
        .as_array_mut()
        .unwrap()
        .retain(|e| !(e[0] == 12 && e[1] == 3));
    let events = pair.host["events"].as_array_mut().unwrap();
    events.extend([
        json!([1, 5, 400, 0]),
        json!([2, 5, 100, 0]),
        json!([4, 5, 0, 1]),
        json!([18, 5, 0, 1]),
    ]);
    pair.host["observed"] = json!(events.len());
    pair.laptop["events"]
        .as_array_mut()
        .unwrap()
        .retain(|e| e[1] == 0 || ![19, 5, 6, 7].contains(&e[0].as_u64().unwrap()));
    let events = pair.laptop["events"].as_array_mut().unwrap();
    events.push(json!([8, 3, 0, 2]));
    pair.laptop["observed"] = json!(events.len());
    let output = pair.run("stages");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let text = String::from_utf8(output.stdout).unwrap();
    assert!(!text.contains("private-sentinel"));
    let summary: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(summary["outcome"], "encoder_mismatch");
    assert_eq!(summary["unacknowledged_sends"], 1);
    assert_eq!(summary["received_without_paint"], 1);
    pair.host["outcome"] = json!("cancelled");
    pair.host["incident"] = json!({"helper_exit":5,"cause":"private-sentinel"});
    pair.host["events"] = json!([]);
    pair.host["observed"] = json!(0);
    pair.laptop["events"] = json!([]);
    pair.laptop["observed"] = json!(0);
    let output = pair.run("stages");
    assert!(output.status.success());
    let summary: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(summary["outcome"], "cancelled_before_video");
    assert_eq!(find(&summary, "host", "capture_poll")["count"], 0);
    assert!(summary["peak_outstanding_after_send"].is_null());
    assert_eq!(summary["new_captures"], 0);
    assert_eq!(summary["refresh_captures"], 0);
}

#[test]
fn stages_reject_unknown_and_wrong_role_events_without_changing_import() {
    for (host, code) in [(true, 13), (false, 11), (true, 255), (false, 255)] {
        let mut pair = Pair::new(60);
        let report = if host {
            &mut pair.host
        } else {
            &mut pair.laptop
        };
        report["events"]
            .as_array_mut()
            .unwrap()
            .push(json!([code, 0, 0, 0]));
        report["observed"] = json!(11);
        assert!(pair.run("import").status.success());
        let output = pair.run("stages");
        assert!(!output.status.success());
        assert!(output.stdout.is_empty());
    }
}

#[test]
fn stages_reject_impossible_rows_and_orphan_pictures() {
    for (code, value) in [(11, 0), (11, u32::MAX), (12, 2), (20, 5)] {
        let mut pair = Pair::new(60);
        let event = pair.host["events"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .find(|event| event[0] == code)
            .unwrap();
        event[3] = json!(value);
        assert!(pair.run("import").status.success());
        let output = pair.run("stages");
        assert!(!output.status.success());
        assert!(output.stdout.is_empty());
    }
    for (host, row) in [
        (false, json!([5, 1799, 30000, 0])),
        (true, json!([4, 3, 1, 1])),
        (true, json!([16, 3, 0, 1])),
        (true, json!([17, 3, 0, 0])),
        (false, json!([8, 3, 0, 4])),
        (false, json!([9, 1799, 1, 0])),
        (false, json!([21, 3, 0, 17])),
        (false, json!([14, 3, 0, 1])),
    ] {
        let mut pair = Pair::new(60);
        let report = if host {
            &mut pair.host
        } else {
            &mut pair.laptop
        };
        let events = report["events"].as_array_mut().unwrap();
        events.push(row);
        report["observed"] = json!(events.len());
        assert!(pair.run("import").status.success());
        let output = pair.run("stages");
        assert!(!output.status.success());
        assert!(output.stdout.is_empty());
    }
}

#[test]
fn stages_accept_async_gaps_waits_and_repeated_oldest_tick() {
    let mut pair = Pair::new(60);
    let events = pair.host["events"].as_array_mut().unwrap();
    let first_send = events.iter().position(|event| event[0] == 11).unwrap();
    events.insert(first_send + 1, json!([17, 0, 2000, 1]));
    let second_send = events.iter().rposition(|event| event[0] == 11).unwrap();
    events.insert(second_send + 1, json!([17, 0, 4000, 2]));
    events.insert(second_send + 2, json!([16, 0, 2000, 2]));
    pair.host["observed"] = json!(events.len());
    let events = pair.laptop["events"].as_array_mut().unwrap();
    events.extend([
        json!([9, 1799, 0, 0]),
        json!([10, 1799, 2000, 0]),
        json!([21, 3, 0, 1]),
    ]);
    pair.laptop["observed"] = json!(events.len());
    let output = pair.run("stages");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let summary: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(find(&summary, "host", "oldest_pending_at_send")["count"], 2);
    assert_eq!(
        find(&summary, "laptop", "waiting_screen_start")["last_observed_tick"],
        1799
    );
}

#[test]
fn stages_reject_inconsistent_transport_and_helper_observations() {
    for (code, value) in [(11, 2), (12, 0)] {
        let mut pair = Pair::new(60);
        let row = pair.host["events"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .find(|row| row[0] == code)
            .unwrap();
        row[3] = json!(value);
        assert!(pair.run("import").status.success());
        let output = pair.run("stages");
        assert!(!output.status.success());
        assert!(output.stdout.is_empty());
    }
    for row in [
        json!([16, 0, 100, 2]),
        json!([16, 3, 100, 2]),
        json!([17, 1799, 100, 1]),
        json!([17, 0, 100, 2]),
        json!([2, 1799, 100, 0]),
        json!([4, 1799, 0, 1]),
        json!([18, 1799, 0, 1]),
    ] {
        let mut pair = Pair::new(60);
        let events = pair.host["events"].as_array_mut().unwrap();
        // Insert after the first send, where only tick zero is outstanding.
        let index = events.iter().position(|event| event[0] == 11).unwrap() + 1;
        events.insert(index, row);
        pair.host["observed"] = json!(events.len());
        assert!(pair.run("import").status.success());
        let output = pair.run("stages");
        assert!(!output.status.success());
        assert!(output.stdout.is_empty());
    }
    let mut pair = Pair::new(60);
    let events = pair.laptop["events"].as_array_mut().unwrap();
    events.push(json!([8, 3, 0, 2]));
    pair.laptop["observed"] = json!(events.len());
    assert!(pair.run("import").status.success());
    let output = pair.run("stages");
    assert!(!output.status.success());
    assert!(output.stdout.is_empty());
}

fn control_pair(rate: u32) -> Pair {
    let mut pair = Pair::new(rate);
    pair.host["fps"] = json!(60);
    pair.laptop["fps"] = json!(60);
    let events = pair.host["events"].as_array_mut().unwrap();
    let ack = events.remove(8);
    events.insert(4, ack);
    for event in events.iter_mut() {
        if event[0] == 11 {
            event[3] = json!(1);
        }
        if event[0] == 12 {
            event[3] = json!(0);
        }
    }
    events.insert(4, json!([17, 0, 1000, 1]));
    let send = events.iter().rposition(|event| event[0] == 11).unwrap();
    events.insert(send + 1, json!([17, 3, 1000, 1]));
    pair.host["observed"] = json!(events.len());
    pair
}

#[test]
fn control_stages_accept_supported_rates_and_last_tick() {
    for rate in [8, 120, 240] {
        let mut pair = control_pair(rate);
        for report in [&mut pair.host, &mut pair.laptop] {
            for event in report["events"]
                .as_array_mut()
                .unwrap()
                .iter_mut()
                .filter(|e| e[1] == 3)
            {
                event[1] = json!(899);
            }
        }
        let output = pair.run("stages");
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let summary: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(summary["fps"], 60);
        assert_eq!(summary["mbps"], rate);
        assert_eq!(
            summary["peak_outstanding_after_send"],
            json!({"pictures":1,"tick":0})
        );
        assert_eq!(find(&summary, "host", "send")["last_observed_tick"], 899);
        assert_eq!(find(&summary, "host", "oldest_pending_at_send")["count"], 2);
        assert!(!pair.run("import").status.success());
    }
}

#[test]
fn control_stages_reject_mismatched_profiles_out_of_range_ticks_and_window() {
    let mut shared_target = control_pair(120);
    assert!(shared_target.run("stages").status.success());
    shared_target.laptop["fps"] = json!(120);
    let mixed = shared_target.run("stages");
    assert!(!mixed.status.success());
    assert!(mixed.stdout.is_empty());
    assert!(
        String::from_utf8_lossy(&mixed.stderr)
            .contains("different runs, frame rates or bitrate targets")
    );
    let mut pair = control_pair(8);
    assert!(pair.run("stages").status.success());
    pair.laptop["fps"] = json!(120);
    assert!(!pair.run("stages").status.success());
    pair.laptop["fps"] = json!(60);
    pair.laptop["mbps"] = json!(120);
    assert!(!pair.run("stages").status.success());
    pair.laptop["mbps"] = json!(8);
    pair.laptop["events"][0][1] = json!(900);
    assert!(!pair.run("stages").status.success());
    pair.laptop["events"][0][1] = json!(0);
    pair.host["events"][3][3] = json!(2);
    assert!(!pair.run("stages").status.success());
    pair.host["events"][3][3] = json!(1);
    pair.host["mbps"] = json!(60);
    pair.laptop["mbps"] = json!(60);
    assert!(!pair.run("stages").status.success());
}

#[test]
fn inspect_reports_interruptions_unpainted_and_truncated_histories() {
    let mut pair = Pair::new(60);
    pair.host["outcome"] = json!("timeout");
    pair.host["incident"] = json!({"cause":"private-sentinel"});
    pair.laptop["outcome"] = json!("failed");
    let events = pair.laptop["events"].as_array_mut().unwrap();
    events.retain(|e| !(e[0] == 7 && e[1] == 3));
    events.push(json!([8, 3, 0, 2]));
    pair.laptop["observed"] = json!(events.len());
    let output = pair.run("inspect");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let text = String::from_utf8(output.stdout).unwrap();
    assert!(!text.contains("private-sentinel"));
    let result: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(result["last_common_sent_received_tick"], 3);
    assert_eq!(result["laptop"]["history"], "complete");
    assert_eq!(result["host"]["outcome"], "other_interruption");
    assert_eq!(
        result["laptop"]["retained_receives_without_retained_paint"],
        1
    );
    assert_eq!(
        result["laptop"]["last_observed_stage"],
        json!({"name":"withheld_picture", "tick":3})
    );
    assert!(!pair.run("stages").status.success());
    assert!(!pair.run("import").status.success());
    let h = pair.dir.join("ineligible-host.json");
    let l = pair.dir.join("ineligible-laptop.json");
    fs::write(&h, pair.host.to_string()).unwrap();
    fs::write(&l, pair.laptop.to_string()).unwrap();
    let replay = Command::new(env!("CARGO_BIN_EXE_stream-replay"))
        .args([
            "pair",
            h.to_str().unwrap(),
            h.to_str().unwrap(),
            l.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(!replay.status.success());
    assert!(replay.stdout.is_empty());
    assert!(String::from_utf8_lossy(&replay.stderr).contains("unsupported outcome pair"));

    let events = pair.host["events"].as_array_mut().unwrap();
    let original = std::mem::take(events);
    // Fill an extended tail, then evict its oldest observed event.
    events.extend((0..32758).map(|tick| json!([2, tick % 1800, 1, 0])));
    events.extend(original);
    pair.host["observed"] = json!(32769);
    let output = pair.run("inspect");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let result: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(result["host"]["history"], "truncated");
    assert_eq!(result["host"]["observed_events"], 32769);
    assert_eq!(result["host"]["retained_events"], 32768);
    assert!(!pair.run("stages").status.success());
    assert!(!pair.run("import").status.success());
    for event in pair.laptop["events"].as_array_mut().unwrap() {
        if event[1] == 3 {
            event[1] = json!(4);
        }
    }
    assert!(!pair.run("inspect").status.success());
    for event in pair.laptop["events"].as_array_mut().unwrap() {
        if event[1] == 4 {
            event[1] = json!(3);
        }
    }
    pair.host["events"].as_array_mut().unwrap().remove(0);
    assert!(!pair.run("inspect").status.success());
}

#[test]
fn inspect_rejects_malformed_and_unbound_histories() {
    for (host, row) in [
        (true, json!([13, 0, 0, 0])),
        (false, json!([11, 0, 0, 1])),
        (true, json!([255, 0, 0, 0])),
        (false, json!([7, 1800, 0, 0])),
    ] {
        let mut pair = Pair::new(60);
        let report = if host {
            &mut pair.host
        } else {
            &mut pair.laptop
        };
        let events = report["events"].as_array_mut().unwrap();
        events.push(row);
        report["observed"] = json!(events.len());
        let output = pair.run("inspect");
        assert!(!output.status.success());
        assert!(output.stdout.is_empty());
    }
    let mut pair = Pair::new(60);
    pair.laptop["run"][0] = json!(43);
    assert!(!pair.run("inspect").status.success());
    pair.laptop["run"][0] = json!(42);
    pair.laptop["events"][0][1] = json!(1);
    assert!(!pair.run("inspect").status.success());
    pair.laptop["events"][0][1] = json!(0);
    pair.laptop["observed"] = json!(9);
    assert!(!pair.run("inspect").status.success());
}

#[test]
fn inspect_accepts_one_role_without_fabricating_peer_evidence() {
    let pair = Pair::new(60);
    let host = pair.dir.join("single-host.json");
    fs::write(&host, pair.host.to_string()).unwrap();
    let run = |h: &str, l: &str| {
        Command::new(env!("CARGO_BIN_EXE_stream-replay"))
            .args(["inspect", h, l])
            .output()
            .unwrap()
    };
    let output = run(host.to_str().unwrap(), "-");
    assert!(output.status.success());
    let summary: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert!(summary["laptop"].is_null());
    assert!(summary["last_common_sent_received_tick"].is_null());
    assert!(!run("-", "-").status.success());
    assert!(!run("-", host.to_str().unwrap()).status.success());
}

#[test]
fn inspect_treats_missing_helper_rows_as_unknown() {
    let mut pair = Pair::new(60);
    let events = pair.host["events"].as_array_mut().unwrap();
    events.retain(|e| ![1, 20, 3].contains(&e[0].as_u64().unwrap()));
    pair.host["observed"] = json!(events.len());
    let output = pair.run("inspect");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let result: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(result["host"]["helper_observations"], "may_be_omitted");
    assert_eq!(result["last_common_sent_received_tick"], 3);
    assert!(!pair.run("stages").status.success());
    assert!(!pair.run("import").status.success());
}

#[test]
fn inspect_rejects_transport_orphans_in_an_intact_history() {
    let mut pair = Pair::new(60);
    let events = pair.laptop["events"].as_array_mut().unwrap();
    events.push(json!([14, 4, 0, 0]));
    pair.laptop["observed"] = json!(events.len());
    assert!(!pair.run("inspect").status.success());
}
