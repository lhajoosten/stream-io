use std::env;
use std::path::Path;

use anyhow::{Context, Result, bail};
use windows_hardware::release;

fn main() -> Result<()> {
    let args: Vec<_> = env::args_os().skip(1).collect();
    match args.as_slice() {
        [operation, folder] if operation == "inspect" => release::inspect(Path::new(folder)),
        #[cfg(not(windows))]
        [operation] if operation == "check" => release::run(&env::current_dir()?, None),
        #[cfg(not(windows))]
        [operation, folder] if operation == "publish" => {
            release::run(&env::current_dir()?, Some(Path::new(folder)))
        }
        [operation, root] if operation == "lifecycle" => {
            windows_hardware::lifecycle::run(Path::new(root))
        }
        [operation, root, flag, scratch] if operation == "lifecycle" && flag == "--isolated-vm" => {
            windows_hardware::lifecycle::run_isolated_vm(Path::new(root), Path::new(scratch))
        }
        [operation, root, folder, tag] if operation == "smoke" => {
            windows_hardware::windows_runner::smoke(
                Path::new(root),
                Path::new(folder),
                tag.to_str().context("Expected ASCII tag")?,
            )
        }
        #[cfg(windows)]
        [operation, root, destination, tag] if operation == "build" => {
            let source = Path::new(root).canonicalize()?;
            let destination = Path::new(destination);
            first_run_kit::validate_destination(&source, destination)?;
            windows_hardware::build::package(
                &source,
                destination,
                tag.to_str().context("Expected ASCII tag")?,
                env::var("SOURCE_SHA").ok().as_deref(),
                &mut first_run_kit::run_command,
                &mut std::io::stdout().lock(),
            )
        }
        _ => bail!(
            "Expected check, inspect <dir>, publish <dir>, build <source> <new dir> <tag>, smoke <source> <dir> <tag> or lifecycle <source> [--isolated-vm <empty local dir>] on the supported runner"
        ),
    }
}
