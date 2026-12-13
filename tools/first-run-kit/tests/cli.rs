use std::process::Command;

#[test]
fn destination_is_required() {
    let output = Command::new(env!("CARGO_BIN_EXE_first-run-kit"))
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert!(
        String::from_utf8_lossy(&output.stderr)
            .contains("Usage: first-run-kit <new local directory>")
    );
}

#[cfg(not(all(windows, target_arch = "x86_64")))]
#[test]
fn staging_requires_windows_x64() {
    let output = Command::new(env!("CARGO_BIN_EXE_first-run-kit"))
        .arg("new-folder")
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("Use a Windows x64 builder"));
}
