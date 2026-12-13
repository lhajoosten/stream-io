mod calibrate;
mod cli;
mod delivery;
mod endurance;
mod input;
mod score;
mod simulate;

fn main() -> std::process::ExitCode {
    cli::entry(std::env::args_os().skip(1)).into()
}
