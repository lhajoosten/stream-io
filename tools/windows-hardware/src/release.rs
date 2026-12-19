use std::collections::BTreeMap;
use std::env;
use std::fs;
use std::path::Path;

use anyhow::{Context, Result, bail, ensure};
use serde_json::Value;
use windows_packages::preview::{Assets, asset_slices};
use windows_packages::release::{check_landing, valid_tag};
use windows_packages::{
    CHECKSUMS, MAX_BYTES, REPOSITORY, TARGET, checksums, digest, git, regular_file, tracked_files,
};

use crate::{Hashes, INVENTORY, Role, build::entries};

#[cfg(not(windows))]
const AUTHORS: &[&str] = &["rolling-release-log[bot]", "github-actions[bot]"];
const DESKTOP_RC: &str = "v0.4.0-rc.9";
const REVIEW: &str = ".rolling-release/review.json";

pub fn check_revision(value: &str) -> Result<()> {
    ensure!(
        value.len() == 40 && lower_hex(value),
        "Expected full lowercase commit SHA"
    );
    Ok(())
}

pub fn check_tag(tag: &str, revision: &str) -> Result<()> {
    check_revision(revision)?;
    ensure!(
        is_release_tag(tag)
            || tag == DESKTOP_RC
            || tag == format!("hardware-preview-{}", &revision[..12]),
        "Invalid release tag or mismatched preview"
    );
    Ok(())
}

fn is_release_tag(value: &str) -> bool {
    value.len() <= 64 && valid_tag(value)
}

