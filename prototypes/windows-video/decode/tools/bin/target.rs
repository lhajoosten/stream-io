use std::ffi::{OsStr, OsString};
use std::fs::File;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

use sha2::{Digest, Sha256};
use stream_io_decoder_tools::{disk_input, wait};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

const DEADLINE: Duration = Duration::from_secs(15);
const PREVIEW_DEADLINE: Duration = Duration::from_secs(20);
const CONTINUOUS_DEADLINE: Duration = Duration::from_secs(40);
const FIXTURE: [Pin<'_>; 2] = [
    Pin {
        name: "synthetic-60.csv",
        length: 1926,
        digest: "d3438b28895849976e046f82c4798d1d40931562b10a3bc22637061299d40419",
    },
    Pin {
        name: "synthetic-60.h264",
        length: 21243,
        digest: "b554078b735527a66890672ec2c45586e2554646051d1698ccd8945099d7864a",
    },
];
const USAGE: &str = "usage: stream-io-decoder-target --decoder PATH (--list-adapters | --adapter-index INDEX --fixture-dir DIR [--show-final-ms MS | --show-continuous60 | --show-window60])";

struct Pin<'a> {
    name: &'a str,
    length: usize,
    digest: &'a str,
}

fn read_pinned_bundle(folder: &Path, pins: &[Pin<'_>]) -> Result<Vec<u8>> {
    let mut bundle = Vec::new();
    for pin in pins {
        let path = folder.join(pin.name);
        if !path.is_file() {
            return Err(format!("{}: expected a regular file", pin.name).into());
        }
        let mut data = Vec::with_capacity(pin.length + 1);
        File::open(path)?
            .take((pin.length + 1) as u64)
            .read_to_end(&mut data)?;
        if data.len() != pin.length || format!("{:x}", Sha256::digest(&data)) != pin.digest {
            return Err(format!("{}: pinned length or SHA-256 mismatch", pin.name).into());
        }
        bundle.extend(data);
    }
    Ok(bundle)
}

fn run_native(
    executable: &Path,
    args: &[&str],
    payload: Option<&[u8]>,
    timeout: Duration,
) -> io::Result<i32> {
    let input = match payload {
        Some(data) => Stdio::from(disk_input(data)?),
        None => Stdio::null(),
    };
    let mut child = Command::new(executable).args(args).stdin(input).spawn()?;
    wait(&mut child, timeout).map(|status| status.code().unwrap_or(1))
}

#[derive(Clone, Debug)]
enum Display {
    Final(String),
    Continuous,
    Window,
}

#[derive(Debug)]
enum Action {
    List,
    Replay {
        adapter: String,
        fixture: PathBuf,
        display: Option<Display>,
    },
}

#[derive(Debug)]
struct Config {
    decoder: PathBuf,
    action: Action,
}

fn adapter_index(value: &OsStr) -> Result<String> {
    let invalid = "expected an unsigned 32-bit adapter index";
    let value = value.to_str().ok_or(invalid)?;
    if value.is_empty() || value.len() > 10 || !value.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(invalid.into());
    }
    let index = value.parse::<u32>().map_err(|_| invalid)?;
    Ok(index.to_string())
}

fn preview_duration(value: OsString) -> Result<String> {
    let invalid = "expected 100 to 5000 milliseconds without leading zeros";
    let value = value.into_string().map_err(|_| invalid)?;
    if !matches!(value.len(), 3 | 4)
        || value.starts_with('0')
        || !value.bytes().all(|byte| byte.is_ascii_digit())
        || !value
            .parse::<u32>()
            .is_ok_and(|number| (100..=5000).contains(&number))
    {
        return Err(invalid.into());
    }
    Ok(value)
}

