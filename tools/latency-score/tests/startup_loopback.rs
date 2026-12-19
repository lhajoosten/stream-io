mod support;

use std::process::Command;
use support::{Scratch, output_json};

// Runs the session's opt-in disposable fixture, then the actual scoring CLI.
// This requires permission to bind loopback sockets.
#[test]
#[ignore = "requires loopback sockets and builds the session fixture"]
fn scores_observed_saved_pair_opening_without_inventing_a_display() {
    let scratch = Scratch::new();
    let fixture = scratch.join("startup.json");
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let result = Command::new("cargo")
        .current_dir(root)
        .env("STREAM_IO_STARTUP_FIXTURE", &fixture)
        .args([
            "test",
            "--manifest-path",
            "crates/session/Cargo.toml",
            "--features",
            "live-test loopback-fixture",
            "--lib",
            "--frozen",
            "--",
            "--ignored",
            "--exact",
            "first_run::tests::startup_scorer_loopback_fixture",
        ])
        .output()
        .expect("run loopback fixture");
    assert!(
        result.status.success(),
        "loopback fixture failed: {result:?}"
    );
    let report = output_json(support::cli([
        std::ffi::OsStr::new("startup-1440p120"),
        fixture.as_os_str(),
        std::ffi::OsStr::new("120"),
    ]));
    assert_eq!(report["conditional_result"], "unverified");
    assert_eq!(report["attempts"][0]["outcome"], "incomplete");
    for stage in ["discovery_ns", "tcp_ns", "authentication_ns"] {
        assert!(report["attempts"][0]["stages"][stage].is_u64(), "{stage}");
    }
    assert!(report["attempts"][0]["stages"]["first_qualified_display_ns"].is_null());
}
