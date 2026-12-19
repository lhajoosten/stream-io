use std::ffi::{OsStr, OsString};
use std::io::{self, Write};
use std::path::PathBuf;

use serde::Serialize;
use serde_json::Value;
use serde_json::ser::{Formatter, Serializer};

use crate::{
    calibrate, delivery, delivery_1440, endurance, packaged, score, score_1440, simulate, startup,
};

const USAGE: &str = "Usage: latency-score <command> [arguments]

Commands:
  score <cohort.json>
  score-1440p120 <cohort.json> <60|120>
  calibrate <run.json> [--audit | --cohort]
  delivery-1440p120 <input.json> <60|120>
  delivery <delivery.json>
  endurance <original-directory> [repeat-directory]
  packaged-1440p120 <candidate-directory> <60|120> [baseline-directory]
  segmented-1440p120 <candidate-directory> <60|120> [baseline-directory]
  startup-1440p120 <input.json> <60|120>
  simulate-endurance
";

enum Command {
    Score(PathBuf),
    Score1440(PathBuf, u16),
    Calibrate(PathBuf, calibrate::Mode),
    Delivery(PathBuf),
    Delivery1440(PathBuf, u16),
    Endurance(PathBuf, Option<PathBuf>),
    Packaged(PathBuf, u16, Option<PathBuf>),
    Startup(PathBuf, u16),
    Segmented(PathBuf, u16, Option<PathBuf>),
    Simulate,
}

fn help(command: &str) -> Option<&'static str> {
    match command {
        "score" => Some(
            "Usage: latency-score score <cohort.json>\n\nScore one reconciled capture cohort using exact integer nanoseconds.\n",
        ),
        "score-1440p120" => Some(
            "Usage: latency-score score-1440p120 <cohort.json> <60|120>\n\nScore one reconciled cohort for the selected bitrate in Mbps.\n",
        ),
        "calibrate" => Some(
            "Usage: latency-score calibrate <run.json> [--audit | --cohort]\n\nBound one reconciled capture cohort using offline four-stamp QPC probes.\n",
        ),
        "delivery-1440p120" => Some(
            "Usage: latency-score delivery-1440p120 <input.json> <60|120>\n\nScore one reconciled 1440p120 motion window.\n",
        ),
        "delivery" => Some(
            "Usage: latency-score delivery <delivery.json>\n\nScore delivery in one reconciled 1080p60 window.\n",
        ),
        "endurance" => Some(
            "Usage: latency-score endurance <original-directory> [repeat-directory]\n\nReconcile an offline 1080p60 gameplay attempt and an optional independent repeat.\n",
        ),
        "packaged-1440p120" => Some(
            "Usage: latency-score packaged-1440p120 <candidate-directory> <60|120> [baseline-directory]\n\nAssess a packaged candidate and optional qualified baseline.\n",
        ),
        "segmented-1440p120" => Some(
            "Usage: latency-score segmented-1440p120 <candidate-directory> <60|120> [baseline-directory]\n\nAssess declared mixed-motion windows in a packaged attempt.\n",
        ),
        "startup-1440p120" => Some(
            "Usage: latency-score startup-1440p120 <input.json> <60|120>\n\nScore offline saved-pair startup attempts for one bitrate.\n",
        ),
        "simulate-endurance" => Some(
            "Usage: latency-score simulate-endurance\n\nGenerate two disposable simulated hours and reconcile them.\n",
        ),
        _ => None,
    }
}

fn parse_mode(arg: &OsString, mode: calibrate::Mode) -> Option<calibrate::Mode> {
    let flag = arg.to_str()?;
    // Argparse accepted unambiguous long-option prefixes.
    let new_mode = if "--audit".starts_with(flag) {
        calibrate::Mode::Audit
    } else if "--cohort".starts_with(flag) {
        calibrate::Mode::Cohort
    } else {
        return None;
    };
    if mode != calibrate::Mode::Report && mode != new_mode {
        return None;
    }
    Some(new_mode)
}

