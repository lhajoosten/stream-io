mod build;
mod stage;

#[cfg(windows)]
mod windows;

pub use build::{
    DESKTOP_120_HEIGHTS, DESKTOP_PINS, Environment, MOTION_PINS, Output, VIDEO, build_decoder,
    build_environment, build_programs, cargo_release_build, program_path, read_program,
    run_command,
};
pub use stage::{extract_sources, publish, require_new_destination, stage, verify_motion_pins};

#[cfg(windows)]
pub use windows::validate_destination;

#[cfg(not(windows))]
pub fn validate_destination(
    _root: &std::path::Path,
    _destination: &std::path::Path,
) -> anyhow::Result<()> {
    anyhow::bail!("Use a Windows x64 builder")
}
