use super::*;
use std::io::{Read, Write};
use std::net::TcpStream;

fn codecs() -> PathBuf {
    fixtures().join("codecs")
}

fn command(role: &str, dir: &Path, preset: &str, adapter: u8) -> Command {
    let binary = codecs().join(if role == "host" {
        "video-encode.exe"
    } else {
        "video-decode.exe"
    });
    let digest = ring::digest::digest(&ring::digest::SHA256, &fs::read(&binary).unwrap());
    let hash: String = digest.as_ref().iter().map(|b| format!("{b:02x}")).collect();
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_stream-io-live-test"));
    cmd.arg(role)
        .arg(adapter.to_string())
        .arg(preset)
        .arg(binary)
        .arg(hash)
        .arg("--approve-once")
        .arg(dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    cmd
}

fn start(host: &Path, preset: &str, adapter: u8) -> Host {
    let mut server = Host(command("host", host, preset, adapter).spawn().unwrap());
    let mut line = String::new();
    BufReader::new(server.0.stderr.as_mut().unwrap())
        .read_line(&mut line)
        .unwrap();
    assert_eq!(line.trim(), "listener open for 60 seconds");
    server
}

fn clear() {
    for file in ["encoded", "decoded"] {
        let path = codecs().join(file);
        if path.exists() {
            fs::remove_file(path).unwrap();
        }
    }
}

fn released() {
    for file in ["encoded", "decoded"] {
        let path = codecs().join(file);
        if path.exists() {
            fs::File::options()
                .write(true)
                .open(path)
                .unwrap()
                .try_lock()
                .unwrap();
        }
    }
}

fn complete(host: &Path, laptop: &Path, preset: &str, saved: bool, rate: u32) {
    let mut server = start(host, preset, 0);
    let mut client = command("laptop", laptop, if saved { "Saved" } else { preset }, 0);
    if !saved {
        client.arg("--save-working");
    }
    let output = client.output().unwrap();
    assert!(
        output.status.success(),
        "{:?}",
        String::from_utf8_lossy(&output.stderr)
    );
    let mut sent = String::new();
    server
        .0
        .stdout
        .take()
        .unwrap()
        .read_to_string(&mut sent)
        .unwrap();
    server.finish(true);
    let received = String::from_utf8(output.stdout).unwrap();
    for report in [&sent, &received] {
        assert!(report.contains("live_synthetic=complete"));
        assert!(report.contains(&format!("requested_bps={rate} ")));
        assert!(report.contains("hardware=unverified display=unverified latency=unverified"));
    }
    let raw = |s: &str| s.lines().take(6).collect::<Vec<_>>().join("\n");
    assert_eq!(raw(&sent), raw(&received));
    assert_eq!(received.matches("probe ").count(), 5);
    assert!(received.contains("frame 1 0 16 1000 1050 2000 2100 "));
    assert!(received.contains("frame 2 4 16 1004 1054 3000 - "));
    assert!(received.contains("pictures=2 local_software_paints=1"));
    assert!(received.contains(&format!("saved={} ", !saved)));
    released();
}

#[test]
#[ignore = "uses disposable approved loopback pair and codec stand-ins"]
fn exact_trial_preset_restore_and_no_save_on_failure() {
    use stream_io_native_session::{Preset, SavedPc};

    for (name, preset, rate) in [
        ("low", "Low Latency", 5_000_000),
        ("mid", "Balanced", 8_000_000),
        ("high", "High Quality", 12_000_000),
    ] {
        let (host, laptop) = pair(name);
        let pc = SavedPc::load(&laptop);
        let expected = preset.parse::<Preset>().unwrap();
        assert_eq!(pc.saved_playback(&laptop), None);
        complete(&host, &laptop, preset, false, rate);
        assert!(pc == SavedPc::load(&laptop));
        assert_eq!(pc.saved_playback(&laptop), Some(expected));
        let saved = laptop.join("live.quality");
        let before = fs::read(&saved).unwrap();
        assert_eq!(before.len(), 68);
        // Use the original approved profile and a fresh process on both sides.
        complete(&host, &laptop, preset, true, rate);
        let (_, different) = pair(&format!("other-{name}"));
        fs::copy(&saved, different.join("live.quality")).unwrap();
        assert_eq!(SavedPc::load(&different).saved_playback(&different), None);
        let stale = command("laptop", &different, "Saved", 0).output().unwrap();
        assert!(String::from_utf8_lossy(&stale.stderr).contains("Approval"));
        let server = start(&host, "Balanced", 0);
        let failure = command("laptop", &laptop, "Balanced", 4)
            .arg("--save-working")
            .output()
            .unwrap();
        assert!(!failure.status.success() && failure.stdout.is_empty());
        server.finish(false);
        assert_eq!(fs::read(&saved).unwrap(), before);
        assert_eq!(
            SavedPc::load(&laptop).saved_playback(&laptop),
            Some(expected)
        );
        fs::write(&saved, b"invalid").unwrap();
        assert_eq!(pc.saved_playback(&laptop), None);
        assert!(
            !command("laptop", &laptop, "Saved", 0)
                .status()
                .unwrap()
                .success()
        );
    }
}

#[test]
#[ignore = "uses disposable approved loopback pair and codec stand-ins"]
fn no_launch_for_wrong_pin_mode_quality_or_stale_preference() {
    clear();
    let (host, laptop) = pair("live-denied");
    let server = start(&host, "Low Latency", 0);
    assert!(
        !command("laptop", &laptop, "Balanced", 0)
            .status()
            .unwrap()
            .success()
    );
    server.finish(false);

    let (host, laptop) = pair("live-mode");
    let server = Host::start(&host);
    assert!(
        !command("laptop", &laptop, "Balanced", 0)
            .status()
            .unwrap()
            .success()
    );
    server.finish(false);

    let (host, laptop) = pair("live-pinned");
    let server = start(&host, "Balanced", 0);
    let alternate = profile("live-wrong-pin", "alternate-laptop", "host", 1);
    fs::copy(
        laptop.join("host-address.txt"),
        alternate.join("host-address.txt"),
    )
    .unwrap();
    approve(&alternate, Role::Laptop);
    assert!(
        !command("laptop", &alternate, "Balanced", 0)
            .status()
            .unwrap()
            .success()
    );
    server.finish(false);

    let mut drift = command("host", &host, "Balanced", 0);
    let mut args: Vec<_> = drift.get_args().map(|s| s.to_owned()).collect();
    let missing = Command::new(drift.get_program())
        .args(&args[..5])
        .output()
        .unwrap();
    assert_eq!(missing.status.code(), Some(2));
    args[4] = "0".repeat(64).into();
    let bad = Command::new(drift.get_program())
        .args(&args)
        .output()
        .unwrap();
    assert!(!bad.status.success() && !String::from_utf8_lossy(&bad.stderr).contains("listener"));
    assert!(!drift.arg("--save-working").status().unwrap().success());
    for name in ["Saved", "balanced", "auto"] {
        assert!(
            !command("laptop", &laptop, name, 0)
                .status()
                .unwrap()
                .success()
        );
    }
    assert!(!codecs().join("encoded").exists());
    assert!(!codecs().join("decoded").exists());
}

#[test]
#[ignore = "uses disposable approved loopback pair and codec stand-ins"]
fn reject_truncation_trailers_disagreement_failed_exit_and_stalls() {
    for case in [1, 2, 4, 5, 8, 9, 11, 3, 6] {
        let (host, laptop) = pair(&format!("live-error-{case}"));
        let start_time = Instant::now();
        let server = start(&host, "Balanced", case);
        let output = command("laptop", &laptop, "Balanced", case)
            .arg("--save-working")
            .output()
            .unwrap();
        assert!(!output.status.success() && output.stdout.is_empty());
        assert_eq!(output.status.code() == Some(5), matches!(case, 5 | 11));
        assert_eq!(
            String::from_utf8_lossy(&output.stderr).contains("ViewerClosed"),
            matches!(case, 5 | 11)
        );
        server.finish(false);
        assert!(start_time.elapsed() < Duration::from_secs(10));
        assert!(!laptop.join("live.quality").exists());
        released();
    }
}

#[test]
#[ignore = "uses disposable approved loopback pair and codec stand-ins"]
fn stop_during_stalled_tls_handshake() {
    fn stop(mut trial: Host) {
        let mut errors = trial.0.stderr.take().unwrap();
        let mut output = trial.0.stdout.take().unwrap();
        // Keep the peer open throughout. Stop must join the worker before
        // the two-second cleanup limit or five-second socket deadline.
        thread::sleep(Duration::from_millis(100));
        let start = Instant::now();
        trial.0.stdin.as_mut().unwrap().write_all(b"!").unwrap();
        trial.finish(false);
        let elapsed = start.elapsed();
        let mut message = String::new();
        errors.read_to_string(&mut message).unwrap();
        assert!(message.contains("Live test Cancelled."), "{message}");
        assert!(elapsed < Duration::from_millis(1500), "{elapsed:?}");
        println!("Stop during stalled TLS took {elapsed:?}");
        assert_eq!(output.read(&mut [0]).unwrap(), 0);
        assert!(!codecs().join("encoded").exists());
        assert!(!codecs().join("decoded").exists());
    }

    clear();
    let (host, _) = pair("live-stop-host");
    let endpoint = fs::read_to_string(host.join("host-address.txt"))
        .unwrap()
        .parse()
        .unwrap();
    let mut server = start(&host, "Balanced", 0);
    let stalled = TcpStream::connect_timeout(&endpoint, Duration::from_secs(2)).unwrap();
    let mut status = String::new();
    BufReader::new(server.0.stderr.as_mut().unwrap())
        .read_line(&mut status)
        .unwrap();
    assert_eq!(status.trim(), "connection received; authenticating");
    stop(server);
    drop(stalled);
    // The host may still own TIME_WAIT after sending the first FIN.
    assert!(TcpStream::connect_timeout(&endpoint, Duration::from_secs(1)).is_err());

    let (host, laptop) = pair("live-stop-laptop");
    let endpoint = fs::read_to_string(host.join("host-address.txt")).unwrap();
    let listener = TcpListener::bind(endpoint).unwrap();
    listener.set_nonblocking(true).unwrap();
    let client = Host(
        command("laptop", &laptop, "Balanced", 0)
            .arg("--save-working")
            .spawn()
            .unwrap(),
    );
    let until = Instant::now() + Duration::from_secs(3);
    let (mut stalled, _) = loop {
        match listener.accept() {
            Ok(pair) => break pair,
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                assert!(Instant::now() < until, "laptop did not connect");
                thread::sleep(Duration::from_millis(10));
            }
            Err(error) => panic!("accept failed: {error}"),
        }
    };
    drop(listener);
    stalled.set_nonblocking(false).unwrap();
    stalled
        .set_read_timeout(Some(Duration::from_secs(3)))
        .unwrap();
    // Observe the TLS ClientHello, then deliberately withhold the reply.
    let mut byte = [0];
    stalled.read_exact(&mut byte).unwrap();
    assert_eq!(byte, [22]);
    stop(client);
    assert!(!laptop.join("live.quality").exists());
    drop(stalled);
    complete(&host, &laptop, "Balanced", false, 8_000_000);
}