fn parse(mut args: impl Iterator<Item = OsString>) -> Result<Config> {
    let mut decoder = None;
    let mut list = false;
    let mut adapter = None;
    let mut fixture = None;
    let mut display = None;
    while let Some(option) = args.next() {
        let (key, inline) = option
            .to_str()
            .and_then(|option| option.split_once('='))
            .map_or((option.as_os_str(), None), |(key, value)| {
                (OsStr::new(key), Some(OsString::from(value)))
            });
        let mut value = || {
            inline
                .clone()
                .or_else(|| args.next())
                .ok_or("missing option value")
        };
        let requested_display = match key.to_str() {
            Some("--decoder") => {
                decoder = Some(value()?.into());
                None
            }
            Some("--list-adapters") if inline.is_none() => {
                list = true;
                None
            }
            Some("--adapter-index") => {
                adapter = Some(adapter_index(&value()?)?);
                None
            }
            Some("--fixture-dir") => {
                fixture = Some(value()?.into());
                None
            }
            Some("--show-final-ms") => Some(Display::Final(preview_duration(value()?)?)),
            Some("--show-continuous60") if inline.is_none() => Some(Display::Continuous),
            Some("--show-window60") if inline.is_none() => Some(Display::Window),
            _ => return Err(format!("unrecognized option {}", option.to_string_lossy()).into()),
        };
        if let Some(requested) = requested_display {
            if let Some(previous) = &display
                && std::mem::discriminant(previous) != std::mem::discriminant(&requested)
            {
                return Err("select only one preview mode".into());
            }
            display = Some(requested);
        }
    }
    let decoder = decoder.ok_or("--decoder is required")?;
    let action = match (list, adapter, fixture, display) {
        (true, None, None, None) => Action::List,
        (false, Some(adapter), Some(fixture), display) => Action::Replay {
            adapter,
            fixture,
            display,
        },
        _ => {
            return Err(
                "supply --list-adapters alone or --adapter-index with --fixture-dir".into(),
            );
        }
    };
    Ok(Config { decoder, action })
}

enum TargetError {
    Timeout(String),
    Other(Box<dyn std::error::Error>),
}

fn target(
    config: Config,
    read: impl FnOnce(&Path) -> Result<Vec<u8>>,
    mut run: impl FnMut(&Path, &[&str], Option<&[u8]>, Duration) -> io::Result<i32>,
    mut stdout: impl Write,
) -> std::result::Result<i32, TargetError> {
    let decoder = config
        .decoder
        .canonicalize()
        .map_err(|error| TargetError::Other(error.into()))?;
    if !decoder.is_file()
        || !decoder
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("exe"))
    {
        return Err(TargetError::Other(
            "--decoder must be a regular .exe file".into(),
        ));
    }
    let mut native = |args: &[&str], payload, timeout| {
        run(&decoder, args, payload, timeout).map_err(|error| {
            if error.kind() == io::ErrorKind::TimedOut {
                TargetError::Timeout(args[0].to_owned())
            } else {
                TargetError::Other(error.into())
            }
        })
    };
    let Action::Replay {
        adapter,
        fixture,
        display,
    } = config.action
    else {
        return native(&["--list-adapters"], None, DEADLINE);
    };

    let bundle = read(&fixture).map_err(TargetError::Other)?;
    writeln!(stdout, "fixture=verified profile=1080p60 bytes=23169")
        .and_then(|()| stdout.flush())
        .map_err(|error| TargetError::Other(error.into()))?;
    if let Some(Display::Final(duration)) = display {
        return native(
            &["--show-reference-bgra60", &adapter, &duration],
            Some(&bundle),
            PREVIEW_DEADLINE,
        );
    }
    let probe = native(&["--probe", &adapter], None, DEADLINE)?;
    if probe != 0 {
        return Ok(probe);
    }
    let (mode, deadline) = match display {
        Some(Display::Continuous) => ("--show-continuous60", CONTINUOUS_DEADLINE),
        Some(Display::Window) => ("--show-window60", CONTINUOUS_DEADLINE),
        _ => ("--pre-eos60", DEADLINE),
    };
    native(&[mode, &adapter], Some(&bundle), deadline)
}

fn main() {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    if args.iter().any(|arg| arg == "--help" || arg == "-h") {
        println!("{USAGE}");
        return;
    }
    let config = match parse(args.into_iter()) {
        Ok(config) => config,
        Err(error) => {
            eprintln!("{USAGE}\nerror: {error}");
            std::process::exit(2);
        }
    };
    if !cfg!(target_os = "windows") {
        eprintln!("{USAGE}\nerror: use this entry point on the approved Windows target");
        std::process::exit(2);
    }
    let code = match target(
        config,
        |folder| read_pinned_bundle(folder, &FIXTURE),
        run_native,
        io::stdout(),
    ) {
        Ok(code) => code,
        Err(TargetError::Timeout(mode)) => {
            eprintln!("{mode}: direct decoder process timed out");
            124
        }
        Err(TargetError::Other(error)) => {
            eprintln!("decoder target: {error}");
            2
        }
    };
    std::process::exit(code);
}

#[cfg(test)]
#[path = "target_tests.rs"]
mod tests;
