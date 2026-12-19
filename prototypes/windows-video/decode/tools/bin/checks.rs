use std::io::{self, Write};
use std::path::Path;
use std::process::{Command, ExitCode, Output};
use std::time::Duration;

use stream_io_decoder_tools::{Input, capture};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

const PRE_DEVICE: Duration = Duration::from_secs(5);
const PLAYER: Duration = Duration::from_secs(15);
const BAD_ADAPTER: &str = "4294967295";
const USAGE: &str = "usage: stream-io-decoder-checks player EXECUTABLE [--desktop-1440] | profiles BUILD_DIR | preview EXECUTABLE | received EXECUTABLE";

const SHARED_OUTCOMES: &[&str] = &[
    "accepted", "hidden", "hidden", "accepted", "accepted", "accepted",
];
const DROPS: &[&str] = &[
    "accepted",
    "busy",
    "accepted",
    "superseded",
    "accepted",
    "readiness",
    "occluded",
    "other",
    "accepted",
    "hidden",
    "readiness",
];

fn contains(data: &[u8], marker: &str) -> bool {
    data.windows(marker.len())
        .any(|window| window == marker.as_bytes())
}

fn decimal(value: &str) -> bool {
    value == "0"
        || (!value.is_empty()
            && !value.starts_with('0')
            && value.bytes().all(|byte| byte.is_ascii_digit()))
}

fn check_gpu_stats(mode: &str, stats_line: &str, outcomes: &[&str]) -> Result<()> {
    let columns: Vec<_> = stats_line
        .strip_suffix('\n')
        .unwrap_or_default()
        .split(' ')
        .collect();
    let ["STATS", wait, expired, limit, observed, intervals, gap] = columns.as_slice() else {
        return Err(format!("{mode}: invalid STATS").into());
    };
    let values = [wait, expired, limit, observed, intervals, gap];
    if stats_line.len() >= 96 || !values.iter().all(|value| decimal(value)) {
        return Err(format!("{mode}: invalid STATS").into());
    }
    let values: Vec<_> = values
        .into_iter()
        .map(|value| value.parse::<u64>())
        .collect::<std::result::Result<_, _>>()?;
    let [wait, expired, limit, observed, intervals, gap] = values.as_slice() else {
        unreachable!("exactly six STATS columns validated");
    };
    let misses = u64::from(mode == "gpu-drop");
    let accepted = outcomes
        .iter()
        .filter(|outcome| **outcome == "accepted")
        .count() as u64;
    if (*expired, *limit, *observed) != (misses, misses, accepted) {
        return Err(format!("{mode}: wrong slot or observation counts").into());
    }
    if intervals >= observed
        || *gap != if *intervals > 0 { 2 } else { 0 }
        || *wait != misses * 16000
    {
        return Err(format!("{mode}: wrong wait or refresh samples").into());
    }
    Ok(())
}

fn check_player_receipt(mode: &str, data: &[u8], outcomes: &[&str], complete: bool) -> Result<()> {
    let log = std::str::from_utf8(data)?;
    let mut lines: Vec<_> = log.split_inclusive('\n').collect();
    let gpu = mode.starts_with("gpu-");
    if complete {
        if lines.pop() != Some(format!("DONE {}\n", outcomes.len()).as_str()) {
            return Err(format!("{mode}: missing DONE").into());
        }
        if gpu {
            check_gpu_stats(mode, lines.pop().unwrap_or_default(), outcomes)?;
        }
    }

    if lines.len() != outcomes.len() {
        return Err(format!(
            "{mode}: expected {} records, got {}",
            outcomes.len(),
            lines.len()
        )
        .into());
    }
    check_player_records(mode, &lines, outcomes, gpu)?;
    Ok(())
}

fn check_player_records(mode: &str, lines: &[&str], outcomes: &[&str], gpu: bool) -> Result<()> {
    for (tick, (line, outcome)) in lines.iter().zip(outcomes).enumerate() {
        check_player_record(mode, line, outcome, gpu, tick)?;
    }
    Ok(())
}