fn bitrate(rate: &OsStr) -> Option<u16> {
    match rate.to_str()? {
        "60" => Some(60),
        "120" => Some(120),
        _ => None,
    }
}

fn scan_options(name: &str, args: Vec<OsString>) -> Option<(Vec<OsString>, calibrate::Mode)> {
    let mut positional = Vec::new();
    let mut mode = calibrate::Mode::Report;
    let mut options = true;
    for arg in args {
        if options && arg == "--" {
            options = false;
        } else if options && arg.as_encoded_bytes().starts_with(b"-") && arg != "-" {
            if name != "calibrate" {
                return None;
            }
            mode = parse_mode(&arg, mode)?;
        } else {
            positional.push(arg);
        }
    }
    Some((positional, mode))
}

fn parse_1440(name: &str, path: OsString, rate: &OsStr) -> Option<Command> {
    let bitrate = bitrate(rate)?;
    match name {
        "score-1440p120" => Some(Command::Score1440(path.into(), bitrate)),
        "delivery-1440p120" => Some(Command::Delivery1440(path.into(), bitrate)),
        "startup-1440p120" => Some(Command::Startup(path.into(), bitrate)),
        _ => None,
    }
}

fn parse(name: &str, args: Vec<OsString>) -> Option<Command> {
    let (positional, mode) = scan_options(name, args)?;
    if name == "packaged-1440p120" || name == "segmented-1440p120" {
        return parse_packaged(name, positional);
    }
    parse_existing(name, positional, mode)
}

fn parse_packaged(name: &str, positional: Vec<OsString>) -> Option<Command> {
    let mut positional = positional.into_iter();
    let first = positional.next()?;
    let second = positional.next()?;
    let baseline = positional.next();
    if positional.next().is_some() {
        return None;
    }
    let args = (first.into(), bitrate(&second)?, baseline.map(PathBuf::from));
    Some(if name == "segmented-1440p120" {
        Command::Segmented(args.0, args.1, args.2)
    } else {
        Command::Packaged(args.0, args.1, args.2)
    })
}

fn parse_existing(name: &str, positional: Vec<OsString>, mode: calibrate::Mode) -> Option<Command> {
    let mut positional = positional.into_iter();
    let first = positional.next();
    let second = positional.next();
    if positional.next().is_some() {
        return None;
    }
    match (name, first, second) {
        ("score", Some(path), None) => Some(Command::Score(path.into())),
        ("score-1440p120" | "delivery-1440p120" | "startup-1440p120", Some(path), Some(rate)) => {
            parse_1440(name, path, &rate)
        }
        ("calibrate", Some(path), None) => Some(Command::Calibrate(path.into(), mode)),
        ("delivery", Some(path), None) => Some(Command::Delivery(path.into())),
        ("endurance", Some(original), repeat) => Some(Command::Endurance(
            original.into(),
            repeat.map(PathBuf::from),
        )),
        ("simulate-endurance", None, None) => Some(Command::Simulate),
        _ => None,
    }
}

#[derive(Clone, Copy)]
enum Format {
    Pretty,
    Spaced,
    Compact,
}

/// Match the standard JSON spaces used in delivery and simulator summaries.
pub struct Spaced;

impl Formatter for Spaced {
    fn begin_array_value<W: ?Sized + Write>(
        &mut self,
        writer: &mut W,
        first: bool,
    ) -> io::Result<()> {
        if first {
            Ok(())
        } else {
            writer.write_all(b", ")
        }
    }

    fn begin_object_key<W: ?Sized + Write>(
        &mut self,
        writer: &mut W,
        first: bool,
    ) -> io::Result<()> {
        self.begin_array_value(writer, first)
    }

    fn begin_object_value<W: ?Sized + Write>(&mut self, writer: &mut W) -> io::Result<()> {
        writer.write_all(b": ")
    }
}

pub fn spaced_json(data: &Value, sink: impl Write) -> serde_json::Result<()> {
    data.serialize(&mut Serializer::with_formatter(sink, Spaced))
}

