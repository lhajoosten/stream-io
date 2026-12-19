use super::{
    Trial,
    diagnostics::{Decoder, Receipt, Receiver},
    report::Reason,
    supervisor,
};
use std::{
    env,
    ffi::OsString,
    fs,
    io::{self, BufRead, Read, Write},
    process::{self, Command},
    time::Duration,
};

const STATS: &str = "continuous_summary elapsed_100ns=100000000 submitted=600 unsubmitted=0 \
    verified=600 pre_eos_verified=598 drain_verified=2 distinct_gdi_blits=600 \
    pre_eos_blits=598 drain_blits=2 pending=0 peak_pending=4 drops=0 late_inputs=0 \
    missed_blit_deadlines=0 cadence_outliers=29 stalls=0 max_gap_100ns=180000 \
    since_last_blit_100ns=500";
const TIMING: &str = "received_timing=within_limits";
const FIXED: &str = "status=received_complete frames=600";
const WINDOWED: &str = "status=received_window_complete frames=600";
const PLACE: &str = "player_mode=windowed x=-1400 y=200 width=1120 height=700";
const TOGGLE: &str = "player_mode=fullscreen x=-1920 y=0 width=1920 height=1080";
const CHILD: &str = "STREAM_IO_DISPOSABLE_CHILD";
const READY: &str = "fixture receiver ready";

fn fake(role: &str) -> Command {
    let mut cmd = Command::new(env::current_exe().unwrap());
    cmd.args([
        "--exact",
        "launcher::tests::disposable_child",
        "--nocapture",
        "--quiet",
    ])
    .env(CHILD, role);
    cmd
}

fn trial(receiver: &str, decoder: &str) -> Trial {
    Trial {
        receiver: fake(if receiver == "hang" {
            "ready-hang"
        } else {
            receiver
        }),
        decoder: fake(if decoder == "early" {
            "early-decoder"
        } else {
            decoder
        }),
        windowed: decoder == "window",
    }
}

fn fake_decoder(role: &str, bytes: &[u8]) {
    // Fill diagnostics before reading the media pipe. The libtest
    // prelude precedes the fake media bytes and our first newline.
    println!();
    let private = b"private-adapter\x80".repeat(40);
    for _ in 0..1024 {
        io::stderr().write_all(&private).unwrap();
        io::stdout().write_all(&private).unwrap();
        print!("\r\n");
    }
    let mut input = Vec::new();
    io::stdin().read_to_end(&mut input).unwrap();
    assert!(input.ends_with(bytes));
    let slower = STATS.replace("outliers=29", "outliers=30");
    match role {
        "decoder" => println!("{TIMING}\n{STATS}\n{FIXED}"),
        "window" => {
            println!("{PLACE}\n{TOGGLE}\nreceived_timing=outside_limits\n{slower}\n{WINDOWED}")
        }
        "contradiction" => println!("{TIMING}\n{slower}\n{FIXED}"),
        _ => println!(
            "{}",
            STATS
                .replace("gdi_blits=600", "gdi_blits=599")
                .replace("drain_blits=2", "drain_blits=1")
                .replace("drops=0", "drops=1")
        ),
    }
}

fn delayed_child(role: &str, hang: impl Fn()) {
    match role {
        "eof" => {
            // The test runner writes a prelude to stdout. Wait for actual
            // pipe EOF and reject the missing media header like the player.
            let mut input = Vec::new();
            io::stdin().read_to_end(&mut input).unwrap();
            assert!(!input.windows(8).any(|bytes| bytes == b"SIOVID01"));
            process::exit(4);
        }
        "early" | "early-decoder" => (),
        "unready" | "hang" => hang(),
        "ready-hang" => {
            println!("{READY}");
            hang();
        }
        "flood" => {
            println!();
            for _ in 0..4097 {
                println!("{}", "x".repeat(1023));
            }
            hang();
        }
        "long" => {
            println!("\n{}", "x".repeat(4096));
            hang();
        }
        _ => process::exit(7),
    }
}

fn wait_for_receiver(role: &str) {
    if matches!(
        role,
        "early-decoder" | "failure" | "late-failure" | "truncated" | "long" | "flood"
    ) {
        // The receiver's libtest prelude writes to the media pipe before its
        // fixture starts. Wait until it has finished writing that prelude.
        let mut input = io::stdin().lock();
        let mut line = String::new();
        loop {
            line.clear();
            assert_ne!(input.read_line(&mut line).unwrap(), 0);
            if line.trim_end() == READY {
                break;
            }
        }
    }
}

