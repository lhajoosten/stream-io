use std::env;
use std::io;
use std::path::Path;
use std::process::ExitCode;

use anyhow::{Context, Result, ensure};
use first_run_kit::{run_command, stage, validate_destination};
use windows_packages::git;

fn main() -> ExitCode {
    if let Err(error) = run() {
        eprintln!("First-run kit build failed. {error:#}");
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}

fn run() -> Result<()> {
    let args: Vec<_> = env::args_os().skip(1).collect();
    ensure!(
        args.len() == 1,
        "Usage: first-run-kit <new local directory>"
    );
    ensure!(
        cfg!(all(windows, target_arch = "x86_64")),
        "Use a Windows x64 builder"
    );

    let start = Path::new(env!("CARGO_MANIFEST_DIR"));
    let root = git(start, &["rev-parse", "--show-toplevel"])?;
    let root = String::from_utf8(root).context("Checkout path is not UTF-8")?;
    let root = Path::new(root.trim_end_matches(['\r', '\n']));
    let destination = Path::new(&args[0]);
    validate_destination(root, destination)?;
    stage(
        root,
        destination,
        &mut run_command,
        &mut io::stdout().lock(),
    )
}
