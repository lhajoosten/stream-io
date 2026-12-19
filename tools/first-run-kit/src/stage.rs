use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{self, Cursor, Write};
use std::path::{Component, Path};
use std::process::Command;

use anyhow::{Context, Result, bail, ensure};
use windows_packages::{
    SourceCrates, TARGET, check_executable, digest, git, source_archive, source_crates,
};
use zip::ZipArchive;

use crate::build::{self, MOTION_PINS, Output, VIDEO, codec_path, program_path, read_program};

const FIRST_RUN: &str = "stream-io-first-run.exe";
const WINDOW: &str = "stream-io-setup-window.exe";
const KITS: [(&str, &[&str]); 2] = [
    (
        "host",
        &[
            FIRST_RUN,
            WINDOW,
            "stream-io-pair.exe",
            "stream-io-host.exe",
            "video-encode.exe",
        ],
    ),
    (
        "laptop",
        &[
            FIRST_RUN,
            WINDOW,
            "stream-io-laptop-shell.exe",
            "video-decode.exe",
        ],
    ),
];

pub fn stage(
    root: &Path,
    destination: &Path,
    run: &mut impl FnMut(&mut Command, Output) -> Result<Vec<u8>>,
    log: &mut impl Write,
) -> Result<()> {
    require_new_destination(destination)?;
    let (revision, crates) = checkout_sources(root)?;
    let revision = revision.trim();
    let ui = Path::new(&crates.client)
        .parent()
        .and_then(Path::to_str)
        .context("Expected laptop app directory")?;

    writeln!(log, "Building private kits at {revision}")?;
    log.flush()?;
    let work = tempfile::Builder::new()
        .prefix("first-run-kit-")
        .tempdir_in(
            destination
                .parent()
                .context("Expected a destination parent")?,
        )?;
    let work = work.path();
    let sources = source_archive(root, revision, &[&crates.host, ui, VIDEO])?;
    extract_sources(sources, work)?;
    build::build(work, &crates, run)?;
    let inventory = assemble(work, revision, run)?;

    publish_inventory(work, destination, &inventory, log)
}

fn publish_inventory(
    work: &Path,
    destination: &Path,
    inventory: &str,
    log: &mut impl Write,
) -> Result<()> {
    // The destination may have appeared since the initial checkout check.
    require_new_destination(destination)?;
    publish(&work.join("kits"), destination)?;
    log.write_all(inventory.as_bytes())?;
    writeln!(log, "{}  INVENTORY.txt", digest(inventory.as_bytes()))?;
    Ok(())
}

fn checkout_sources(root: &Path) -> Result<(String, SourceCrates)> {
    ensure!(
        git(root, &["status", "--porcelain"])?.is_empty(),
        "Use a clean checkout"
    );
    let revision = String::from_utf8(git(root, &["rev-parse", "HEAD"])?)?;
    let crates = source_crates(root, revision.trim())?;
    Ok((revision, crates))
}

pub fn require_new_destination(destination: &Path) -> Result<()> {
    match fs::symlink_metadata(destination) {
        Ok(_) => bail!("Choose a new destination"),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error).context("Could not check the destination"),
    }
}

pub fn extract_sources(bytes: Vec<u8>, work: &Path) -> Result<()> {
    let mut archive = ZipArchive::new(Cursor::new(bytes))?;
    for index in 0..archive.len() {
        let mut entry = archive.by_index(index)?;
        let name = entry.name();
        ensure!(!name.contains(['\\', ':']), "Invalid Git archive entry");
        let relative = entry.enclosed_name().context("Invalid Git archive entry")?;
        ensure!(
            relative
                .components()
                .all(|part| matches!(part, Component::Normal(_))),
            "Invalid Git archive entry"
        );
        let output = work.join(relative);
        if entry.is_dir() {
            fs::create_dir_all(output)?;
        } else {
            fs::create_dir_all(output.parent().context("Missing archive entry parent")?)?;
            // Git ZIP symlink entries are extracted as plain files, like the original stage tool.
            io::copy(&mut entry, &mut File::create_new(output)?)?;
        }
    }
    Ok(())
}