fn lower_hex(value: &str) -> bool {
    value
        .bytes()
        .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Selection {
    pub tag: String,
    pub revision: String,
}

fn workflow_selection(root: &Path, event: &Value, publishing: bool) -> Result<Option<Selection>> {
    let run = &event["workflow_run"];
    ensure!(
        event["action"] == "completed"
            && run["conclusion"] == "success"
            && run["event"] == "push"
            && run["head_branch"] == "main"
            && run["head_repository"]["full_name"] == REPOSITORY
            && run["path"] == ".github/workflows/rolling-release.yaml",
        "Expected Rolling Release after a main push"
    );
    let revision = run["head_sha"]
        .as_str()
        .context("Missing workflow run revision")?;
    check_revision(revision)?;
    if git(
        root,
        &[
            "diff",
            "--name-only",
            &format!("{revision}^"),
            revision,
            "--",
            REVIEW,
        ],
    )?
    .is_empty()
    {
        ensure!(!publishing, "No release landing");
        return Ok(None);
    }
    let record: Value =
        serde_json::from_slice(&git(root, &["show", &format!("{revision}:{REVIEW}")])?)?;
    let version = record["version"]
        .as_str()
        .context("Missing reviewed release version")?;
    Ok(Some(Selection {
        tag: format!("v{version}"),
        revision: revision.to_owned(),
    }))
}

fn validate_release_context(
    get: &impl Fn(&str) -> Result<String>,
    event: &Value,
) -> Result<(String, String)> {
    let kind = get("GITHUB_EVENT_NAME")?;
    let repo = &event["repository"];
    ensure!(
        get("GITHUB_REPOSITORY")? == REPOSITORY && repo["full_name"] == REPOSITORY,
        "Unexpected repository"
    );
    ensure!(
        repo["default_branch"] == "main"
            && get("GITHUB_REF")? == "refs/heads/main"
            && get("GITHUB_REF_PROTECTED")? == "true",
        "Expected protected default main"
    );
    let main = get("GITHUB_SHA")?;
    check_revision(&main)?;
    Ok((kind, main))
}

fn check_installer_history(root: &Path, revision: &str) -> Result<()> {
    let installers = tracked_files(
        root,
        revision,
        &[
            "tools/windows-hardware/build.py",
            "tools/windows-hardware/src/build.rs",
        ],
    )?;
    ensure!(
        !installers.is_empty(),
        "This release predates hardware installers"
    );
    Ok(())
}

fn manual_selection(event: &Value, publishing: bool) -> Result<Selection> {
    let inputs = &event["inputs"];
    ensure!(
        !publishing || inputs["publish"] == "true",
        "Manual upload requires confirmation"
    );
    Ok(Selection {
        tag: inputs["tag"]
            .as_str()
            .context("Missing release tag")?
            .to_owned(),
        revision: inputs["revision"]
            .as_str()
            .context("Missing release revision")?
            .to_owned(),
    })
}

pub fn select(
    root: &Path,
    get: &impl Fn(&str) -> Result<String>,
    event: &Value,
    publishing: bool,
) -> Result<Option<Selection>> {
    let (kind, main) = validate_release_context(get, event)?;
    let selection = match kind.as_str() {
        "workflow_run" => match workflow_selection(root, event, publishing)? {
            Some(selection) => selection,
            None => return Ok(None),
        },
        "workflow_dispatch" => manual_selection(event, publishing)?,
        _ => bail!("Unexpected trigger"),
    };
    check_revision(&selection.revision)?;
    ensure!(is_release_tag(&selection.tag), "Expected vX.Y.Z");
    check_landing(root, &selection.tag, &selection.revision, &main)?;
    check_installer_history(root, &selection.revision)?;
    Ok(Some(selection))
}

pub fn verify(folder: &Path, tag: &str, revision: &str) -> Result<Assets> {
    Ok(verify_with_inventory(folder, tag, revision)?.0)
}

pub(crate) fn verify_with_inventory(
    folder: &Path,
    tag: &str,
    revision: &str,
) -> Result<(Assets, BTreeMap<Role, Hashes>)> {
    check_tag(tag, revision)?;
    let installers = [crate::SETUP];
    let allowed = installers
        .into_iter()
        .chain([INVENTORY, CHECKSUMS])
        .map(String::from)
        .collect();
    ensure!(entries(folder)? == allowed, "Unexpected hardware downloads");
    let read = |name, limit| -> Result<_> {
        let path = folder.join(name);
        let size = regular_file(&path)?.len();
        ensure!(
            (1..=limit).contains(&size),
            "Expected bounded regular files"
        );
        Ok(fs::read(path)?)
    };
    let mut assets = Assets::new();
    for name in installers {
        let data = read(name, MAX_BYTES)?;
        ensure!(data.starts_with(b"MZ"), "Missing setup executable");
        assets.push((name.to_owned(), data));
    }
    let sums = read(CHECKSUMS, 16384)?;
    ensure!(
        sums == checksums(asset_slices(&assets)),
        "Installer checksum mismatch"
    );

    let inventory = read(INVENTORY, 16384)?;
    let mut lines = std::str::from_utf8(&inventory)?.split('\n');
    let header = [
        format!("Source {revision}"),
        format!("Tag {tag}"),
        format!("Target {TARGET}"),
        "Unsigned hardware preview".to_owned(),
        "SHA-256".to_owned(),
    ];
    ensure!(
        header.iter().all(|line| lines.next() == Some(line)),
        "Unexpected inventory or source"
    );
    let mut hashes = BTreeMap::new();
    for role in Role::ALL {
        let mut role_hashes = Hashes::new();
        for name in role.payload() {
            let line = lines.next().context("Missing installed file")?;
            let (hash, path) = line.split_once("  ").context("Unexpected installed file")?;
            ensure!(
                hash.len() == 64 && lower_hex(hash) && path == format!("{}/{name}", role.id()),
                "Unexpected installed file"
            );
            role_hashes.insert(name.to_owned(), hash.to_owned());
        }
        hashes.insert(role, role_hashes);
    }
    ensure!(
        lines.next() == Some("") && lines.next().is_none(),
        "Unexpected inventory or source"
    );
    assets.push((INVENTORY.to_owned(), inventory));
    assets.push((CHECKSUMS.to_owned(), sums));
    Ok((assets, hashes))
}

#[cfg(any(not(windows), test))]
fn verify_handoff(folder: &Path, tag: &str, revision: &str, expected: &str) -> Result<Assets> {
    let assets = verify(folder, tag, revision)?;
    ensure!(
        digest(&checksums(asset_slices(&assets))) == expected,
        "Artifact differs from build"
    );
    Ok(assets)
}

pub fn inspect(folder: &Path) -> Result<()> {
    let assets = verify(folder, &env::var("TAG")?, &env::var("SOURCE_SHA")?)?;
    let manifest = checksums(asset_slices(&assets));
    print!("{}", std::str::from_utf8(&manifest)?);
    windows_packages::build::write_output(&[("manifest", &digest(&manifest))])
}

#[cfg(not(windows))]
fn publish_handoff(
    folder: &Path,
    tag: &str,
    revision: &str,
    get: &impl Fn(&str) -> Result<String>,
) -> Result<()> {
    use windows_packages::release::{append_assets, github};
    let assets = verify_handoff(folder, tag, revision, &get("MANIFEST")?)?;
    append_assets(
        &mut github(get("GH_TOKEN")?),
        tag,
        revision,
        get("RELEASE_ID")?.parse()?,
        asset_slices(&assets),
        Some(AUTHORS),
    )?;
    Ok(())
}

#[cfg(not(windows))]
pub fn run(root: &Path, publish_folder: Option<&Path>) -> Result<()> {
    use windows_packages::release::{github, release_id};
    use windows_packages::source_crates;

    let get = |name: &str| env::var(name).with_context(|| format!("Missing {name}"));
    let event = serde_json::from_slice(&fs::read(get("GITHUB_EVENT_PATH")?)?)?;
    let Some(Selection { tag, revision }) = select(root, &get, &event, publish_folder.is_some())?
    else {
        println!("No release landing in this push. Skipping Windows build.");
        return Ok(());
    };
    println!("Selected {tag} at {revision}");
    if let Some(folder) = publish_folder {
        return publish_handoff(folder, &tag, &revision, &get);
    }
    let crates = source_crates(root, &revision)?;
    let laptop = Path::new(&crates.client)
        .parent()
        .and_then(Path::to_str)
        .context("Missing laptop directory")?;
    let id = release_id(
        &mut github(get("GH_TOKEN")?),
        &tag,
        &revision,
        true,
        Some(AUTHORS),
    )?;
    println!("Validated GitHub release {id}");
    windows_packages::build::write_output(&[
        ("tag", &tag),
        ("source", &revision),
        ("host", &crates.host),
        ("laptop", laptop),
        ("release_id", &id.to_string()),
    ])
}

#[cfg(test)]
#[path = "release_tests.rs"]
mod tests;