// Run this test in fresh subprocesses with real OS handles. process::exit
// keeps libtest's trailing report out of the media and diagnostic streams.
#[test]
fn disposable_child() {
    let Ok(role) = env::var(CHILD) else { return };
    let bytes = (0..=255u8).cycle().take(524_288).collect::<Vec<_>>();
    let hang = || std::thread::sleep(Duration::from_secs(30));
    wait_for_receiver(&role);
    match role.as_str() {
        "receiver" => {
            assert_eq!(io::stdin().read(&mut [0]).unwrap(), 0);
            eprintln!("setup test connected");
            io::stdout().write_all(&bytes).unwrap();
            io::stdout().flush().unwrap();
            eprintln!("setup test received 600 pictures");
        }
        "decoder" | "window" | "contradiction" | "partial" => {
            fake_decoder(&role, &bytes);
        }
        "late-failure" => {
            println!("\n{TIMING}\n{STATS}\n{FIXED}");
            process::exit(4);
        }
        "truncated" => print!("\n{TIMING}\n{STATS}\n{FIXED}"),
        "failure" => process::exit(4),
        "decline" => {
            eprintln!("setup test failed or declined");
            process::exit(1);
        }
        _ => delayed_child(&role, hang),
    }
    process::exit(0);
}

#[test]
fn binary_backpressure_receipts_and_privacy() {
    for mode in ["decoder", "window", "decoder", "contradiction", "partial"] {
        let report = run(trial("receiver", mode), Duration::from_secs(10), || false);
        let text = report.text();
        assert!(!text.contains("private") && !text.contains("x=-"));
        assert!(text.contains(
            "hardware_decode=unverified host_encoding=unverified physical_display=unverified"
        ));
        match mode {
            "contradiction" => {
                assert_eq!(report.reason, Reason::Invalid);
                assert!(text.contains("Distinct GDI blits/s unknown"));
                assert!(text.contains("received_timing=unknown"));
            }
            "partial" => {
                assert_eq!(report.reason, Reason::Missing);
                assert!(text.contains("Playback incomplete"));
                assert!(text.contains("native_decoded=600 distinct_gdi_blits=599 drops=1"));
            }
            _ => {
                assert_eq!(report.reason.code(), 0, "{text}");
                assert!(text.contains("connection=authenticated received=600"));
                assert!(text.contains("native_decoded=600 distinct_gdi_blits=600 drops=0"));
                assert!(text.contains("60.0000 distinct GDI blits/s over 10 s"));
                if mode == "window" {
                    assert!(text.contains("requested_view=windowed"));
                    assert!(text.contains("received_timing=outside_limits"));
                    assert!(text.contains("timing failure"));
                } else {
                    assert!(text.contains("requested_view=fixed"));
                    assert!(text.contains(TIMING));
                }
            }
        }
    }
}

#[test]
fn premature_exit_and_bad_diagnostics_stop_the_peer() {
    for (receiver, decoder, reason) in [
        ("hang", "early", Reason::Missing),
        ("early", "hang", Reason::Missing),
        ("hang", "failure", Reason::Decoder),
        ("hang", "late-failure", Reason::Decoder),
        ("hang", "truncated", Reason::Invalid),
        ("decline", "hang", Reason::Receiver),
        ("hang", "long", Reason::Invalid),
        ("hang", "flood", Reason::Invalid),
    ] {
        let report = run(trial(receiver, decoder), Duration::from_secs(10), || false);
        assert_eq!(report.reason, reason, "{receiver} {decoder}");
        if reason == Reason::Decoder {
            assert!(report.text().contains("Cause unverified"));
            assert!(!report.text().contains("adapter"));
        }
        assert!(report.text().contains("received_timing=unknown"));
        assert_eq!(report.reason.code(), 1);
    }
}

#[test]
fn early_decoder_waits_for_receiver_fixture_readiness() {
    let report = run(
        trial("unready", "early"),
        Duration::from_millis(250),
        || false,
    );
    assert_eq!(report.reason, Reason::Timeout);
    assert!(report.text().contains("received_timing=unknown"));
}

