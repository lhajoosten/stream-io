//! Disposable native session and mock audio integration tests.

mod fixture;
#[cfg(target_os = "linux")]
mod output;
mod process;

use std::{
    env,
    ffi::OsString,
    io,
    path::{Path, PathBuf},
};

use fixture::{Fixture, compile_codecs};
use process::{cargo_test, checked, error};

const USAGE: &str = "Usage: stream-io-fixture-runner [--live-test | --first-run | --synthetic-video BUNDLE | --setup-test BUNDLE | --control | --audio | --setup-handoff | --gameplay | --paired-output BUNDLE]\n--gameplay and --paired-output require Linux.";

#[derive(Debug)]
enum Mode {
    OwnedPair,
    Live,
    FirstRun,
    SyntheticVideo(PathBuf),
    Setup(PathBuf),
    Control,
    Audio,
    SetupHandoff,
    #[cfg(target_os = "linux")]
    Gameplay,
    #[cfg(target_os = "linux")]
    PairedOutput(PathBuf),
}

impl Mode {
    fn parse(mut args: impl Iterator<Item = OsString>) -> io::Result<Option<Self>> {
        let usage = || io::Error::new(io::ErrorKind::InvalidInput, USAGE);
        let Some(argument) = args.next() else {
            return Ok(Some(Self::OwnedPair));
        };
        let argument = argument.to_str().ok_or_else(usage)?;
        let (flag, inline) = argument.split_once('=').unwrap_or((argument, ""));
        let mode = Self::parse_flag(flag, argument, inline, &mut args)?;
        if args.next().is_some() {
            return Err(usage());
        }
        Ok(mode)
    }

    fn parse_flag(
        flag: &str,
        argument: &str,
        inline: &str,
        args: &mut impl Iterator<Item = OsString>,
    ) -> io::Result<Option<Self>> {
        let usage = || io::Error::new(io::ErrorKind::InvalidInput, USAGE);
        let mut bundle = || {
            if !inline.is_empty() {
                return Ok(PathBuf::from(inline));
            }
            args.next()
                .filter(|value| !value.as_encoded_bytes().starts_with(b"-"))
                .map(PathBuf::from)
                .ok_or_else(usage)
        };
        let mode = match flag {
            "--synthetic-video" => Self::SyntheticVideo(bundle()?),
            "--setup-test" => Self::Setup(bundle()?),
            #[cfg(target_os = "linux")]
            "--paired-output" => Self::PairedOutput(bundle()?),
            #[cfg(not(target_os = "linux"))]
            "--gameplay" | "--paired-output" => {
                return Err(error("The selected audio output fixture requires Linux."));
            }
            _ => return Self::parse_simple(flag, argument, args),
        };
        Ok(Some(mode))
    }

    fn parse_simple(
        flag: &str,
        argument: &str,
        args: &mut impl Iterator<Item = OsString>,
    ) -> io::Result<Option<Self>> {
        let usage = || io::Error::new(io::ErrorKind::InvalidInput, USAGE);
        let mode = match flag {
            _ if flag != argument => return Err(usage()),
            "-h" | "--help" if args.next().is_none() => return Ok(None),
            "--live-test" => Self::Live,
            "--first-run" => Self::FirstRun,
            "--control" => Self::Control,
            "--audio" => Self::Audio,
            "--setup-handoff" => Self::SetupHandoff,
            #[cfg(target_os = "linux")]
            "--gameplay" => Self::Gameplay,
            _ => return Err(usage()),
        };
        Ok(Some(mode))
    }

    fn kind(&self) -> &'static str {
        match self {
            Self::Audio => "audio",
            Self::Control => "control",
            #[cfg(target_os = "linux")]
            Self::Gameplay => "gameplay",
            #[cfg(target_os = "linux")]
            Self::PairedOutput(_) => "audio and video",
            _ => "native",
        }
    }
}

fn owned_pair(mode: Mode, session: &Path, fixture: &Fixture) -> io::Result<()> {
    let root = fixture.path();
    let (features, filters): (&str, &[&str]) = match mode {
        Mode::SyntheticVideo(bundle) => {
            fixture.prepare_video(&bundle, true)?;
            ("loopback-fixture", &["--show-output"])
        }
        Mode::Setup(bundle) => {
            fixture.prepare_video(&bundle, false)?;
            ("loopback-fixture,setup-test", &["setup::", "--show-output"])
        }
        Mode::FirstRun | Mode::Live => {
            let features = "loopback-fixture,live-test";
            let codecs = root.join("codecs");
            std::fs::create_dir(&codecs)?;
            compile_codecs(session, &codecs, "video-encode.exe")?;
            let filters: &[&str] = if matches!(mode, Mode::FirstRun) {
                checked(
                    cargo_test(session, root)
                        .args(["--features", features, "--lib", "first_run::tests"])
                        .args(["--", "--ignored", "--test-threads=1"]),
                    "first-run enrollment tests",
                )?;
                &["live::guided_first_run", "--show-output"]
            } else {
                &["live::", "--skip", "guided_first_run", "--show-output"]
            };
            (features, filters)
        }
        _ => ("loopback-fixture", &["--skip", "video::"]),
    };
    checked(
        cargo_test(session, root)
            .args(["--features", features, "--test", "owned_pair"])
            .args(["--", "--ignored", "--test-threads=1"])
            .args(filters),
        "owned-pair tests",
    )
}

fn run_mode(mode: Mode, session: &Path, fixture: &Fixture) -> io::Result<()> {
    #[cfg(target_os = "linux")]
    match mode {
        Mode::Gameplay => return output::gameplay(session, fixture),
        Mode::PairedOutput(bundle) => return output::paired(session, fixture, &bundle),
        _ => {}
    }
    if !matches!(mode, Mode::FirstRun) {
        fixture.certificates(session)?;
    }
    let root = fixture.path();
    let (selection, label) = match mode {
        Mode::Control => (["--lib", "control_trial::tests::"], "control trial"),
        Mode::Audio => (["--test", "audio_trial"], "audio trial"),
        Mode::SetupHandoff => (["--lib", "setup_handoff"], "setup handoff"),
        _ => return owned_pair(mode, session, fixture),
    };
    checked(
        cargo_test(session, root)
            .args(["-j2", "--features", "loopback-fixture"])
            .args(selection)
            .args(["--", "--ignored", "--test-threads=1"]),
        label,
    )
}

fn run(mode: Mode) -> io::Result<()> {
    let session = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let kind = mode.kind();
    let fixture = Fixture::create()?;
    let result = run_mode(mode, &session, &fixture);
    // Attempt and check removal on failures too, after children release files.
    if let Err(cleanup) = fixture.remove() {
        return match result {
            Ok(()) => Err(cleanup),
            Err(test) => Err(error(format!("{test}\n{cleanup}"))),
        };
    }
    result?;
    println!("Disposable {kind} pair removed.");
    Ok(())
}

fn main() -> std::process::ExitCode {
    let result = match Mode::parse(env::args_os().skip(1)) {
        Ok(Some(mode)) => run(mode),
        Ok(None) => {
            println!("{USAGE}");
            Ok(())
        }
        Err(err) => Err(err),
    };
    match result {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("{err}");
            std::process::ExitCode::FAILURE
        }
    }
}