fn emit(mut output: Value, format: Format) -> serde_json::Result<()> {
    if !matches!(format, Format::Compact) {
        output.sort_all_objects();
    }
    let mut sink = io::BufWriter::new(io::stdout().lock());
    match format {
        Format::Pretty => serde_json::to_writer_pretty(&mut sink, &output)?,
        Format::Spaced => spaced_json(&output, &mut sink)?,
        Format::Compact => serde_json::to_writer(&mut sink, &output)?,
    }
    writeln!(sink)
        .and_then(|()| sink.flush())
        .map_err(serde_json::Error::io)
}

fn run(command: Command) -> Result<(Value, Format), String> {
    match command {
        Command::Score(path) => score::run(&path)
            .map(|report| (report, Format::Pretty))
            .map_err(|error| format!("latency-score score: {error}")),
        Command::Score1440(path, bitrate) => score_1440::run(&path, bitrate)
            .map(|report| (report, Format::Pretty))
            .map_err(|error| format!("latency-score score-1440p120: {error}")),
        Command::Calibrate(path, mode) => calibrate::run(&path, mode)
            .map(|report| (report, Format::Compact))
            .map_err(|_| "Invalid calibration file. Check the schema, limits and ledger.".into()),
        Command::Delivery1440(path, bitrate) => delivery_1440::run(&path, bitrate)
            .map(|report| (report, Format::Pretty))
            .map_err(|_| {
                "Invalid 1440p120 delivery file. Check the schema and ledger counts.".into()
            }),
        Command::Delivery(path) => delivery::run(&path)
            .map(|report| (report, Format::Spaced))
            .map_err(|_| "Invalid delivery file. Check the schema and ledger counts.".into()),
        Command::Endurance(original, repeat) => endurance::run(&original, repeat.as_deref())
            .map(|report| (report, Format::Pretty))
            .map_err(|_| "Invalid endurance bundle. Check run.json and the scorer inputs.".into()),
        Command::Packaged(candidate, rate, baseline) => {
            packaged::run(&candidate, rate, baseline.as_deref())
                .map(|report| (report, Format::Pretty))
                .map_err(|_| {
                    "Invalid packaged bundle. Check run.json and the scorer inputs.".into()
                })
        }
        Command::Segmented(candidate, rate, baseline) => {
            packaged::run_segmented(&candidate, rate, baseline.as_deref())
                .map(|report| (report, Format::Pretty))
                .map_err(|_| {
                    "Invalid segmented bundle. Check the declaration and scorer inputs.".into()
                })
        }
        Command::Startup(path, rate) => startup::run(&path, rate)
            .map(|report| (report, Format::Pretty))
            .map_err(|_| {
                "Invalid startup file. Check the schema, limits and attempt history.".into()
            }),
        Command::Simulate => simulate::run()
            .map(|report| (report, Format::Pretty))
            .map_err(|_| "Could not reconcile the synthetic endurance bundles.".into()),
    }
}

pub fn entry(args: impl IntoIterator<Item = OsString>) -> u8 {
    let mut args = args.into_iter();
    let name = args.next();
    let Some(name) = name.as_ref().and_then(|name| name.to_str()) else {
        eprint!("{USAGE}");
        return 2;
    };
    if matches!(name, "-h" | "--help") {
        print!("{USAGE}");
        return 0;
    }
    let Some(command_help) = help(name) else {
        eprint!("{USAGE}");
        return 2;
    };
    let args: Vec<_> = args.collect();
    if args
        .iter()
        .take_while(|arg| *arg != "--")
        .any(|arg| arg == "-h" || arg == "--help")
    {
        print!("{command_help}");
        return 0;
    }
    let Some(command) = parse(name, args) else {
        eprint!("{command_help}");
        return 2;
    };
    match run(command) {
        Ok((report, format)) => match emit(report, format) {
            Ok(()) => 0,
            Err(error) => {
                eprintln!("latency-score: {error}");
                1
            }
        },
        Err(error) => {
            eprintln!("{error}");
            2
        }
    }
}
