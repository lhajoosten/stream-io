use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::process::Command;

use anyhow::Result;
use windows_hardware::{Hashes, INVENTORY, Role, SETUP, inventory};
use windows_packages::{CHECKSUMS, checksums, digest};

const SHA: &str = "0123456789abcdef0123456789abcdef01234567";
const TAG: &str = "v1.2.3";

fn package(path: &Path, changed: bool) -> Result<()> {
    let mut roles = BTreeMap::new();
    for role in Role::ALL {
        let hashes: Hashes = role
            .payload()
            .into_iter()
            .map(|name| {
                let data = if changed && role == Role::Host && name == "THIRD-PARTY-NOTICES.txt" {
                    "changed"
                } else {
                    name
                };
                (name.to_owned(), digest(data.as_bytes()))
            })
            .collect();
        roles.insert(role, hashes);
    }
    let setup: &[u8] = if changed { b"MZchanged" } else { b"MZsetup" };
    fs::write(path.join(SETUP), setup)?;
    fs::write(path.join(CHECKSUMS), checksums([(SETUP, setup)]))?;
    fs::write(path.join(INVENTORY), inventory(SHA, TAG, &roles)?)?;
    Ok(())
}

fn compare(left: &Path, right: &Path, right_sha: &str) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_windows-hardware"))
        .args([
            "compare",
            left.to_str().unwrap(),
            TAG,
            SHA,
            right.to_str().unwrap(),
            TAG,
            right_sha,
        ])
        .output()
        .unwrap()
}

#[test]
fn compares_verified_packages_and_rejects_invalid_input() -> Result<()> {
    let left = tempfile::tempdir()?;
    let right = tempfile::tempdir()?;
    package(left.path(), false)?;
    package(right.path(), false)?;
    let equal = compare(left.path(), right.path(), SHA);
    assert!(equal.status.success());
    let output = String::from_utf8(equal.stdout)?;
    assert!(output.contains("Setup checksum differs: false"));
    assert!(output.contains("Payload hash differences: 0"));
    assert!(output.contains(&format!("Left: tag {TAG} source {SHA}")));

    package(right.path(), true)?;
    let changed = compare(left.path(), right.path(), SHA);
    assert!(changed.status.success());
    let output = String::from_utf8(changed.stdout)?;
    assert!(output.contains("Setup checksum differs: true"));
    assert!(output.contains(&format!(
        "host / THIRD-PARTY-NOTICES.txt: {} -> {}",
        digest(b"THIRD-PARTY-NOTICES.txt"),
        digest(b"changed")
    )));
    assert!(output.contains("Payload hash differences: 1"));
    let stale = compare(left.path(), right.path(), &"1".repeat(40));
    assert!(!stale.status.success());
    assert!(String::from_utf8(stale.stderr)?.contains("Invalid right package"));
    fs::write(right.path().join(SETUP), b"MZdamaged")?;
    let damaged = compare(left.path(), right.path(), SHA);
    assert!(!damaged.status.success());
    assert!(String::from_utf8(damaged.stderr)?.contains("Installer checksum mismatch"));
    Ok(())
}

#[test]
fn accepts_distinct_identity_and_reports_laptop_helper_without_setup_drift() -> Result<()> {
    let left = tempfile::tempdir()?;
    let right = tempfile::tempdir()?;
    package(left.path(), false)?;
    package(right.path(), false)?;
    let right_sha = "1111111111111111111111111111111111111111";
    let right_tag = "v1.2.4";
    let path = right.path().join(INVENTORY);
    let original = fs::read_to_string(&path)?;
    let helper = "video-decode.exe";
    let changed = original
        .replace(SHA, right_sha)
        .replace(TAG, right_tag)
        .replace(
            &format!("{}  laptop/{helper}", digest(helper.as_bytes())),
            &format!("{}  laptop/{helper}", digest(b"different helper")),
        );
    fs::write(path, changed)?;
    let result = Command::new(env!("CARGO_BIN_EXE_windows-hardware"))
        .args([
            "compare",
            left.path().to_str().unwrap(),
            TAG,
            SHA,
            right.path().to_str().unwrap(),
            right_tag,
            right_sha,
        ])
        .output()?;
    assert!(result.status.success());
    let output = String::from_utf8(result.stdout)?;
    assert!(output.contains(&format!("Right: tag {right_tag} source {right_sha}")));
    assert!(output.contains("Setup checksum differs: false"));
    assert!(output.contains(&format!(
        "laptop / {helper}: {} -> {}",
        digest(helper.as_bytes()),
        digest(b"different helper")
    )));
    assert!(output.contains("Payload hash differences: 1"));
    Ok(())
}
