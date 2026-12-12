use super::{
    CANCEL, Console, Error, LocalConsole, Result, Stream, apartment, cancellable, loopback,
    read_line, trial,
};
use crate::paired::{Mode, approve_share, choose};
use std::hash::{BuildHasher, RandomState};
use std::time::{Duration, Instant};
use stream_io_native_session::audio_trial::{Host, Laptop, Source};

fn challenge() -> String {
    format!("{:08x}", RandomState::new().hash_one(()) as u32)
}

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
                    let code = challenge();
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
        Mode::Receive(source, dir) => {
            println!("Host audio is disabled unless the host starts a matching trial.");
            let laptop = Laptop::enrolled(&dir).map_err(|_| Error::Session)?;
            let settings = laptop.preferences().unwrap_or_else(|_| {
                println!("Could not load local settings. Starting muted at level 1.");
                Default::default()
            });
            let (names, mut devices): (Vec<_>, Vec<_>) =
                LocalConsole.enumerate()?.into_iter().unzip();
            let code = challenge();
            let state = if settings.muted { "muted" } else { "audible" };
            let description = match source {
                Source::Tone => "the generated tone",
                Source::SystemPlayback => "all playback from the approved host output",
            };
            println!(
                "Receive {description}. Saved selection is {state} at level {}.",
                settings.level
            );
            println!(
                "Use safe listening conditions. Playback starts with 100 ms of silence. Press Ctrl+C to stop."
            );
            println!(
                "Enter {code} N mute, {code} N saved ({state}), {code} N unmute, or {code} N level G (audible 1–5). Enter q to cancel."
            );
            let (choice, settings) = choose(&read_line()?, &code, &names, settings)?;
            let device = devices.swap_remove(choice.index);
            drop(devices);
            if laptop.save_preferences(settings).is_err() {
                println!("Settings unavailable. This selection applies only to this trial.");
            }
            if settings.muted {
                println!("Muted locally. The host still sends the approved source.");
            } else {
                println!("Local playback at level {}.", settings.level);
            }
            cancellable(|| {
                let mut receiver = laptop
                    .connect(source, &CANCEL)
                    .map_err(|_| Error::Session)?;
                let start = Instant::now();
                let stream = Stream::open(&device)?;
                trial::play_from(
                    stream,
                    choice,
                    || LocalConsole.check_cancelled().map(|()| start.elapsed()),
                    || std::thread::sleep(Duration::from_millis(3)),
                    |_| receiver.pull().map_err(|_| Error::Session),
                )
                .result()?;
                receiver.finish().map_err(|_| Error::Session)
            })
        }
    })
}

fn capture_error(error: Error) -> Error {
    match error {
        Error::Device => Error::Capture,
        other => other,
    }
}
