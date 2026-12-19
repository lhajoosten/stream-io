use std::ffi::OsStr;
use std::path::Path;

use anyhow::{Context, Result};
use windows_packages::digest;

use crate::{Role, SETUP, release};

struct Package<'a> {
    folder: &'a Path,
    tag: &'a str,
    source: &'a str,
}

impl<'a> Package<'a> {
    fn parse(folder: &'a OsStr, tag: &'a OsStr, source: &'a OsStr) -> Result<Self> {
        Ok(Self {
            folder: Path::new(folder),
            tag: tag.to_str().context("Expected tag")?,
            source: source.to_str().context("Expected source SHA")?,
        })
    }
}

pub fn run_args(args: &[std::ffi::OsString]) -> Result<()> {
    let [left, left_tag, left_source, right, right_tag, right_source] = args else {
        anyhow::bail!(
            "Expected compare <left dir> <left tag> <left SHA> <right dir> <right tag> <right SHA>"
        );
    };
    let left = Package::parse(left, left_tag, left_source)?;
    let right = Package::parse(right, right_tag, right_source)?;
    run(&left, &right)
}

/// Compare only the verified download metadata; this does not inspect installer contents.
fn run(left: &Package<'_>, right: &Package<'_>) -> Result<()> {
    let (left_assets, left_hashes) =
        release::verify_with_inventory(left.folder, left.tag, left.source)
            .context("Invalid left package")?;
    let (right_assets, right_hashes) =
        release::verify_with_inventory(right.folder, right.tag, right.source)
            .context("Invalid right package")?;
    let setup_hash = |assets: &windows_packages::preview::Assets| -> Result<String> {
        let (_, data) = assets
            .iter()
            .find(|(name, _)| name == SETUP)
            .context("Missing verified setup")?;
        Ok(digest(data))
    };
    let left_setup = setup_hash(&left_assets)?;
    let right_setup = setup_hash(&right_assets)?;
    println!("Left: tag {} source {}", left.tag, left.source);
    println!("Right: tag {} source {}", right.tag, right.source);
    println!("Setup checksum differs: {}", left_setup != right_setup);
    println!("Setup SHA-256: {left_setup} -> {right_setup}");
    let mut differences = 0;
    for role in Role::ALL {
        for (name, left_hash) in &left_hashes[&role] {
            let right_hash = &right_hashes[&role][name];
            if left_hash != right_hash {
                println!("{} / {}: {} -> {}", role.id(), name, left_hash, right_hash);
                differences += 1;
            }
        }
    }
    println!("Payload hash differences: {differences}");
    Ok(())
}
