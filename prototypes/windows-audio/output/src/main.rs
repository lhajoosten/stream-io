use std::process::ExitCode;

#[cfg(any(windows, test))]
mod trial;
#[cfg(windows)]
mod wasapi;

#[cfg(not(windows))]
fn main() -> ExitCode {
    eprintln!("This output trial requires an interactive Windows console.");
    ExitCode::FAILURE
}

#[cfg(windows)]
fn main() -> ExitCode {
    use std::io::IsTerminal;

    let Some(mode) = trial::mode(std::env::args_os().skip(1)) else {
        eprintln!("Use --owner-approved, optionally followed by --allow-reselection.");
        return ExitCode::FAILURE;
    };
    if std::env::var_os("CI").is_some()
        || !std::io::stdin().is_terminal()
        || !std::io::stdout().is_terminal()
    {
        eprintln!("Requires local owner permission, an interactive console and --owner-approved.");
        return ExitCode::FAILURE;
    }

    match wasapi::run(mode) {
        Ok(()) => {
            println!("Shared render stream drained and closed.");
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("Output trial stopped ({error:?}). No automatic retry or fallback.");
            ExitCode::FAILURE
        }
    }
}
