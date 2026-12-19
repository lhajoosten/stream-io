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

#[derive(Default)]
struct ParseState {
    decoder: Option<PathBuf>,
    list: bool,
    adapter: Option<String>,
    fixture: Option<PathBuf>,
    display: Option<Display>,
}

enum ParsedOption {
    Decoder(PathBuf),
    List,
    Adapter(String),
    Fixture(PathBuf),
    Display(Display),
}

enum OptionKind {
    Value(ValueKind),
    List,
    Continuous,
    Window,
}

enum ValueKind {
    Decoder,
    Adapter,
    Fixture,
    Final,
}

fn option_kind(key: &OsStr, inline: bool) -> Option<OptionKind> {
    match key.to_str() {
        Some("--decoder") => Some(OptionKind::Value(ValueKind::Decoder)),
        Some("--list-adapters") if !inline => Some(OptionKind::List),
        Some("--adapter-index") => Some(OptionKind::Value(ValueKind::Adapter)),
        Some("--fixture-dir") => Some(OptionKind::Value(ValueKind::Fixture)),
        Some("--show-final-ms") => Some(OptionKind::Value(ValueKind::Final)),
        Some("--show-continuous60") if !inline => Some(OptionKind::Continuous),
        Some("--show-window60") if !inline => Some(OptionKind::Window),
        _ => None,
    }
}

fn parse_option(option: &OsStr, args: &mut impl Iterator<Item = OsString>) -> Result<ParsedOption> {
    let (key, inline) = option
        .to_str()
        .and_then(|option| option.split_once('='))
        .map_or((option, None), |(key, value)| {
            (OsStr::new(key), Some(OsString::from(value)))
        });
    let kind = option_kind(key, inline.is_some())
        .ok_or_else(|| format!("unrecognized option {}", option.to_string_lossy()))?;
    match kind {
        OptionKind::List => Ok(ParsedOption::List),
        OptionKind::Continuous => Ok(ParsedOption::Display(Display::Continuous)),
        OptionKind::Window => Ok(ParsedOption::Display(Display::Window)),
        OptionKind::Value(kind) => parse_option_value(
            kind,
            inline
                .or_else(|| args.next())
                .ok_or("missing option value")?,
        ),
    }
}

fn parse_option_value(kind: ValueKind, value: OsString) -> Result<ParsedOption> {
    match kind {
        ValueKind::Decoder => Ok(ParsedOption::Decoder(value.into())),
        ValueKind::Adapter => Ok(ParsedOption::Adapter(adapter_index(&value)?)),
        ValueKind::Fixture => Ok(ParsedOption::Fixture(value.into())),
        ValueKind::Final => Ok(ParsedOption::Display(Display::Final(preview_duration(
            value,
        )?))),
    }
}

impl ParseState {
    fn apply(&mut self, option: ParsedOption) -> Result<()> {
        match option {
            ParsedOption::Decoder(decoder) => self.decoder = Some(decoder),
            ParsedOption::List => self.list = true,
            ParsedOption::Adapter(adapter) => self.adapter = Some(adapter),
            ParsedOption::Fixture(fixture) => self.fixture = Some(fixture),
            ParsedOption::Display(requested) => {
                if let Some(previous) = &self.display
                    && std::mem::discriminant(previous) != std::mem::discriminant(&requested)
                {
                    return Err("select only one preview mode".into());
                }
                self.display = Some(requested);
            }
        }
        Ok(())
    }
}

fn parse(mut args: impl Iterator<Item = OsString>) -> Result<Config> {
    let mut state = ParseState::default();
    while let Some(option) = args.next() {
        state.apply(parse_option(&option, &mut args)?)?;
    }
    let ParseState {
        decoder,
        list,
        adapter,
        fixture,
        display,
    } = state;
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

fn validate_decoder(decoder: &Path) -> std::result::Result<PathBuf, TargetError> {
    let decoder = decoder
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
    Ok(decoder)
}

fn target(
    config: Config,
    read: impl FnOnce(&Path) -> Result<Vec<u8>>,
    mut run: impl FnMut(&Path, &[&str], Option<&[u8]>, Duration) -> io::Result<i32>,
    mut stdout: impl Write,
) -> std::result::Result<i32, TargetError> {
    let decoder = validate_decoder(&config.decoder)?;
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
