//! Linux-only playback with mocked audio devices and compiled stand-in codecs.

use std::{
    fs,
    io::{self, BufRead, BufReader, Read},
    net::{Ipv4Addr, TcpListener},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

use crate::{
    fixture::{Fixture, compile_codecs, sha256},
    process::{Worker, cargo_test, checked, error, timeout},
};

const OUTPUT_BIN: &str = "stream-io-audio-output";
const GAMEPLAY_TEST: &str =
    "game::tests::live::simultaneous_video_audio_device_replacement_and_held_input";

fn project(session: &Path) -> PathBuf {
    session.join("../../prototypes/windows-audio/output")
}

pub fn paired(session: &Path, fixture: &Fixture, bundle: &Path) -> io::Result<()> {
    fixture.prepare_video(bundle, false)?;
    fixture.certificates(session)?;
    checked(
        cargo_test(&project(session), fixture.path())
            .args(["-j2", "--bin", OUTPUT_BIN, "trial::tests::continuity::"])
            .args(["--", "--ignored", "--test-threads=1"]),
        "paired output tests",
    )
}

fn test_binary(session: &Path, root: &Path) -> io::Result<PathBuf> {
    let built = cargo_test(&project(session), root)
        .args([
            "-j2",
            "--bin",
            OUTPUT_BIN,
            "--no-run",
            "--message-format=json",
        ])
        .stderr(Stdio::inherit())
        .output()?;
    if !built.status.success() {
        return Err(error("Audio output test binary failed to build."));
    }
    let mut executable = None;
    for line in built.stdout.lines() {
        let event: serde_json::Value = serde_json::from_slice(line?.as_bytes())?;
        let Some(path) = event["executable"].as_str() else {
            continue;
        };
        if executable.is_some() {
            return Err(error("Expected one output test executable."));
        }
        executable = Some(PathBuf::from(path));
    }
    executable.ok_or_else(|| error("Expected one output test executable."))
}

fn profiles(root: &Path) -> io::Result<()> {
    let reservation = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
    let host_address = reservation.local_addr()?.to_string();
    for (local, peer) in [("host", "laptop"), ("laptop", "host")] {
        let profile = root.join(local);
        fs::create_dir(&profile)?;
        let key = format!("{local}-key");
        for (source, target) in [
            ("root", "root"),
            (local, "identity"),
            (key.as_str(), "identity-key"),
            (peer, "peer"),
        ] {
            fs::copy(
                root.join(format!("{source}.der")),
                profile.join(format!("{target}.der")),
            )?;
        }
        fs::write(profile.join("host-address.txt"), &host_address)?;
        fs::write(
            profile.join("client-ip.txt"),
            Ipv4Addr::LOCALHOST.to_string(),
        )?;
    }
    Ok(())
}

fn run_roles(mut command: Command) -> io::Result<()> {
    let mut host = Worker::spawn(
        command
            .env("STREAM_IO_FIXTURE_ROLE", "host")
            .stderr(Stdio::piped()),
    )?;
    let events = host.0.stderr.take().expect("piped host stderr");
    let (ready, listener) = mpsc::sync_channel(1);
    thread::scope(|scope| {
        scope.spawn(move || {
            let mut events = BufReader::new(events);
            let mut line = Vec::new();
            let is_ready = events
                .by_ref()
                .take(1024)
                .read_until(b'\n', &mut line)
                .is_ok()
                && line.trim_ascii() == b"listener open for 60 seconds";
            let _ = ready.send(is_ready);
            let _ = io::copy(&mut events, &mut io::sink());
        });
        let result = (|| {
            if listener.recv_timeout(Duration::from_secs(10)) != Ok(true) {
                return Err(timeout("Gameplay test listener did not start."));
            }
            Worker::spawn(
                command
                    .env("STREAM_IO_FIXTURE_ROLE", "laptop")
                    .stderr(Stdio::inherit()),
            )?
            .finish(
                Instant::now() + Duration::from_secs(15),
                "laptop gameplay fixture",
            )?;
            host.finish(
                Instant::now() + Duration::from_secs(10),
                "host gameplay fixture",
            )
        })();
        // Reap the host before the stderr reader joins, including on failure.
        drop(host);
        result
    })
}

pub fn gameplay(session: &Path, fixture: &Fixture) -> io::Result<()> {
    let root = fixture.path();
    let executable = test_binary(session, root)?;
    fixture.certificates(session)?;
    let encoder = compile_codecs(session, root, "video-share.exe")?;
    let pin = sha256(&fs::read(encoder)?);
    let hint = sha256(&fs::read(root.join("laptop.der"))?)[..16].to_ascii_uppercase();
    profiles(root)?;
    let mut command = Command::new(executable);
    command
        .args(["--ignored", "--exact", "--nocapture", GAMEPLAY_TEST])
        .stdin(Stdio::null())
        .env("STREAM_IO_FIXTURE_ROOT", root)
        .env("STREAM_IO_FIXTURE_PIN", pin)
        .env("STREAM_IO_FIXTURE_HINT", hint)
        .env_remove("STREAM_IO_FIXTURE_SESSION");
    run_roles(command)
}
