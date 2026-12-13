#![cfg(target_os = "linux")]

use std::{
    env, fs,
    process::{Command, Output, Stdio},
    thread,
    time::{Duration, Instant},
};

use serde_json::Value;

const BINARY: &str = env!("CARGO_BIN_EXE_run-staged-processes");

fn output_before_deadline(command: &mut Command) -> Output {
    let mut child = command
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        if child.try_wait().unwrap().is_some() {
            return child.wait_with_output().unwrap();
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            child.wait().unwrap();
            panic!("staged replay entry point exceeded the test deadline");
        }
        thread::sleep(Duration::from_millis(5));
    }
}

#[test]
#[ignore = "set STREAM_IO_TEST_SYNTHETIC_60_DIR to the verified offline fixture"]
fn opt_1080p60_entrypoint_runs_staged_replay_in_distinct_processes() {
    let folder = env::var_os("STREAM_IO_TEST_SYNTHETIC_60_DIR")
        .expect("set STREAM_IO_TEST_SYNTHETIC_60_DIR to the verified offline fixture");
    let output = output_before_deadline(Command::new(BINARY).arg("--fixture-dir").arg(folder));
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let receipt: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(receipt.as_object().unwrap().len(), 9);
    assert_eq!(receipt["scenario"], "synthetic-1080p60-staged-loopback");
    assert_eq!(receipt["tls"], "1.3");
    assert_eq!(receipt["gate"], "local-test-ipc");
    assert_eq!(
        receipt["fixture_sha256"],
        "b554078b735527a66890672ec2c45586e2554646051d1698ccd8945099d7864a"
    );
    let first = receipt["first_frame_sha256"].as_str().unwrap();
    assert_eq!(first.len(), 64);
    assert!(
        first
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
    );
    assert!((1..=60).contains(&receipt["verified_before_tail"].as_u64().unwrap()));
    assert_eq!(receipt["matching_frames"], 60);
    assert_ne!(
        receipt["sender_pid"].as_u64().unwrap(),
        receipt["receiver_pid"].as_u64().unwrap()
    );
}

#[test]
fn cli_pin_and_usage_failures_preserve_status() {
    let output = Command::new(BINARY).output().unwrap();
    assert_eq!(output.status.code(), Some(2));
    assert!(output.stdout.is_empty());

    let folder = tempfile::tempdir().unwrap();
    fs::write(
        folder.path().join("synthetic-60.h264"),
        b"not the pinned fixture",
    )
    .unwrap();
    let output = Command::new(BINARY)
        .arg("--fixture-dir")
        .arg(folder.path())
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    assert!(output.stdout.is_empty());
    assert_eq!(
        String::from_utf8_lossy(&output.stderr),
        "staged replay: synthetic replay fixture size or digest mismatch\n"
    );

    let output = Command::new(BINARY)
        .args(["--_worker", "sender"])
        .arg(folder.path())
        .arg("0")
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    assert!(output.stdout.is_empty());
    assert_eq!(
        String::from_utf8_lossy(&output.stderr),
        "staged replay: expected the replay supervisor to launch this worker\n"
    );
}
