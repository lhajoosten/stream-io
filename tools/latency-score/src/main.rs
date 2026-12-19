mod calibrate;
mod cli;
mod delivery;
mod delivery_1440;
mod endurance;
mod input;
mod packaged;
mod score;
mod score_1440;
mod simulate;

fn main() -> std::process::ExitCode {
    cli::entry(std::env::args_os().skip(1)).into()
}