fn check_player_record(
    mode: &str,
    line: &str,
    outcome: &str,
    gpu: bool,
    tick: usize,
) -> Result<()> {
    let (decoded, presented) = parse_player_record(mode, line, outcome, gpu, tick)?;
    let valid = if outcome == "accepted" {
        (presented.len(), presented) >= (decoded.len(), decoded)
    } else {
        presented == "0"
    };
    if !valid {
        return Err(format!("{mode}: wrong present timestamp at tick {tick}").into());
    }
    Ok(())
}

fn parse_player_record<'a>(
    mode: &str,
    line: &'a str,
    outcome: &str,
    gpu: bool,
    tick: usize,
) -> Result<(&'a str, &'a str)> {
    let marker = if gpu { "GPU" } else { "FRAME" };
    let line = line.strip_suffix('\n').unwrap_or_default();
    let columns: Vec<_> = line.split(' ').collect();
    let (kind, identity, decoded, presented) = record_fields(&columns, outcome, gpu)
        .ok_or_else(|| format!("{mode}: unexpected {marker} record at tick {tick}"))?;
    if kind != marker
        || identity != tick.to_string()
        || !decimal(decoded)
        || decoded == "0"
        || !decimal(presented)
    {
        return Err(format!("{mode}: unexpected {marker} record at tick {tick}").into());
    }
    Ok((decoded, presented))
}

fn record_fields<'a>(
    columns: &[&'a str],
    outcome: &str,
    gpu: bool,
) -> Option<(&'a str, &'a str, &'a str, &'a str)> {
    match columns {
        [kind, identity, decoded, presented] if !gpu => Some((kind, identity, decoded, presented)),
        [kind, identity, decoded, presented, detail] if gpu && *detail == outcome => {
            Some((kind, identity, decoded, presented))
        }
        _ => None,
    }
}

fn player_case(binary: &Path, mode: &str, outcomes: &[&str]) -> Result<()> {
    // Successful completion sends END1. Cancellation and premature EOF use an empty pipe.
    let complete = matches!(
        mode,
        "recover" | "display" | "display-session" | "bars" | "gpu-recover" | "gpu-drop"
    );
    let mut packet = Vec::new();
    if complete {
        packet.extend_from_slice(b"END1");
        packet.extend_from_slice(&u32::try_from(outcomes.len())?.to_be_bytes());
    }
    let mut command = Command::new(binary);
    command.arg(mode);
    let output = capture(command, Input::Pipe(&packet), PLAYER)?;
    io::stderr().write_all(&output.stderr)?;
    if !output.status.success() {
        return Err(format!("{mode}: player child exited with {}", output.status).into());
    }
    check_player_receipt(mode, &output.stdout, outcomes, complete)?;
    let paints = outcomes
        .iter()
        .filter(|outcome| **outcome == "accepted")
        .count();
    println!(
        "player case={mode} frames={} paints={paints} teardown=ok",
        outcomes.len()
    );
    io::stdout().flush()?;
    Ok(())
}

fn player(binary: &Path, desktop: bool) -> Result<()> {
    let binary = binary.canonicalize()?;
    if desktop {
        for mode in ["display", "display-session"] {
            player_case(&binary, mode, SHARED_OUTCOMES)?;
        }
        return Ok(());
    }
    player_full_suite(&binary)
}

fn player_full_suite(binary: &Path) -> Result<()> {
    player_case(binary, "bars", &["accepted"; 4])?;
    for mode in ["recover", "display", "display-session", "gpu-recover"] {
        player_case(binary, mode, SHARED_OUTCOMES)?;
    }
    player_case(binary, "gpu-drop", DROPS)?;
    for mode in ["gpu-loss", "gpu-pace-close"] {
        player_case(binary, mode, &["accepted"])?;
    }
    for mode in ["escape", "disconnect", "close", "eof"] {
        player_case(binary, mode, &["accepted"])?;
        player_case(binary, &format!("gpu-{mode}"), &["accepted"])?;
    }
    Ok(())
}

fn outcome(output: &Output, code: i32, marker: &str) -> bool {
    output.status.code() == Some(code)
        && output.stdout.is_empty()
        && contains(&output.stderr, marker)
}

