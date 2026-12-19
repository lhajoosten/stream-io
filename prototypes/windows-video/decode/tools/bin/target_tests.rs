use std::collections::VecDeque;

use super::*;

fn payload() -> Vec<u8> {
    (0u8..=255).cycle().take(262_144).collect()
}

#[test]
#[ignore = "spawn only as the harmless child of native_stdin_and_timeout"]
fn mock_payload_reader() {
    let mut actual = Vec::new();
    io::stdin().read_to_end(&mut actual).unwrap();
    std::process::exit(if actual == payload() { 0 } else { 9 });
}

#[test]
#[ignore = "spawn only as the harmless child of native_stdin_and_timeout"]
fn mock_hanging_child() {
    std::thread::sleep(Duration::from_secs(30));
}

#[test]
fn native_stdin_and_timeout() {
    let this = std::env::current_exe().unwrap();
    let reader = [
        "--exact",
        "tests::mock_payload_reader",
        "--ignored",
        "--quiet",
    ];
    assert_eq!(
        run_native(&this, &reader, Some(&payload()), Duration::from_secs(10)).unwrap(),
        0
    );

    let sleeper = [
        "--exact",
        "tests::mock_hanging_child",
        "--ignored",
        "--quiet",
    ];
    let duration = Duration::from_millis(250);
    assert_eq!(
        run_native(&this, &sleeper, Some(&payload()), duration)
            .unwrap_err()
            .kind(),
        io::ErrorKind::TimedOut,
    );
    let mut child = Command::new(&this)
        .args(sleeper)
        .stdout(Stdio::null())
        .spawn()
        .unwrap();
    assert_eq!(
        wait(&mut child, duration).unwrap_err().kind(),
        io::ErrorKind::TimedOut
    );
    assert!(child.try_wait().unwrap().is_some());
}

#[test]
fn exact_pins_required_and_csv_precedes_h264() {
    let directory = tempfile::tempdir().unwrap();
    let data: [&[u8]; 2] = [b"a\r\n\x1a", b"\0\xff\xfe"];
    let digests = data.map(|chunk| format!("{:x}", Sha256::digest(chunk)));
    let pins: Vec<_> = FIXTURE
        .iter()
        .enumerate()
        .map(|(i, pin)| {
            std::fs::write(directory.path().join(pin.name), data[i]).unwrap();
            Pin {
                name: pin.name,
                length: data[i].len(),
                digest: &digests[i],
            }
        })
        .collect();
    assert!(
        read_pinned_bundle(directory.path(), &FIXTURE)
            .unwrap_err()
            .to_string()
            .contains("pinned length or SHA-256")
    );
    assert_eq!(
        read_pinned_bundle(directory.path(), &pins).unwrap(),
        data.concat()
    );
    std::fs::write(directory.path().join(FIXTURE[1].name), b"bad").unwrap();
    assert!(
        read_pinned_bundle(directory.path(), &pins)
            .unwrap_err()
            .to_string()
            .contains("pinned length or SHA-256")
    );
}

fn parse_args(args: &[&str]) -> Result<Config> {
    parse(args.iter().map(OsString::from))
}

#[test]
fn invalid_options_never_launch_decoder() {
    for index in ["-1", "+1", "4294967296", "٣", "12345678901"] {
        assert!(
            parse_args(&[
                "--decoder",
                "native.exe",
                "--adapter-index",
                index,
                "--fixture-dir",
                "."
            ])
            .is_err()
        );
    }
    let base = ["--decoder", "native.exe"];
    let list = ["--list-adapters"];
    let adapter = ["--adapter-index", "0"];
    let replay = ["--adapter-index", "0", "--fixture-dir", "."];
    for mode in ["--show-continuous60", "--show-window60"] {
        for option in [list.as_slice(), adapter.as_slice()] {
            assert!(parse_args(&[base.as_slice(), option, &[mode]].concat()).is_err());
        }
        assert!(
            parse_args(&[base.as_slice(), &replay, &[mode, "--show-final-ms", "200"]].concat())
                .is_err()
        );
    }
    for option in ["--show-window", "--show-continuous"] {
        assert!(parse_args(&[base.as_slice(), &replay, &[option]].concat()).is_err());
    }
    for duration in ["99", "0500", "5001", "٣٠٠"] {
        assert!(
            parse_args(&[base.as_slice(), &replay, &["--show-final-ms", duration]].concat())
                .is_err()
        );
    }
    assert!(
        parse_args(
            &[
                base.as_slice(),
                &replay,
                &["--show-window60", "--show-continuous60"]
            ]
            .concat()
        )
        .is_err()
    );
    assert!(parse_args(&[base.as_slice(), &list, &["--show-final-ms", "100"]].concat()).is_err());
    assert!(parse_args(&[base.as_slice(), &list, &["--fixture-dir", "."]].concat()).is_err());
}

