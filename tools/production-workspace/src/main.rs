use std::env;
use std::error::Error;
use std::fs;
use std::path::Path;
use std::process::{Command, Stdio};

const WORKSPACE: &str = include_str!("../workspace.toml");

fn main() -> Result<(), Box<dyn Error>> {
    let mut args = env::args_os().skip(1);
    let usage = "usage: production-workspace <new-directory>";
    let destination = args.next().ok_or(usage)?;
    if args.next().is_some() {
        return Err(usage.into());
    }

    let destination = env::current_dir()?.join(destination);
    let parent = destination.parent().ok_or(usage)?;
    fs::create_dir_all(parent)?;
    fs::create_dir(&destination)?;

    if let Err(error) = stage(&destination) {
        fs::remove_dir_all(&destination).map_err(|cleanup_error| {
            format!("Staging failed ({error}). Could not remove {destination:?}: {cleanup_error}")
        })?;
        return Err(error);
    }

    println!("{}", destination.display());
    Ok(())
}

fn stage(destination: &Path) -> Result<(), Box<dyn Error>> {
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut archive = Command::new("git")
        .current_dir(source)
        .args([
            "-c",
            "core.autocrlf=false",
            "-c",
            "core.eol=lf",
            "archive",
            "--format=tar",
            "HEAD",
            "apps/host",
            "apps/laptop",
            "crates/session",
            "crates/windows/Cargo.toml",
            "crates/windows/src/lib.rs",
            "crates/windows/src/codec.rs",
            "crates/windows/src/key_usage.rs",
            "crates/windows/src/private_storage.rs",
        ])
        .stdout(Stdio::piped())
        .spawn()?;
    let input = archive.stdout.take().expect("piped git archive stdout");
    let unpack = Command::new("tar")
        .current_dir(destination)
        .args(["-xf", "-"])
        .stdin(input)
        .status();
    let archived = archive.wait()?;
    if !unpack?.success() || !archived.success() {
        return Err("Could not extract the committed production sources".into());
    }

    // The laptop resolves the native-session and Windows path crates, so
    // its existing lock covers the workspace and its optional features.
    fs::copy(
        destination.join("apps/laptop/src-tauri/Cargo.lock"),
        destination.join("Cargo.lock"),
    )?;
    fs::write(destination.join("Cargo.toml"), WORKSPACE)?;
    Ok(())
}