fn profiles(directory: &Path) -> Result<()> {
    let directory = directory.canonicalize()?;
    for target in [
        "kit",
        "decode",
        "decode-1440",
        "decode-1440-120",
        "decode-1600-120",
        "decode-1800-120",
    ] {
        let desktop = target.starts_with("decode-");
        let binary = directory.join(target).join(if desktop {
            format!("video-{target}.exe")
        } else {
            "video-decode.exe".to_owned()
        });
        let mut modes = vec![
            "--live-synthetic",
            "--live-synthetic-d3d11",
            "--live-display",
            "--live-display-session",
        ];
        if desktop {
            modes.extend(["--adapter", "--show-window60"]);
        }
        for mode in modes {
            check_profile_mode(&binary, target, mode, desktop)?;
            println!("{target} {mode} guard passed");
        }
    }
    Ok(())
}

fn check_profile_mode(binary: &Path, target: &str, mode: &str, desktop: bool) -> Result<()> {
    let display = mode.starts_with("--live-display");
    let disabled = (target == "kit" && display) || (desktop && !display);
    for rate in [None, Some("120"), Some("240"), Some("0120")] {
        // Invalid record and impossible adapter keep every child on early rejection paths.
        let mut command = Command::new(binary);
        command.args([mode, BAD_ADAPTER]);
        if let Some(rate) = rate {
            command.args(["--mbps", rate]);
        }
        let output = capture(command, Input::Pipe(b"invalid!"), PRE_DEVICE)?;
        check_profile_output(target, mode, rate, disabled, &output)?;
    }
    Ok(())
}

fn check_profile_output(
    target: &str,
    mode: &str,
    rate: Option<&str>,
    disabled: bool,
    output: &Output,
) -> Result<()> {
    let display = mode.starts_with("--live-display");
    let allowed = !disabled && (rate.is_none() || (display && matches!(rate, Some("120" | "240"))));
    let (code, marker) = if allowed {
        (4, "stage=live-sequence")
    } else {
        (2, "usage:")
    };
    if !outcome(output, code, marker) {
        return Err(format!(
            "unexpected {target} {mode} rate={} exit {}",
            rate.unwrap_or("None"),
            output.status.code().unwrap_or(1)
        )
        .into());
    }
    if target == "kit"
        && (contains(&output.stderr, "--live-display") || contains(&output.stderr, "--mbps"))
    {
        return Err("synthetic kit advertises desktop commands".into());
    }
    if disabled && contains(&output.stderr, mode) {
        return Err(format!("{target} advertises unavailable commands").into());
    }
    Ok(())
}

fn preview(binary: &Path) -> Result<()> {
    let binary = binary.canonicalize()?;
    for (duration, stage) in [
        ("100", "stage=preview-requires-disk-stdin"),
        ("99", "usage:"),
        ("5001", "usage:"),
        ("0500", "usage:"),
    ] {
        let mut command = Command::new(&binary);
        command.args(["--show-reference-bgra60", BAD_ADAPTER, duration]);
        let output = capture(command, Input::Pipe(b""), PRE_DEVICE)?;
        if !outcome(&output, 2, stage) {
            return Err(format!(
                "unexpected early preview rejection: {duration}, {}",
                output.status.code().unwrap_or(1)
            )
            .into());
        }
        println!("preview duration={duration}: pre-device guard passed");
    }
    Ok(())
}

fn zero_fixture(bytes: usize) -> Vec<u8> {
    let mut data = b"SIOVID01".to_vec();
    data.resize(8 + bytes, 0);
    data
}

fn received(binary: &Path) -> Result<()> {
    let binary = binary.canonicalize()?;
    let short = zero_fixture(1926);
    let full = zero_fixture(23169);
    for mode in ["--show-received60", "--show-received-window60"] {
        println!("Checking {mode}");
        let cases = [
            (Input::Disk, 2, "received-requires-byte-pipe", PRE_DEVICE),
            (Input::Pipe(b"invalid!"), 4, "received-marker", PRE_DEVICE),
            (Input::Pipe(&short), 4, "received-truncated", PRE_DEVICE),
            (Input::Pipe(&full), 4, "fixture-index-sha256", PRE_DEVICE),
            (
                Input::Stalled,
                1,
                "received-timeout",
                Duration::from_secs(12),
            ),
        ];
        for (input, code, stage, timeout) in cases {
            let mut command = Command::new(&binary);
            command.args([mode, BAD_ADAPTER]);
            let output = capture(command, input, timeout)?;
            if !outcome(&output, code, &format!("stage={stage}")) {
                return Err(format!(
                    "unexpected setup result for {stage}: {}",
                    output.status.code().unwrap_or(1)
                )
                .into());
            }
            println!("setup guard {stage} passed");
        }
    }
    Ok(())
}

