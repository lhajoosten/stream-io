use super::{
    CANCEL, Console, Error, LocalConsole, Result, Stream, apartment, cancellable, loopback,
    read_line, trial,
};
use crate::paired::{Mode, approve_share, receive};
use std::time::{Duration, Instant};
use stream_io_native_session::audio_trial::{Host, Laptop, Source};

pub fn paired(mode: Mode) -> Result {
    apartment(|| match mode {
        Mode::Send(source, dir) => {
            let host = Host::enrolled(&dir).map_err(|_| Error::Session)?;
            match source {
                Source::Tone => {
                    println!("One enrolled laptop can request a generated tone. No capture.");
                    host.serve_tone(&CANCEL, &mut std::io::stdout())
                        .map_err(|_| Error::Session)
                }
                Source::SystemPlayback => {
                    let (names, mut devices): (Vec<_>, Vec<_>) =
                        LocalConsole.enumerate()?.into_iter().unzip();
                    let code = trial::challenge();
                    println!(
                        "Host audio is off. Sharing sends ALL playback on one selected output to the enrolled laptop, even if muted there."
                    );
                    println!(
                        "Close private apps and monitoring software first. Only proceed on an approved pair."
                    );
                    println!(
                        "Enter {code} share N to send 600 ms of system playback from output N, or q to cancel. Press Ctrl+C to stop."
                    );
                    let index = approve_share(&read_line()?, &code, &names)?;
                    let device = devices.swap_remove(index);
                    drop(devices);
                    // Do not register a handler while waiting for admission.
                    // Ctrl+C exits normally until the first authenticated pull.
                    let mut failure = None;
                    let mut handler = None;
                    let result =
                        host.serve_system_playback(&CANCEL, &mut std::io::stdout(), || {
                            handler =
                                Some(super::Handler::install().map_err(|_| "handler failed")?);
                            let mut input = loopback::Loopback::open(&device).map_err(|error| {
                                failure = Some(capture_error(error));
                                "capture initialization failed"
                            })?;
                            let failure = &mut failure;
                            Ok(move || {
                                input.block().map_err(|error| {
                                    *failure = Some(capture_error(error));
                                    "capture failed".into()
                                })
                            })
                        });
                    if let Some(handler) = handler {
                        handler.remove()?;
                    }
                    result.map_err(|_| failure.unwrap_or(Error::Session))
                }
            }
        }
        Mode::Receive(source, dir, mode) => {
            println!(
                "Host audio is off by default. Start a matching host trial for each connection."
            );
            println!(
                "Use only the dedicated audio listener. Do not connect to a waiting video trial."
            );
            let laptop = Laptop::enrolled(&dir).map_err(|_| Error::Session)?;
            let settings = laptop.preferences().unwrap_or_else(|_| {
                println!("Could not load local settings. Starting muted at level 1.");
                Default::default()
            });
            receive(
                &mut LocalConsole,
                source,
                mode,
                settings,
                |console, device, choice, settings| {
                    if laptop.save_preferences(settings).is_err() {
                        println!("Cannot save settings. Keeping this selection for this run.");
                    }
                    cancellable(|| {
                        let receiver = laptop
                            .connect(source, &CANCEL)
                            .map_err(|_| Error::Session)?;
                        match source {
                            Source::Tone => println!(
                                "System playback sharing is off. Receiving a generated tone."
                            ),
                            Source::SystemPlayback => {
                                println!("Host system playback sharing is on for this trial.")
                            }
                        }
                        if settings.muted {
                            println!("Muted locally. The host still sends the approved source.");
                        } else {
                            println!("Local playback at level {}.", settings.level);
                        }
                        console.check_cancelled()?;
                        let start = Instant::now();
                        let stream = Stream::open(&device)?;
                        trial::play_received(
                            receiver,
                            stream,
                            choice,
                            || console.check_cancelled().map(|()| start.elapsed()),
                            || std::thread::sleep(Duration::from_millis(3)),
                        )
                    })
                },
            )
        }
    })
}

fn capture_error(error: Error) -> Error {
    match error {
        Error::Device => Error::Capture,
        other => other,
    }
}