fn assemble(
    work: &Path,
    revision: &str,
    run: &mut impl FnMut(&mut Command, Output) -> Result<Vec<u8>>,
) -> Result<String> {
    let output = work.join("kits");
    fs::create_dir(&output)?;
    let mut inventory = format!("Source {revision}\nTarget {TARGET}\nSHA-256\n");
    for (role, names) in KITS {
        assemble_role(work, &output, (role, names), &mut inventory, run)?;
    }
    fs::write(output.join("INVENTORY.txt"), inventory.as_bytes())?;
    Ok(inventory)
}

fn assemble_role(
    work: &Path,
    output: &Path,
    (role, names): (&str, &[&str]),
    inventory: &mut String,
    run: &mut impl FnMut(&mut Command, Output) -> Result<Vec<u8>>,
) -> Result<()> {
    use std::fmt::Write as _;
    let folder = output.join(role);
    fs::create_dir(&folder)?;
    let mut hashes = BTreeMap::new();
    for &name in names {
        let path = program_path(work, name);
        let data = read_program(&path)?;
        validate_program(name, &path, &data, run)?;
        let copy = folder.join(name);
        fs::write(&copy, &data)?;
        ensure!(fs::read(copy)? == data, "Copy failed for {name}");
        let hash = digest(&data);
        writeln!(inventory, "{hash}  {role}/{name}")?;
        hashes.insert(name.to_owned(), hash);
    }
    verify_motion_pins(&folder, &hashes)?;
    Ok(())
}

fn validate_program(
    name: &str,
    path: &Path,
    data: &[u8],
    run: &mut impl FnMut(&mut Command, Output) -> Result<Vec<u8>>,
) -> Result<()> {
    if name == "video-decode.exe" {
        ensure!(
            contains(data, b"--live-synthetic ")
                && !contains(data, b"--live-display ")
                && !contains(data, b"--live-display-session "),
            "Expected synthetic-only decoder"
        );
    }
    if codec_path(name).is_some() {
        let headers = run(
            Command::new("dumpbin.exe").arg("/headers").arg(path),
            Output::Capture,
        )?;
        ensure!(
            header_line(&headers, b"8664 machine (x64)")
                && header_line(&headers, b"3 subsystem (Windows CUI)"),
            "Expected an x64 console codec for {name}"
        );
    } else {
        check_executable(name, data, false)?;
    }
    Ok(())
}

pub fn verify_motion_pins(folder: &Path, hashes: &BTreeMap<String, String>) -> Result<()> {
    let first_run = read_program(&folder.join(FIRST_RUN))?;
    for (_, name) in MOTION_PINS {
        if let Some(hash) = hashes.get(name) {
            ensure!(
                contains(&first_run, hash.as_bytes()),
                "Missing First Run pin for {name}"
            );
        }
    }
    Ok(())
}

fn header_line(headers: &[u8], expected: &[u8]) -> bool {
    headers.split(|byte| *byte == b'\n').any(|line| {
        let start = line.iter().position(|byte| !byte.is_ascii_whitespace());
        start
            .and_then(|start| line.get(start..start + expected.len()))
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case(expected))
    })
}

fn contains(bytes: &[u8], needle: &[u8]) -> bool {
    !needle.is_empty() && bytes.windows(needle.len()).any(|window| window == needle)
}

#[cfg(windows)]
pub use crate::windows::publish;

#[cfg(not(windows))]
pub fn publish(source: &Path, destination: &Path) -> Result<()> {
    // The CLI rejects other platforms. This path supports the offline tests.
    fs::rename(source, destination)?;
    Ok(())
}

#[cfg(test)]
mod tests;
