use std::process::ExitCode;

#[cfg(any(windows, test))]
mod deck;
#[cfg(any(windows, test))]
mod game;
#[cfg(any(windows, test))]
mod launch;
#[cfg(any(windows, test))]
mod paired;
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
    use trial::Error;

    if std::env::var_os("CI").is_some()
        || !std::io::stdin().is_terminal()
        || !std::io::stdout().is_terminal()
    {
        eprintln!("Requires local owner permission, an interactive console and --owner-approved.");
        return ExitCode::FAILURE;
    }
    let args = || std::env::args_os().skip(1);
    if let Some(request) = launch::mode(args()) {
        return launch::run(request);
    }
    let result = if let Some(mode) = trial::mode(args()) {
        wasapi::run(mode).map(|()| "Shared render stream drained and closed.")
    } else if let Some(mode) = paired::mode(args()) {
        wasapi::paired(mode).map(|()| "Audio trial complete. Session closed.")
    } else {
        eprintln!(
            "Use --owner-approved with a documented audio mode or --play and a reviewed display route."
        );
        return ExitCode::FAILURE;
    };
    match result {
        Ok(message) => {
            println!("{message}");
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!(
                "{}",
                match error {
                    Error::Session =>
                        "Audio connection unavailable. Check enrollment and start a fresh matching host trial. Host audio is off by default.",
                    Error::Timing | Error::Starved =>
                        "Playback lost timing. Check network and output delays before a fresh trial.",
                    Error::LostUnconfirmed =>
                        "Output lost and cleanup could not be confirmed. Check headphones before a fresh trial.",
                    Error::CleanupUnconfirmed =>
                        "Could not confirm playback stopped. Check the output before another trial.",
                    Error::OutputLost | Error::NoOutput =>
                        "Output missing or lost. Reconnect it and select an output in a fresh trial.",
                    Error::Capture =>
                        "System playback unavailable. Check the selected render endpoint.",
                    Error::Cancelled | Error::InvalidChoice =>
                        "Audio cancelled. Start again for a new selection.",
                    _ => "Playback failed. Check output format and driver before a new trial.",
                }
            );
            ExitCode::FAILURE
        }
    }
}