enum CheckCommand<'a> {
    Player(&'a Path, bool),
    Profiles(&'a Path),
    Preview(&'a Path),
    Received(&'a Path),
    Help,
}

fn parse_command(args: &[std::ffi::OsString]) -> Option<CheckCommand<'_>> {
    match args {
        [kind, path, flag] if kind == "player" && flag == "--desktop-1440" => {
            Some(CheckCommand::Player(Path::new(path), true))
        }
        [kind, path] => command_for_name(kind, Path::new(path)),
        [flag] if flag == "-h" || flag == "--help" => Some(CheckCommand::Help),
        _ => None,
    }
}

fn command_for_name<'a>(kind: &std::ffi::OsStr, path: &'a Path) -> Option<CheckCommand<'a>> {
    match kind.to_str() {
        Some("player") => Some(CheckCommand::Player(path, false)),
        Some("profiles") => Some(CheckCommand::Profiles(path)),
        Some("preview") => Some(CheckCommand::Preview(path)),
        Some("received") => Some(CheckCommand::Received(path)),
        _ => None,
    }
}

fn main() -> ExitCode {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let result = match parse_command(&args) {
        Some(CheckCommand::Player(path, desktop)) => player(path, desktop),
        Some(CheckCommand::Profiles(path)) => profiles(path),
        Some(CheckCommand::Preview(path)) => preview(path),
        Some(CheckCommand::Received(path)) => received(path),
        Some(CheckCommand::Help) => {
            println!("{USAGE}");
            return ExitCode::SUCCESS;
        }
        None => {
            eprintln!("{USAGE}");
            return ExitCode::from(2);
        }
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("decoder checks: {error}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cpu_receipts_require_exact_count_timestamps_and_lf() {
        let valid = "FRAME 0 2 3\nFRAME 1 4 0\nDONE 2\n";
        let outcomes = ["accepted", "hidden"];
        check_player_receipt("recover", valid.as_bytes(), &outcomes, true).unwrap();
        for invalid in [
            valid.replace("DONE 2", "DONE 3"),
            valid.replace("FRAME 1", "FRAME 0"),
            valid.replace("0 2 3", "0 2 1"),
            valid.replace("1 4 0", "1 4 5"),
            valid.replace("0 2 3", "0 02 3"),
            valid.replace('\n', "\r\n"),
            valid.trim_end().to_owned(),
        ] {
            assert!(check_player_receipt("recover", invalid.as_bytes(), &outcomes, true).is_err());
        }
        check_player_receipt("close", b"FRAME 0 2 2\n", &["accepted"], false).unwrap();
        assert!(
            check_player_receipt("close", b"FRAME 0 2 2\nDONE 1\n", &["accepted"], false).is_err()
        );
    }

    #[test]
    fn gpu_receipts_require_outcomes_and_exact_wait_and_slot_counts() {
        let valid = "GPU 0 1 2 accepted\nGPU 1 3 0 busy\nSTATS 16000 1 1 1 0 0\nDONE 2\n";
        let outcomes = ["accepted", "busy"];
        check_player_receipt("gpu-drop", valid.as_bytes(), &outcomes, true).unwrap();
        for (before, after) in [
            ("busy", "hidden"),
            (" 0 busy", " 3 busy"),
            ("16000 ", "0 "),
            (" 1 1 1 0 0", " 1 0 1 0 0"),
            (" 1 1 1 0 0", " 1 1 1 1 2"),
            (" 1 1 1 0 0", " 1 1 1 0 2"),
            (" 1 1 1 0 0", " 1 1 1 00 0"),
        ] {
            assert!(
                check_player_receipt(
                    "gpu-drop",
                    valid.replace(before, after).as_bytes(),
                    &outcomes,
                    true
                )
                .is_err()
            );
        }
    }
}