#[test]
fn launch_error_timeout_and_cancellation_during_both_starts() {
    let mut missing = trial("hang", "hang");
    missing.receiver = Command::new(env::current_exe().unwrap().join("private-missing"));
    let report = run(missing, Duration::from_secs(10), || false);
    assert_eq!(report.reason, Reason::Launch);
    assert!(!report.text().contains("private"));
    let report = run(
        trial("receiver", "hang"),
        Duration::from_millis(250),
        || false,
    );
    assert_eq!(report.reason.code(), 124);
    for after in 0..=2 {
        let mut checks = 0;
        let report = run(trial("hang", "hang"), Duration::from_secs(10), || {
            checks += 1;
            checks > after
        });
        assert_eq!(report.reason.code(), 130);
        assert!(!report.text().contains("synthetic_setup=complete"));
    }
}

#[test]
fn reject_mixed_out_of_order_or_repeated_markers() {
    for (windowed, lines) in [
        (true, vec![TIMING]),
        (true, vec![TOGGLE]),
        (true, vec![PLACE, TIMING, TOGGLE]),
        (true, vec![PLACE, TIMING, STATS, FIXED]),
        (false, vec![PLACE]),
        (false, vec![TIMING, STATS, WINDOWED]),
        (false, vec!["window_timing=within_limits"]),
        (false, vec![TIMING, STATS, FIXED, FIXED]),
        (false, vec![STATS, TIMING]),
        (false, vec![TIMING, TIMING]),
        (false, vec![TIMING, FIXED]),
        (false, vec![STATS, FIXED]),
    ] {
        let mut player = Decoder::new(windowed);
        assert!(
            lines
                .iter()
                .any(|line| player.line(line.as_bytes()).is_none())
        );
    }
    let mut receiver = Receiver::default();
    assert!(receiver.line(b"setup test received 600 pictures").is_none());
    receiver.line(b"setup test connected").unwrap();
    assert!(receiver.line(b"setup test connected").is_none());
    receiver.line(b"setup test failed or declined").unwrap();
    assert!(receiver.line(b"setup test received 600 pictures").is_none());
}

#[test]
fn reject_contradictory_summary_even_with_complete_status() {
    for (old, bad) in [
        ("peak_pending=4", "peak_pending=1"),
        ("peak_pending=4", "peak_pending=8"),
        ("peak_pending=4", "peak_pending=61"),
        ("elapsed_100ns=100000000", "elapsed_100ns=1200000001"),
        (
            "elapsed_100ns=100000000",
            "elapsed_100ns=18446744073709551615",
        ),
        (
            "since_last_blit_100ns=500",
            "since_last_blit_100ns=100000001",
        ),
        ("since_last_blit_100ns=500", "since_last_blit_100ns=9000000"),
        ("max_gap_100ns=180000", "max_gap_100ns=0"),
        ("max_gap_100ns=180000", "max_gap_100ns=1000001"),
        ("late_inputs=0", "late_inputs=1"),
        ("stalls=0", "stalls=1"),
        ("missed_blit_deadlines=0", "missed_blit_deadlines=1"),
        ("outliers=29", "outliers=30"),
        ("pre_eos_verified=598", "pre_eos_verified=599"),
        ("drops=0", "drops=1"),
        ("submitted=600", "submitted=-1"),
        ("verified=600", "verified=600 extra=42"),
    ] {
        let mut player = Decoder::default();
        player.line(TIMING.as_bytes()).unwrap();
        assert!(
            player.line(STATS.replace(old, bad).as_bytes()).is_none(),
            "{bad}"
        );
    }
}