#[test]
fn options_preserve_inline_values_and_reject_values_for_flags() {
    let config = parse_args(&[
        "--decoder=first.exe",
        "--decoder=second.exe",
        "--adapter-index=0002",
        "--fixture-dir=.",
        "--show-final-ms=100",
        "--show-final-ms=5000",
    ])
    .unwrap();
    assert_eq!(config.decoder, PathBuf::from("second.exe"));
    match config.action {
        Action::Replay {
            adapter,
            display: Some(Display::Final(duration)),
            ..
        } => {
            assert_eq!(adapter, "2");
            assert_eq!(duration, "5000");
        }
        _ => panic!("expected final preview"),
    }
    for flag in [
        "--list-adapters=",
        "--show-window60=",
        "--show-continuous60=1",
    ] {
        assert!(
            parse_args(&["--decoder=x.exe", flag])
                .unwrap_err()
                .to_string()
                .contains("unrecognized option")
        );
    }
    assert_eq!(
        parse_args(&["--decoder"]).unwrap_err().to_string(),
        "missing option value"
    );
}

#[test]
fn missing_pins_never_launch_decoder() {
    let folder = tempfile::tempdir().unwrap();
    let decoder = folder.path().join("mock.exe");
    File::create(&decoder).unwrap();
    for option in [
        None,
        Some("--show-continuous60"),
        Some("--show-window60"),
        Some("--show-final-ms=100"),
    ] {
        let mut args = vec![
            "--decoder",
            decoder.to_str().unwrap(),
            "--adapter-index",
            "0",
            "--fixture-dir",
            folder.path().to_str().unwrap(),
        ];
        args.extend(option);
        let result = target(
            parse_args(&args).unwrap(),
            |folder| read_pinned_bundle(folder, &FIXTURE),
            |_, _, _, _| panic!("unverified inputs must never start the decoder"),
            io::sink(),
        );
        assert!(matches!(result, Err(TargetError::Other(_))));
    }
}

type Call<'a> = (&'a [&'a str], Option<&'a [u8]>, Duration, i32);

fn check_sequence(args: &[&str], expected: &[Call<'_>]) {
    let directory = tempfile::tempdir().unwrap();
    let executable = directory.path().join("not a decoder.EXE");
    File::create(&executable).unwrap();
    let mut args = args.to_vec();
    args.extend(["--decoder", executable.to_str().unwrap()]);
    let mut calls = VecDeque::from(expected.to_vec());
    let mut output = Vec::new();
    let result = target(
        parse_args(&args).unwrap(),
        |folder| {
            assert_eq!(folder, Path::new("pins"));
            Ok(b"pinned pair".to_vec())
        },
        |path, args, data, timeout| {
            assert_eq!(path, executable.canonicalize().unwrap());
            let (expected_args, expected_data, expected_timeout, code) = calls.pop_front().unwrap();
            assert_eq!(
                (args, data, timeout),
                (expected_args, expected_data, expected_timeout)
            );
            Ok(code)
        },
        &mut output,
    );
    assert!(matches!(result, Ok(code) if code == expected.last().unwrap().3));
    assert!(calls.is_empty());
    assert_eq!(
        output,
        if args.contains(&"--list-adapters") {
            b"".as_slice()
        } else {
            b"fixture=verified profile=1080p60 bytes=23169\n".as_slice()
        }
    );
}

#[test]
fn list_probe_replay_and_short_circuit() {
    check_sequence(
        &["--list-adapters"],
        &[(&["--list-adapters"], None, DEADLINE, 0)],
    );
    let args = ["--adapter-index", "0002", "--fixture-dir", "pins"];
    check_sequence(&args, &[(&["--probe", "2"], None, DEADLINE, 3)]);
    check_sequence(
        &args,
        &[
            (&["--probe", "2"], None, DEADLINE, 0),
            (&["--pre-eos60", "2"], Some(b"pinned pair"), DEADLINE, 4),
        ],
    );
}

#[test]
fn continuous_and_player_require_probe_and_pins() {
    for mode in ["--show-continuous60", "--show-window60"] {
        let options = ["--adapter-index", "0", "--fixture-dir", "pins", mode];
        check_sequence(&options, &[(&["--probe", "0"], None, DEADLINE, 3)]);
        check_sequence(
            &options,
            &[
                (&["--probe", "0"], None, DEADLINE, 0),
                (&[mode, "0"], Some(b"pinned pair"), CONTINUOUS_DEADLINE, 4),
            ],
        );
    }
}

#[test]
fn final_preview_uses_one_pinned_watchdog_child() {
    check_sequence(
        &[
            "--adapter-index",
            "2",
            "--fixture-dir",
            "pins",
            "--show-final-ms",
            "5000",
        ],
        &[(
            &["--show-reference-bgra60", "2", "5000"],
            Some(b"pinned pair"),
            PREVIEW_DEADLINE,
            0,
        )],
    );
}
