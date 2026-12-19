use std::env;
use std::ffi::OsString;
use std::path::Path;

use anyhow::{Context, Result, bail};
use windows_hardware::release;

fn main() -> Result<()> {
    let args: Vec<_> = env::args_os().skip(1).collect();
    let Some((operation, rest)) = args.split_first() else {
        return usage();
    };
    if operation == "compare" {
        return windows_hardware::compare::run_args(rest);
    }
    if operation == "inspect" {
        return match rest {
            [folder] => release::inspect(Path::new(folder)),
            _ => usage(),
        };
    }
    #[cfg(not(windows))]
    if operation == "check" || operation == "publish" {
        return publication(operation, rest);
    }
    if operation == "lifecycle" {
        return lifecycle(rest);
    }
    if operation == "smoke" {
        return smoke(rest);
    }
    #[cfg(windows)]
    if operation == "build" {
        return build(rest);
    }
    usage()
}

#[cfg(not(windows))]
fn publication(operation: &OsString, args: &[OsString]) -> Result<()> {
    match (operation.to_str(), args) {
        (Some("check"), []) => release::run(&env::current_dir()?, None),
        (Some("publish"), [folder]) => release::run(&env::current_dir()?, Some(Path::new(folder))),
        _ => usage(),
    }
}

fn lifecycle(args: &[OsString]) -> Result<()> {
    match args {
        [root] => windows_hardware::lifecycle::run(Path::new(root)),
        [root, flag, scratch] if flag == "--isolated-vm" => {
            windows_hardware::lifecycle::run_isolated_vm(Path::new(root), Path::new(scratch))
        }
        _ => usage(),
    }
}

fn smoke(args: &[OsString]) -> Result<()> {
    match args {
        [root, folder, tag] => windows_hardware::windows_runner::smoke(
            Path::new(root),
            Path::new(folder),
            tag.to_str().context("Expected ASCII tag")?,
        ),
        _ => usage(),
    }
}

#[cfg(windows)]
fn build(args: &[OsString]) -> Result<()> {
    match args {
        [root, destination, tag] => {
            let source = Path::new(root).canonicalize()?;
            let destination = Path::new(destination);
            first_run_kit::validate_destination(&source, destination)?;
            windows_hardware::build::package(
                windows_hardware::build::PackageRequest {
                    root: &source,
                    destination,
                    tag: tag.to_str().context("Expected ASCII tag")?,
                    expected_source: env::var("SOURCE_SHA").ok().as_deref(),
                },
                &mut first_run_kit::run_command,
                &mut std::io::stdout().lock(),
            )
        }
        _ => usage(),
    }
}

fn usage<T>() -> Result<T> {
    bail!(
        "Expected compare <left dir> <left tag> <left SHA> <right dir> <right tag> <right SHA>, check, inspect <dir>, publish <dir>, build <source> <new dir> <tag>, smoke <source> <dir> <tag> or lifecycle <source> [--isolated-vm <empty local dir>] on the supported runner"
    )
}
