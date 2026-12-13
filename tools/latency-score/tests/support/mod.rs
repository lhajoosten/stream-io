#![allow(dead_code)]

use std::ffi::OsStr;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicU64, Ordering};

use serde_json::{Value, json};

pub const MS: u64 = 1_000_000;
pub const SECOND: u64 = 1_000_000_000;
pub const STAGES: [&str; 7] = [
    "encoded",
    "decoded",
    "coalesced",
    "duplicate_arrivals",
    "reordered_arrivals",
    "reordered_displays",
    "repeated_displays",
];

pub struct Scratch(PathBuf);

impl Scratch {
    pub fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        loop {
            let path = std::env::temp_dir().join(format!(
                "latency-score-tests-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed),
            ));
            match fs::create_dir(&path) {
                Ok(()) => return Self(path),
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(error) => panic!("could not create fixture directory: {error}"),
            }
        }
    }

    pub fn join(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

pub fn cli(args: impl IntoIterator<Item = impl AsRef<OsStr>>) -> Output {
    Command::new(env!("CARGO_BIN_EXE_latency-score"))
        .args(args)
        .output()
        .expect("launch the Rust CLI")
}

pub fn file_cli(command: &str, path: &Path) -> Output {
    cli([OsStr::new(command), path.as_os_str()])
}

pub fn file_report(command: &str, path: &Path) -> Value {
    output_json(file_cli(command, path))
}

pub fn input(command: &str, raw: impl AsRef<[u8]>, flags: &[&str]) -> Output {
    let dir = Scratch::new();
    let file = dir.join("input.json");
    fs::write(&file, raw).unwrap();
    cli([OsStr::new(command), file.as_os_str()]
        .into_iter()
        .chain(flags.iter().map(OsStr::new)))
}

pub fn report(command: &str, data: &Value, flags: &[&str]) -> Value {
    output_json(input(command, serde_json::to_vec(data).unwrap(), flags))
}

pub fn output_json(output: Output) -> Value {
    assert_eq!(
        output.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        output.stderr.is_empty(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).expect("JSON report")
}

pub fn rejects(output: Output) -> String {
    assert_eq!(output.status.code(), Some(2), "{output:?}");
    assert!(output.stdout.is_empty(), "{output:?}");
    assert!(!output.stderr.is_empty());
    String::from_utf8(output.stderr).unwrap()
}

pub fn values(data: &mut Value) -> &mut Vec<Value> {
    data.as_array_mut().unwrap()
}

pub fn add(data: &mut Value, delta: u64) {
    *data = json!(data.as_u64().unwrap() + delta);
}

pub fn subtract(data: &mut Value, delta: u64) {
    *data = json!(data.as_u64().unwrap() - delta);
}

pub fn evidence() -> Value {
    json!({
        "manifest_approved": true, "measurement_qualified": true, "completeness_limits_met": true,
    })
}

pub fn matched(id: u64, lo: u64, hi: u64) -> Value {
    json!({"stream_epoch": 0, "frame_id": id, "outcome": "matched", "lower_ns": lo, "upper_ns": hi})
}

pub fn cohort(frames: Vec<Value>) -> Value {
    json!({"cohort_size": frames.len(), "evidence": evidence(), "frames": frames})
}

pub fn window(seconds: u64, times: impl IntoIterator<Item = u64>) -> Value {
    let mut matched = Vec::new();
    let mut other = Vec::new();
    let mut counts = vec![0u64; seconds as usize];
    for (id, time) in times.into_iter().enumerate() {
        let second = time / SECOND;
        if second < seconds {
            matched.push([0, id as u64, second, time]);
            counts[second as usize] += 1;
        } else {
            other.push([0, id as u64, time]);
        }
    }
    let stage_bins: serde_json::Map<_, _> = STAGES
        .into_iter()
        .map(|name| {
            let series = if matches!(name, "encoded" | "decoded") {
                json!(counts)
            } else {
                json!(vec![0; seconds as usize])
            };
            (name.into(), series)
        })
        .collect();
    json!({
        "duration_s": seconds,
        "client_start_ns": [0, 0],
        "evidence": {
            "manifest_approved": true, "measurement_qualified": true, "trace_losses": 0,
            "captured": matched.len(), "first_displays": matched.len() + other.len(),
            "observed_ns": seconds * SECOND, "reconnects": 0, "process_restarts": 0,
        },
        "stage_bins": stage_bins,
        "matched": matched,
        "other_first_displays": other,
        "dropped": [], "censored": [], "unknown": [],
    })
}

pub fn uniform_window(seconds: u64) -> Value {
    window(seconds, (0..60 * seconds).map(|id| id * SECOND / 60))
}

pub fn has(data: &Value, item: &str) -> bool {
    data.as_array().unwrap().iter().any(|entry| entry == item)
}

pub fn update(data: &mut Value, patch: Value) {
    data.as_object_mut()
        .unwrap()
        .extend(patch.as_object().unwrap().clone());
}
