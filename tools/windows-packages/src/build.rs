use std::env;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::Path;
use std::process::Command;

use anyhow::{Context, Result, ensure};
use serde::Deserialize;

use crate::preview::{Files, Preview, Role, archive, asset_slices, verify};
use crate::{CHECKSUMS, TARGET, checksums, digest, git, laptop_inputs, regular_file};

const REGISTRY: &str = "registry+https://github.com/rust-lang/crates.io-index";
const WEBVIEW_LICENSE: &str =
    "https://github.com/wravery/webview2-rs/blob/edc2caf886175ccaebe86078c9cfe1ae2a187328/LICENSE";

// Upstream revisions and copies are documented in licenses/README.md.
type CrateLicense = (&'static str, &'static str, &'static str);
const SUPPLEMENTS: [(CrateLicense, (&str, &str)); 5] = [
    (
        ("webview2-com", "0.39.1", "MIT"),
        ("webview2-rs-MIT.txt", WEBVIEW_LICENSE),
    ),
    (
        ("webview2-com-sys", "0.39.1", "MIT"),
        ("webview2-rs-MIT.txt", WEBVIEW_LICENSE),
    ),
    (
        ("webview2-com-macros", "0.8.1", "MIT"),
        (
            "webview2-rs-MIT.txt",
            "https://github.com/wravery/webview2-rs/blob/dffa41a8a46d3f5565eefbff2de57d38d399f158/LICENSE",
        ),
    ),
    (
        ("selectors", "0.41.0", "MPL-2.0"),
        (
            "MPL-2.0.txt",
            "Source code: https://crates.io/api/v1/crates/selectors/0.41.0/download",
        ),
    ),
    (
        ("asn1-rs-impl", "0.2.0", "MIT/Apache-2.0"),
        (
            "asn1-rs-MIT.txt",
            "https://github.com/rusticata/asn1-rs/blob/a20e5f7319c896737ad0f2557037817b91ad854f/LICENSE-MIT",
        ),
    ),
];

#[derive(Deserialize)]
struct Metadata {
    packages: Vec<Package>,
}

#[derive(Deserialize)]
struct Package {
    name: String,
    version: String,
    license: Option<String>,
    source: Option<String>,
    manifest_path: std::path::PathBuf,
}

pub fn dependency_notices(metadata: &[u8], supplements: &Path) -> Result<Vec<u8>> {
    notices(serde_json::from_slice(metadata)?, supplements)
}

fn notices(metadata: Metadata, supplements: &Path) -> Result<Vec<u8>> {
    let mut lines = vec![
        "Third-party notices".into(),
        "Cargo Windows resolution, including build tools.".into(),
        "Source and terms remain those of the respective copyright holders.".into(),
        "Also review Rust standard library and Microsoft WebView2 loader terms.".into(),
    ];
    for package in metadata.packages {
        let name = package.name.as_str();
        let version = package.version.as_str();
        let license = package.license.as_deref().unwrap_or_default();
        let Some(source) = package.source else {
            ensure!(
                matches!(
                    name,
                    "stream-io-native-session" | "stream-io-laptop-shell" | "stream-io-windows"
                ),
                "Unknown path dependency"
            );
            continue;
        };
        ensure!(source == REGISTRY, "Unknown registry");
        let terms = if license.is_empty() {
            "see license file"
        } else {
            license
        };
        lines.extend([
            String::new(),
            format!("{name} {version} | {terms}"),
            format!("https://crates.io/crates/{name}/{version}"),
        ]);
        let root = package
            .manifest_path
            .parent()
            .context("Missing crate directory")?;
        let mut files = Vec::new();
        for entry in fs::read_dir(root)? {
            let path = entry?.path();
            let basename = path
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or_default()
                .to_ascii_lowercase();
            if ["license", "licence", "notice", "copying", "copyright"]
                .iter()
                .any(|prefix| basename.starts_with(prefix))
            {
                files.push(path);
            }
        }
        files.sort();
        if files.is_empty() {
            let (_, (filename, origin)) = SUPPLEMENTS
                .iter()
                .find(|(key, _)| *key == (name, version, license))
                .with_context(|| format!("Review missing license text for {name} {version}"))?;
            lines.push((*origin).to_owned());
            files.push(supplements.join(filename));
        }
        for path in files {
            regular_file(&path).context("Unexpected crate notice")?;
            let filename = path
                .file_name()
                .and_then(|name| name.to_str())
                .context("Non-UTF-8 crate notice name")?;
            // Match universal-newline conversion for license text checked out on Windows.
            lines.push(format!("--- {filename} ---"));
            lines.push(
                fs::read_to_string(path)?
                    .replace("\r\n", "\n")
                    .replace('\r', "\n"),
            );
        }
    }
    Ok((lines.join("\n") + "\n").into_bytes())
}

type Runner<'a> = dyn FnMut(&mut Command, bool) -> Result<Vec<u8>> + 'a;

fn build_role(
    root: &Path,
    role: Role,
    target: &Path,
    supplements: &Path,
    runner: &mut Runner<'_>,
) -> Result<(Files, Vec<u8>)> {
    let mut features = vec!["--no-default-features"];
    if role == Role::Client {
        features.extend(["--features", "native-session"]);
    }
    runner(
        Command::new("cargo")
            .current_dir(root)
            .args(["fetch", "--locked", "--target", TARGET]),
        false,
    )?;
    let output = runner(
        Command::new("cargo")
            .current_dir(root)
            .args([
                "metadata",
                "--frozen",
                "--format-version",
                "1",
                "--filter-platform",
                TARGET,
            ])
            .args(&features),
        true,
    )?;
    let mut build = Command::new("cargo");
    build
        .current_dir(root)
        .args(["build", "--frozen", "--release", "--target-dir"])
        .arg(target)
        .args(["--target", TARGET])
        .args(features);
    for name in role.programs() {
        build.args(["--bin", name.trim_end_matches(".exe")]);
    }
    runner(&mut build, false)?;
    let mut binaries = Files::new();
    for &name in role.programs() {
        let path = target.join(TARGET).join("release").join(name);
        regular_file(&path)?;
        runner(
            Command::new("dumpbin.exe").arg("/dependents").arg(&path),
            false,
        )?;
        let data = fs::read(path)?;
        println!("{name} SHA-256 {}", digest(&data));
        binaries.insert(name.into(), data);
    }
    Ok((binaries, dependency_notices(&output, supplements)?))
}

fn check_head(root: &Path, revision: &str) -> Result<()> {
    let head = git(root, &["rev-parse", "HEAD"])?;
    ensure!(
        std::str::from_utf8(&head)?.trim() == revision,
        "Wrong checkout"
    );
    Ok(())
}

pub fn source_inputs(root: &Path, revision: &str) -> Result<(&'static str, bool)> {
    check_head(root, revision)?;
    laptop_inputs(root, revision)
}

pub fn real_command(command: &mut Command, capture: bool) -> Result<Vec<u8>> {
    if capture {
        let output = command.output()?;
        ensure!(
            output.status.success(),
            "{command:?} failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        Ok(output.stdout)
    } else {
        ensure!(command.status()?.success(), "{command:?} failed");
        Ok(Vec::new())
    }
}

pub fn package(
    workspace: &Path,
    runner_temp: &Path,
    preview: &Preview,
    runner: &mut Runner<'_>,
) -> Result<String> {
    let source = workspace.join("source");
    let tools = workspace.join("tools-revision");
    check_head(&source, &preview.revision)?;
    check_head(&tools, &preview.tools)?;
    println!(
        "Building {} at {} with tools at {}",
        preview.tag, preview.revision, preview.tools
    );

    let target = runner_temp.join("windows-packages");
    fs::create_dir(&target)?;
    let folder = workspace.join("downloads");
    fs::create_dir(&folder)?;
    let supplements = tools.join("tools/windows-packages/licenses");

    let mut assets = Vec::new();
    for role in Role::ALL {
        let (binaries, notices) = build_role(
            &source.join(role.crate_path(&preview.crates)),
            role,
            &target.join(role.name()),
            &supplements,
            runner,
        )?;
        let name = preview.filename(role);
        let data = archive(&preview.files(role, binaries, notices)?)?;
        fs::write(folder.join(&name), &data)?;
        assets.push((name, data));
    }
    ensure!(
        git(&source, &["status", "--porcelain", "--untracked-files=no"])?.is_empty(),
        "Build changed tracked source"
    );
    let sums = checksums(asset_slices(&assets));
    fs::write(folder.join(CHECKSUMS), &sums)?;
    let checksum = digest(&sums);
    verify(preview, &folder, &checksum)?;
    print!("{}", std::str::from_utf8(&sums)?);
    println!("{checksum}  {CHECKSUMS}");
    Ok(checksum)
}

pub fn write_output(lines: &[(&str, &str)]) -> Result<()> {
    let mut output = OpenOptions::new()
        .create(true)
        .append(true)
        .open(env::var_os("GITHUB_OUTPUT").context("Missing GITHUB_OUTPUT")?)?;
    for (name, value) in lines {
        writeln!(output, "{name}={value}")?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn supplements_match_reviewed_crates_and_licenses() -> Result<()> {
        let root = tempfile::tempdir()?;
        let manifest = root.path().join("Cargo.toml");
        let mut packages: Vec<_> = SUPPLEMENTS
            .iter()
            .map(|((name, version, license), _)| {
                json!({
                    "name": name, "version": version, "license": license,
                    "source": REGISTRY, "manifest_path": manifest,
                })
            })
            .collect();
        let supplements = Path::new(env!("CARGO_MANIFEST_DIR")).join("licenses");
        let text = String::from_utf8(notices(
            serde_json::from_value(json!({"packages": packages}))?,
            &supplements,
        )?)?;
        assert_eq!(text.matches("Copyright (c) 2021 Bill Avery").count(), 3);
        for expected in [
            "Mozilla Public License Version 2.0",
            "crates/selectors/0.41.0/download",
            "asn1-rs-impl 0.2.0 | MIT/Apache-2.0",
            "Copyright (c) 2017 Pierre Chifflier",
        ] {
            assert!(text.contains(expected));
        }
        for (field, invalid) in [("version", "99.0.0"), ("license", "unknown")] {
            let original = std::mem::replace(&mut packages[0][field], invalid.into());
            let record = json!({"packages": [packages[0]]});
            assert!(notices(serde_json::from_value(record)?, &supplements).is_err());
            packages[0][field] = original;
        }
        Ok(())
    }
}
