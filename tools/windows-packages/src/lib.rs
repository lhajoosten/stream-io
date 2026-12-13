use std::collections::BTreeSet;
use std::fs;
use std::path::Path;
use std::process::Command;

use anyhow::{Context, Result, ensure};
use sha2::{Digest, Sha256};

pub mod build;
pub mod preview;
pub mod release;

pub const REPOSITORY: &str = "lhajoosten/stream-io";
pub const TARGET: &str = "x86_64-pc-windows-msvc";
pub const LAPTOP: &str = "apps/laptop";
pub const LEGACY_LAPTOP: &str = "prototypes/laptop-client-ui";
pub const HOST: &str = "crates/session";
pub const LEGACY_HOST: &str = "prototypes/lan-video-contract/native-session";
pub const WINDOWS: &str = "crates/windows";
const EXTRA_PRODUCTION_SOURCES: [&str; 9] = [
    "apps/host/src/bin/stream-io-pair.rs",
    "apps/host/src/bin/stream-io-host.rs",
    "apps/host/src/bin/stream-io-host/window.rs",
    "apps/host/src/bin/stream-io-host/window/displays.rs",
    "crates/windows/Cargo.toml",
    "crates/windows/src/lib.rs",
    "crates/windows/src/codec.rs",
    "crates/windows/src/key_usage.rs",
    "crates/windows/src/private_storage.rs",
];
pub const CHECKSUMS: &str = "SHA256SUMS.txt";
pub const MAX_BYTES: u64 = 128 * 1024 * 1024;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SourceCrates {
    pub host: String,
    pub client: String,
}

pub fn digest(data: &[u8]) -> String {
    format!("{:x}", Sha256::digest(data))
}

pub fn git(root: &Path, args: &[&str]) -> Result<Vec<u8>> {
    let output = Command::new("git").args(args).current_dir(root).output()?;
    ensure!(
        output.status.success(),
        "git {} failed: {}",
        args.join(" "),
        String::from_utf8_lossy(&output.stderr).trim(),
    );
    Ok(output.stdout)
}

pub fn git_archive(root: &Path, revision: &str, paths: &[&str]) -> Result<Vec<u8>> {
    // Git archive applies line-ending conversions. Keep the staging bytes independent
    // of the checkout's platform settings so the archived lockfiles match the Git blobs.
    let mut args = vec![
        "-c",
        "core.autocrlf=false",
        "-c",
        "core.eol=lf",
        "archive",
        "--format=zip",
        revision,
        "--",
    ];
    args.extend_from_slice(paths);
    git(root, &args)
}

pub fn tracked_files(root: &Path, revision: &str, paths: &[&str]) -> Result<BTreeSet<String>> {
    let mut args = vec!["ls-tree", "-z", revision, "--"];
    args.extend(paths);
    let output = git(root, &args)?;
    output
        .split(|byte| *byte == 0)
        .filter(|entry| entry.starts_with(b"100644 blob ") || entry.starts_with(b"100755 blob "))
        .map(|entry| {
            let path = entry
                .splitn(2, |byte| *byte == b'\t')
                .nth(1)
                .context("Missing Git tree path")?;
            Ok(std::str::from_utf8(path)?.to_owned())
        })
        .collect()
}

pub fn source_archive(root: &Path, revision: &str, paths: &[&str]) -> Result<Vec<u8>> {
    let mut paths = paths.to_vec();
    let tracked = tracked_files(root, revision, &EXTRA_PRODUCTION_SOURCES)?;
    paths.extend(
        EXTRA_PRODUCTION_SOURCES
            .into_iter()
            .filter(|path| tracked.contains(*path)),
    );
    git_archive(root, revision, &paths)
}

pub fn laptop_inputs(root: &Path, revision: &str) -> Result<(&'static str, bool)> {
    let tracked = tracked_files(
        root,
        revision,
        &[
            "apps/laptop/src-tauri/Cargo.toml",
            "apps/laptop/vite.native.config.ts",
            "prototypes/laptop-client-ui/src-tauri/Cargo.toml",
            "prototypes/laptop-client-ui/vite.native.config.ts",
        ],
    )?;
    let apps: Vec<_> = [LAPTOP, LEGACY_LAPTOP]
        .into_iter()
        .filter(|app| tracked.contains(&format!("{app}/src-tauri/Cargo.toml")))
        .collect();
    ensure!(
        apps.len() == 1,
        "Expected one tracked laptop app in the selected source"
    );
    let app = apps[0];
    Ok((
        app,
        tracked.contains(&format!("{app}/vite.native.config.ts")),
    ))
}

pub fn source_crates(root: &Path, revision: &str) -> Result<SourceCrates> {
    let tracked = tracked_files(
        root,
        revision,
        &[
            "crates/session/Cargo.toml",
            "prototypes/lan-video-contract/native-session/Cargo.toml",
        ],
    )?;
    let hosts: Vec<_> = [HOST, LEGACY_HOST]
        .into_iter()
        .filter(|host| tracked.contains(&format!("{host}/Cargo.toml")))
        .collect();
    ensure!(
        hosts.len() == 1,
        "Expected one tracked host crate in the selected source"
    );
    let (laptop, _) = laptop_inputs(root, revision)?;
    Ok(SourceCrates {
        host: hosts[0].to_owned(),
        client: format!("{laptop}/src-tauri"),
    })
}

pub fn regular_file(path: &Path) -> Result<fs::Metadata> {
    let metadata =
        fs::symlink_metadata(path).with_context(|| format!("Inspect {}", path.display()))?;
    ensure!(
        metadata.is_file(),
        "Expected regular file: {}",
        path.display()
    );
    Ok(metadata)
}

pub fn check_executable(name: &str, data: &[u8], console: bool) -> Result<()> {
    ensure!(
        data.len() >= 64 && data.starts_with(b"MZ"),
        "Missing DOS header in {name}"
    );
    let pe = u32::from_le_bytes(data[60..64].try_into()?) as usize;
    let headers = data
        .get(pe..)
        .filter(|headers| {
            pe >= 64 && headers.len() >= 24 + 240 && headers.starts_with(b"PE\0\0\x64\x86")
        })
        .with_context(|| format!("Expected AMD64 PE in {name}"))?;
    let word = |offset| u16::from_le_bytes([headers[offset], headers[offset + 1]]);
    let flags = word(22);
    ensure!(
        word(20) == 240 && flags & 2 != 0 && flags & 0x2000 == 0 && word(24) == 0x20b,
        "Expected PE32+ executable in {name}",
    );
    let expected = if console || name == "stream-io-host.exe" {
        3
    } else {
        2
    };
    ensure!(word(24 + 68) == expected, "Wrong subsystem in {name}");
    ensure!(
        headers[24 + 144..24 + 152] == [0; 8],
        "Unexpected certificate in {name}"
    );
    Ok(())
}

pub fn checksums<'a>(assets: impl IntoIterator<Item = (&'a str, &'a [u8])>) -> Vec<u8> {
    let mut sums = Vec::new();
    for (name, data) in assets {
        sums.extend_from_slice(format!("{}  {name}\n", digest(data)).as_bytes());
    }
    sums
}