#[test]
fn checked_arguments_are_fixed_and_literal() {
    let root = env::temp_dir().join(format!("private setup & {}", process::id()));
    fs::create_dir(&root).unwrap();
    let receiver = "stream-io-setup-test.exe";
    let decoder = "video-decode.exe";
    for name in [receiver, decoder, "synthetic-60.csv", "synthetic-60.h264"] {
        fs::write(root.join(name), []).unwrap();
    }
    let args: Vec<OsString> = vec![
        "--laptop".into(),
        root.join(receiver).into(),
        "--decoder".into(),
        root.join(decoder).into(),
        "--fixture-dir".into(),
        root.clone().into(),
        "--adapter-index".into(),
        "0001".into(),
    ];
    let parse = |args: Vec<OsString>| Trial::parse(args.into_iter());
    for windowed in [false, true] {
        let mut current = args.clone();
        if windowed {
            current.push("--windowed".into());
        }
        let trial = parse(current).unwrap();
        assert_eq!(
            trial.receiver.get_program(),
            root.join(receiver).canonicalize().unwrap()
        );
        assert_eq!(
            trial.decoder.get_program(),
            root.join(decoder).canonicalize().unwrap()
        );
        let mode = if windowed {
            "--show-received-window60"
        } else {
            "--show-received60"
        };
        assert!(trial.decoder.get_args().eq([mode, "1"]));
        assert!(trial.receiver.get_args().eq([
            OsString::from("laptop"),
            root.canonicalize().unwrap().into()
        ]));
    }
    for (i, value) in [
        (0, "--unknown"),
        (1, receiver),
        (7, "-1"),
        (7, "+2"),
        (7, "２"),
        (7, "4294967296"),
        (7, "0;private"),
    ] {
        let mut invalid = args.clone();
        invalid[i] = value.into();
        assert!(parse(invalid).is_none());
    }
    let mut swapped = args.clone();
    swapped.swap(1, 3);
    assert!(parse(swapped).is_none());
    fs::remove_dir_all(&root).unwrap();
    assert!(parse(args).is_none());
}

#[test]
fn incomplete_paint_deadlines_and_unfinished_tail() {
    // At one paint, only the time up to that paint can miss its deadline.
    let first = "continuous_summary elapsed_100ns=2500000 submitted=1 unsubmitted=599 \
        verified=1 pre_eos_verified=1 drain_verified=0 distinct_gdi_blits=1 \
        pre_eos_blits=1 drain_blits=0 pending=0 peak_pending=1 drops=0 late_inputs=0 \
        missed_blit_deadlines=0 cadence_outliers=0 stalls=1 max_gap_100ns=1500000 \
        since_last_blit_100ns=1500000";
    let valid = |line: &str| Decoder::default().line(line.as_bytes()).is_some();
    assert!(valid(first));
    assert!(!valid(&first.replace("stalls=1", "stalls=0")));
    assert!(!valid(
        &first.replace("max_gap_100ns=1500000", "max_gap_100ns=1400000")
    ));
    let missed = first.replace("deadlines=0", "deadlines=1");
    assert!(!valid(&missed));
    assert!(valid(
        &missed
            .replace("2500000", "2500001")
            .replace("stalls=1", "stalls=2")
    ));
}

fn run(trial: Trial, limit: Duration, cancelled: impl FnMut() -> bool) -> super::Report {
    supervisor::run(trial, limit, cancelled, |_| {})
}

#[test]
fn window_receives_only_validated_progress_and_summary() {
    use super::window::result;
    use std::sync::mpsc;
    for (mode, expected) in [
        (
            "decoder",
            (
                "complete",
                Some((
                    false,
                    true,
                    true,
                    Some((600, 600, 0, 0, 100000000, Some(true))),
                )),
            ),
        ),
        (
            "window",
            (
                "complete",
                Some((
                    true,
                    true,
                    true,
                    Some((600, 600, 0, 0, 100000000, Some(false))),
                )),
            ),
        ),
        (
            "partial",
            (
                "missing",
                Some((false, true, true, Some((600, 599, 1, 0, 100000000, None)))),
            ),
        ),
        ("contradiction", ("invalid", None)),
    ] {
        let (send, receive) = mpsc::channel();
        let report = supervisor::run(
            trial("receiver", mode),
            Duration::from_secs(10),
            || false,
            move |r| {
                send.send((r.connected, r.received)).unwrap();
            },
        );
        assert_eq!(result(report), expected, "{mode}");
        assert_eq!(
            receive.into_iter().collect::<Vec<_>>(),
            [(true, false), (true, true)]
        );
    }
}

#[test]
fn declined_receiver_and_decoder_eof_report_the_same_failure_across_repeats() {
    for _ in 0..5 {
        let report = run(trial("decline", "eof"), Duration::from_secs(10), || false);
        assert_eq!(report.reason, Reason::Receiver);
        assert_eq!(report.reason.code(), 1);
        assert_eq!(
            super::window::result(report),
            ("receiver", Some((false, false, false, None)))
        );
    }
}