#[test]
#[ignore = "uses disposable approved loopback pair and codec stand-ins"]
fn interrupt_local_or_remote_work_and_revoke() {
    let (host, _) = pair("live-listen");
    let mut listener = start(&host, "Balanced", 0);
    listener.0.stdin.as_mut().unwrap().write_all(b"!").unwrap();
    listener.finish(false);
    for case in 0..4 {
        clear();
        let (host, laptop) = pair(&format!("live-interrupt-{case}"));
        let mut server = start(&host, "Balanced", 7);
        let mut client = Host(
            command("laptop", &laptop, "Balanced", 7)
                .arg("--save-working")
                .spawn()
                .unwrap(),
        );
        let start = Instant::now();
        while !codecs().join("encoded").exists() {
            assert!(start.elapsed() < Duration::from_secs(3));
            thread::sleep(Duration::from_millis(5));
        }
        match case {
            0 => server.0.stdin.as_mut().unwrap().write_all(b"!").unwrap(),
            1 => client.0.stdin.as_mut().unwrap().write_all(b"!").unwrap(),
            2 => assert_eq!(
                review(&host, Role::Host, |_| true).unwrap(),
                Change::Revoked
            ),
            _ => assert_eq!(
                review(&laptop, Role::Laptop, |_| true).unwrap(),
                Change::Revoked
            ),
        }
        client.finish(false);
        server.finish(false);
        assert!(!laptop.join("live.quality").exists());
        released();
    }
}

#[test]
#[ignore = "uses disposable approved loopback pair and codec stand-ins"]
fn full_tick_range_and_maximum_access_unit() {
    let (host, laptop) = pair("live-burst");
    let mut server = start(&host, "Balanced", 10);
    let output = command("laptop", &laptop, "Balanced", 10).output().unwrap();
    assert!(
        output.status.success(),
        "{:?}",
        String::from_utf8_lossy(&output.stderr)
    );
    let mut sent = String::new();
    server
        .0
        .stdout
        .take()
        .unwrap()
        .read_to_string(&mut sent)
        .unwrap();
    server.finish(true);
    let received = String::from_utf8(output.stdout).unwrap();
    assert_eq!(received.matches("probe ").count(), 903);
    assert_eq!(received.matches("frame ").count(), 900);
    assert!(received.contains("frame 1 0 1048576 "));
    assert!(received.contains("frame 900 899 16 "));
    assert!(received.contains("pictures=900 local_software_paints=900"));
    assert!(sent.contains("pictures=900"));
    released();
}
