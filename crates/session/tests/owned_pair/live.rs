use super::*;

#[path = "share.rs"]
mod share;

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
        assert!(!report.contains("gpu_miss_"));
        assert!(report.contains(&format!("requested_bps={rate} ")));
        assert!(report.contains("hardware=unverified display=unverified latency=unverified"));
    }
    let raw = |s: &str| s.lines().take(6).collect::<Vec<_>>().join("\n");
    assert_eq!(raw(&sent), raw(&received));
    assert_eq!(received.matches("probe ").count(), 5);
    assert!(received.contains("frame 1 0 16 1000 1050 2000 2100 "));
    assert!(received.contains("frame 2 4 16 1004 1054 3000 - "));
    assert!(received.contains("pictures=2 local_software_paints=1"));
    assert!(received.contains("presenter=gdi marker=software_paint scanout=unverified"));
    assert!(!received.contains("dxgi"));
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
fn d3d11_is_explicit_local_only_and_never_saved_or_inferred_from_the_peer() {
    clear();
    let (host, laptop) = pair("live-d3d11");
    let mut forbidden = local_trial(Role::Host, &host, Some(Preset::Balanced));
    forbidden.presenter = Presenter::D3d11;
    assert_eq!(
        forbidden.run(|| false).unwrap_err(),
        Failure::At(Stage::Approval)
    );
    for (role, dir, flags) in [
        ("host", &host, &["--d3d11"][..]),
        ("laptop", &laptop, &["--d3d11", "--d3d11"]),
        ("laptop", &laptop, &["--d3d11", "--other"]),
    ] {
        let out = command(role, dir, "Balanced", 27)
            .args(flags)
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(2));
    }
    let mut wrong_pin = trial(&laptop, Some(Preset::Balanced));
    wrong_pin.presenter = Presenter::D3d11;
    wrong_pin.expected_sha256 = [0; 32];
    assert_eq!(
        wrong_pin.run(|| false).unwrap_err(),
        Failure::At(Stage::Setup)
    );
    let server = start(&host, "Low Latency", 0);
    let rejected = command("laptop", &laptop, "Balanced", 27)
        .arg("--d3d11")
        .output()
        .unwrap();
    assert!(!rejected.status.success());
    server.finish(false);
    assert!(!codecs().join("encoded").exists());
    assert!(!codecs().join("decoded").exists());

    let mut server = start(&host, "Balanced", 0);
    let output = command("laptop", &laptop, "Balanced", 27)
        .args(["--d3d11", "--save-working"])
        .output()
        .unwrap();
    assert!(output.status.success());
    let mut sent = String::new();
    server
        .0
        .stdout
        .take()
        .unwrap()
        .read_to_string(&mut sent)
        .unwrap();
    server.finish(true);
    assert!(!sent.contains("presenter=") && !sent.contains("dxgi"));
    assert!(!sent.contains("gpu_miss_"));
    let report = String::from_utf8(output.stdout).unwrap();
    assert!(report.contains("presenter=d3d11 marker=dxgi_accept scanout=unverified"));
    assert!(report.contains("decoded_pictures=2 withheld_dxgi_accepts=1"));
    assert!(report.contains("gpu_miss_readiness=1 gpu_miss_busy=0 gpu_miss_occluded=0 gpu_miss_hidden=0 gpu_miss_superseded=0 gpu_miss_other=0"));
    assert!(report.contains("pictures=2 local_dxgi_accepts=1"));
    assert!(
        report.contains("saved=true hardware=unverified display=unverified latency=unverified")
    );
    assert!(!report.contains("paint"));
    released();
    // Saving a successful GPU request restores the quality only.
    complete(&host, &laptop, "Balanced", true, 8_000_000);
}

#[test]
#[ignore = "uses disposable approved loopback pair and codec stand-ins"]
fn only_confirmed_gpu_errors_get_gpu_diagnostics_and_neither_saves_nor_falls_back() {
    let (host, laptop) = pair("live-d3d11-failures");
    for (case, expected) in [
        (28, 6),
        (29, 7),
        (30, 1),
        (31, 1),
        (32, 5),
        (33, 1),
        (34, 1),
        (35, 1),
        (36, 1),
        (37, 1),
    ] {
        let server = start(&host, "Balanced", 0);
        let mut client = command("laptop", &laptop, "Balanced", case);
        client.arg("--save-working");
        if case != 30 {
            client.arg("--d3d11");
        }
        let output = client.output().unwrap();
        let error = String::from_utf8_lossy(&output.stderr);
        assert_eq!(output.status.code(), Some(expected), "case {case}: {error}");
        assert_eq!(error.contains("D3d11Unavailable"), expected == 6);
        assert_eq!(error.contains("D3d11DeviceLost"), expected == 7);
        assert_eq!(error.contains("GDI reference"), matches!(expected, 6 | 7));
        assert!(output.stdout.is_empty());
        server.finish(false);
        assert!(!laptop.join("live.quality").exists());
        released();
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
        if case == 6 {
            let error = String::from_utf8_lossy(&output.stderr);
            assert!(
                error.contains("step=decoder_drain last=decoder_write limit=inactivity"),
                "{error}"
            );
        }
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
    let probes = |text: &str| {
        text.lines()
            .filter(|s| s.starts_with("probe "))
            .collect::<Vec<_>>()
            .join("\n")
    };
    assert_eq!(probes(&sent), probes(&received));
    assert_eq!(received.matches("probe ").count(), 903);
    assert_eq!(received.matches("frame ").count(), 900);
    assert!(received.contains("frame 1 0 1048576 "));
    assert!(received.contains("frame 900 899 16 "));
    assert!(received.contains("pictures=900 local_software_paints=900"));
    assert!(sent.contains("pictures=900"));
    released();
}

#[test]
#[ignore = "uses disposable approved loopback pair and codec stand-ins"]
fn obsolete_trial_opening_is_rejected_before_encoder_launch() {
    clear();
    let (host, laptop) = pair("live-obsolete");
    let server = start(&host, "Balanced", 0);
    let mut tls = host::paused_client(&laptop);
    let mut opening = [0; 20];
    opening[..4].copy_from_slice(b"L008");
    tls.write_all(&opening).unwrap();
    tls.flush().unwrap();
    server.finish(false);
    assert!(!codecs().join("encoded").exists());
}

fn synthetic_peer(laptop: &Path) -> (impl Read + Write, [u8; 52]) {
    let mut tls = host::paused_client(laptop);
    let mut request = [0; 52];
    request[..4].copy_from_slice(b"L208");
    tls.write_all(&request[..20]).unwrap();
    tls.flush().unwrap();
    let mut ready = [0; 20];
    tls.read_exact(&mut ready).unwrap();
    assert_eq!(&ready[..4], b"ACK!");
    let mut pre = [0; 52];
    tls.read_exact(&mut pre).unwrap();
    assert_eq!(&pre[..4], b"PRE1");
    request[..4].copy_from_slice(b"RCV1");
    request[28..36].copy_from_slice(&1_000_000u64.to_be_bytes());
    tls.write_all(&request).unwrap();
    tls.flush().unwrap();
    (tls, request)
}

fn read_picture(tls: &mut impl Read, n: u64) -> u64 {
    let mut data = [0; 52 + 48];
    tls.read_exact(&mut data).unwrap();
    assert_eq!(&data[..4], b"FRM2");
    assert_eq!(&data[20..28], &n.to_be_bytes());
    assert_eq!(&data[52..56], b"SIO1");
    u64::from_be_bytes(data[36..44].try_into().unwrap())
}

#[test]
#[ignore = "uses disposable approved loopback pair and codec stand-ins"]
fn second_picture_arrives_before_first_ack_but_cannot_be_acked_first() {
    let (host, laptop) = pair("live-delayed-ack");
    let mut server = start(&host, "Balanced", 0);
    let (mut tls, mut request) = synthetic_peer(&laptop);
    // Withhold picture ACKs. A stop-and-wait sender would block here.
    for n in [1u64, 2] {
        read_picture(&mut tls, n);
    }
    request[20..28].copy_from_slice(&2u64.to_be_bytes());
    tls.write_all(&request).unwrap();
    tls.flush().unwrap();
    let mut errors = server.0.stderr.take().unwrap();
    server.finish(false);
    let mut message = String::new();
    errors.read_to_string(&mut message).unwrap();
    assert!(
        message.contains("step=ack last=send limit=none"),
        "{message}"
    );
    released();
}

#[test]
#[ignore = "uses disposable approved loopback pair and codec stand-ins"]
fn fragmented_ack_keeps_window_open_and_buffered_reply_is_not_lost() {
    let (host, laptop) = pair("live-partial-ack");
    let server = start(&host, "Balanced", 7);
    let (mut tls, mut ack) = synthetic_peer(&laptop);
    read_picture(&mut tls, 1);
    ack[20..28].copy_from_slice(&1u64.to_be_bytes());
    tls.write_all(&ack[..51]).unwrap();
    tls.flush().unwrap();
    // Neither a partial reply nor a delayed second picture closes the
    // two-picture window. Deliver the missing byte and next ACK together.
    let second = read_picture(&mut tls, 2);
    ack[20..28].copy_from_slice(&2u64.to_be_bytes());
    tls.write_all(&[&ack[51..], &ack].concat()).unwrap();
    tls.flush().unwrap();
    let mut end = [0; 52 + 8 + 8];
    tls.read_exact(&mut end).unwrap();
    assert_eq!(&end[..4], b"FRM2");
    assert_eq!(&end[52..60], b"END1\0\0\0\x02");
    let sent = u64::from_be_bytes(end[36..44].try_into().unwrap());
    let first_ack = u64::from_be_bytes(end[44..52].try_into().unwrap());
    let last_ack = u64::from_be_bytes(end[60..].try_into().unwrap());
    assert!(second <= first_ack && first_ack <= last_ack && last_ack <= sent);
    drop(tls); // stop before acknowledging END
    server.finish(false);
    released();
}

#[test]
#[ignore = "uses disposable approved loopback pair and codec stand-ins"]
fn bad_ack_releases_a_blocked_encoder_before_the_inactivity_limit() {
    let (host, laptop) = pair("live-early-bad-ack");
    let mut server = start(&host, "Balanced", 3);
    let (mut tls, mut ack) = synthetic_peer(&laptop);
    read_picture(&mut tls, 1);
    ack[20..28].copy_from_slice(&2u64.to_be_bytes());
    tls.write_all(&ack).unwrap();
    tls.flush().unwrap();
    let mut errors = server.0.stderr.take().unwrap();
    server.finish(false); // bounded at four seconds vs five seconds idle
    let mut message = String::new();
    errors.read_to_string(&mut message).unwrap();
    assert!(message.contains("limit=none"), "{message}");
    released();
}

#[test]
#[ignore = "uses disposable approved loopback pair and codec stand-ins"]
fn prompt_acks_precede_delayed_encoder_output_and_exit() {
    let (host, laptop) = pair("live-prompt-ack");
    let mut server = start(&host, "Balanced", 38);
    let output = command("laptop", &laptop, "Balanced", 38).output().unwrap();
    assert!(output.status.success());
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
    assert!(sent.lines().take(6).eq(received.lines().take(6)));
    let hz: u64 = sent
        .split_whitespace()
        .next()
        .unwrap()
        .strip_prefix("host_hz=")
        .unwrap()
        .parse()
        .unwrap();
    let probes: Vec<_> = sent
        .lines()
        .filter(|s| s.starts_with("probe "))
        .map(|line| {
            let mut fields = line.split_whitespace().skip(2);
            let h1 = fields.next().unwrap().parse::<u64>().unwrap();
            let h4 = fields.nth(2).unwrap().parse::<u64>().unwrap();
            (h1, h4)
        })
        .collect();
    assert_eq!(probes.len(), 5);
    // Both 650 ms holds are outside the picture exchange. Check on the
    // host's own clock with generous scheduling slack on shared runners.
    for i in [1, 2] {
        let (h1, h4) = probes[i];
        let next = probes[i + 1].0;
        println!(
            "picture {i} exchange {} us, next send {} us after start",
            (h4 - h1) * 1_000_000 / hz,
            (next - h1) * 1_000_000 / hz
        );
        assert!(h4 + hz / 4 < next);
    }
    released();
}

#[test]
#[ignore = "uses disposable approved loopback pair and codec stand-ins"]
fn one_picture_drains_the_pending_ack_before_end() {
    let (host, laptop) = pair("live-single");
    let mut server = start(&host, "Balanced", 22);
    let output = command("laptop", &laptop, "Balanced", 22).output().unwrap();
    assert!(output.status.success());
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
    assert_eq!(received.matches("probe ").count(), 4);
    assert!(received.contains("pictures=1 local_software_paints=1"));
    assert!(sent.lines().take(5).eq(received.lines().take(5)));
    released();
}

#[test]
#[ignore = "uses disposable approved loopback pair and codec stand-ins"]
fn slow_decoder_bounds_unreported_pictures_and_drains_a_full_window() {
    let (host, laptop) = pair("live-slow-decoder");
    let mut server = start(&host, "Balanced", 24);
    let start_time = Instant::now();
    let output = command("laptop", &laptop, "Balanced", 24).output().unwrap();
    assert!(
        output.status.success(),
        "{}",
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
    assert!(received.contains("pictures=80 local_software_paints=80"));
    assert!(received.contains("frame 80 158 16 "));
    assert!(sent.contains("pictures=80"));
    assert!(start_time.elapsed() > Duration::from_secs(5));
    println!(
        "80 tiny pictures, peak 16 unreported, final 16 at END, elapsed {:?}",
        start_time.elapsed()
    );
    released();
}

#[test]
#[ignore = "uses disposable approved loopback pair and codec stand-ins"]
fn decoder_receipt_wait_handles_stall_mismatch_and_stop() {
    for (name, case) in [("stall", 25), ("mismatch", 26), ("stop", 25)] {
        let marker = codecs().join("window-full");
        if marker.exists() {
            fs::remove_file(&marker).unwrap();
        }
        let (host, laptop) = pair(&format!("live-window-{name}"));
        let server = start(&host, "Balanced", case);
        let mut client = Host(
            command("laptop", &laptop, "Balanced", case)
                .arg("--save-working")
                .spawn()
                .unwrap(),
        );
        let mut errors = client.0.stderr.take().unwrap();
        let mut stdout = client.0.stdout.take().unwrap();
        let mut start_time = Instant::now();
        if name == "stop" {
            while !marker.exists() {
                assert!(start_time.elapsed() < Duration::from_secs(3));
                thread::sleep(Duration::from_millis(5));
            }
            start_time = Instant::now();
            client.0.stdin.as_mut().unwrap().write_all(b"!").unwrap();
        }
        while client.0.try_wait().unwrap().is_none() {
            assert!(start_time.elapsed() < Duration::from_secs(8));
            thread::sleep(Duration::from_millis(10));
        }
        client.finish(false);
        let elapsed = start_time.elapsed();
        server.finish(false);
        let mut error = String::new();
        errors.read_to_string(&mut error).unwrap();
        let (expected, budget) = match name {
            "stall" => ("step=decoder_write last=receive limit=inactivity", 8_000),
            "mismatch" => ("step=decoder_write last=receive limit=none", 3_000),
            _ => ("Live test Cancelled.", 1_500),
        };
        assert!(error.contains(expected), "{error}");
        assert!(elapsed < Duration::from_millis(budget), "{elapsed:?}");
        assert_eq!(stdout.read(&mut [0]).unwrap(), 0);
        assert!(!laptop.join("live.quality").exists());
        println!("Full decoder window {name} ended after {elapsed:?}");
        released();
    }
}

#[test]
#[ignore = "uses disposable approved loopback pair and codec stand-ins"]
fn stalled_decoder_write_never_acknowledges_or_saves() {
    let (host, laptop) = pair("live-pipe-stall");
    let mut server = start(&host, "Balanced", 23);
    let mut errors = server.0.stderr.take().unwrap();
    let output = command("laptop", &laptop, "Balanced", 23)
        .arg("--save-working")
        .output()
        .unwrap();
    server.finish(false);
    assert!(!output.status.success() && output.stdout.is_empty());
    assert!(!laptop.join("live.quality").exists());
    let laptop = String::from_utf8_lossy(&output.stderr);
    assert!(
        laptop.contains("step=decoder_write last=receive limit=inactivity"),
        "{laptop}"
    );
    // The host can either hit its own limit or observe a peer close.
    let mut host = String::new();
    errors.read_to_string(&mut host).unwrap();
    assert!(host.contains("step=ack last=send"), "{host}");
    released();
}

use stream_io_native_session::live::{Failure, Presenter, Preset, Recovery, Request, Retry, Stage};

fn trial(dir: &Path, preset: Option<Preset>) -> Request {
    local_trial(Role::Laptop, dir, preset)
}

fn local_trial(role: Role, dir: &Path, preset: Option<Preset>) -> Request {
    let executable = codecs().join(match role {
        Role::Host => "video-encode.exe",
        Role::Laptop => "video-decode.exe",
    });
    let digest = ring::digest::digest(&ring::digest::SHA256, &fs::read(&executable).unwrap());
    Request {
        role,
        presenter: Presenter::Reference,
        adapter: 0,
        preset,
        executable,
        expected_sha256: digest.as_ref().try_into().unwrap(),
        save_working: false,
        fixture: dir.to_owned(),
    }
}

fn interrupted(dir: &Path, preset: Option<Preset>) -> Retry {
    let mut request = trial(dir, preset);
    request.save_working = preset.is_some();
    let (result, recovery) = request.run_reviewed(None, || false);
    assert_eq!(result.unwrap_err(), Failure::At(Stage::Connection));
    let Recovery::Review(retry) = recovery else {
        panic!("no review available");
    };
    assert_eq!(retry.requested(), preset);
    assert!(retry.can_repeat());
    assert_eq!(retry.can_restore(), preset.is_some());
    retry
}

#[test]
#[ignore = "uses disposable approved loopback pair and codec stand-ins"]
fn gpu_retries_pin_the_presenter_and_device_failures_end_review() {
    let (host, laptop) = pair("retry-d3d11");
    let request = |adapter| {
        let mut next = trial(&laptop, Some(Preset::Balanced));
        next.presenter = Presenter::D3d11;
        next.adapter = adapter;
        next
    };
    let (result, recovery) = request(27).run_reviewed(None, || false);
    assert_eq!(result.unwrap_err(), Failure::At(Stage::Connection));
    let Recovery::Review(retry) = recovery else {
        panic!("no review available");
    };
    assert_eq!(retry.presenter(), Presenter::D3d11);
    let server = start(&host, "Balanced", 0);
    let (result, recovery) = request(27).run_reviewed(Some(retry), || false);
    server.finish(true);
    let report = result.unwrap();
    assert_eq!(report.presenter, Presenter::D3d11);
    assert_eq!(report.network_metrics().unwrap().samples, 2);
    #[cfg(not(windows))]
    {
        assert_eq!(report.retransmitted_bytes, None);
        assert_eq!(report.tcp_rtt_us, None);
        assert_eq!(report.engine_activity, None);
    }
    assert_eq!(
        report.presentation_stats,
        Some(stream_io_native_session::live::PresentationStats {
            wait_p95_us: 1200,
            expired: 1,
            observed: 1,
            ..Default::default()
        })
    );
    assert_eq!(
        report.gpu_misses,
        Some(stream_io_native_session::live::GpuMisses {
            readiness: 1,
            ..Default::default()
        })
    );
    assert!(matches!(recovery, Recovery::None));
    for (case, expected) in [
        (28, Failure::D3d11Unavailable),
        (29, Failure::D3d11DeviceLost),
    ] {
        let server = start(&host, "Balanced", 0);
        let (result, recovery) = request(case).run_reviewed(None, || false);
        server.finish(false);
        assert_eq!(result.unwrap_err(), expected);
        assert!(matches!(recovery, Recovery::None));
        released();
    }
}

#[test]
#[ignore = "uses disposable approved loopback pair and codec stand-ins"]
fn home_motion_rechecks_each_start_and_one_recovery_without_granting_a_share() {
    clear();
    let (host, laptop) = pair("home-motion");
    let balanced = Some(Preset::Balanced);
    let pc = || local_trial(Role::Host, &host, balanced);
    let client = || trial(&laptop, balanced);
    let (result, recovery) = pc().run_home_motion(None, || true);
    assert_eq!(result.unwrap_err(), Failure::Cancelled);
    assert!(matches!(recovery, Recovery::None));

    let mut bad = client();
    bad.expected_sha256[0] ^= 1;
    let (result, _) = bad.run_home_motion(None, || false);
    assert_eq!(result.unwrap_err(), Failure::At(Stage::Setup));
    let mut bad = pc();
    bad.presenter = Presenter::D3d11;
    let (result, _) = bad.run_home_motion(None, || false);
    assert_eq!(result.unwrap_err(), Failure::At(Stage::Approval));

    let (result, recovery) = client().run_home_motion(None, || false);
    assert_eq!(result.unwrap_err(), Failure::At(Stage::Connection));
    let Recovery::Review(retry) = recovery else {
        panic!("no retry available")
    };
    let mut changed = client();
    changed.save_working = true;
    let (result, recovery) = changed.run_home_motion(Some(retry), || false);
    assert_eq!(result.unwrap_err(), Failure::At(Stage::Approval));
    assert!(matches!(recovery, Recovery::Unverified));
    assert!(!codecs().join("encoded").exists());
    assert!(!codecs().join("decoded").exists());

    // Occupy only the disposable loopback address to obtain a host retry.
    let occupied =
        TcpListener::bind(fs::read_to_string(host.join("host-address.txt")).unwrap()).unwrap();
    let (result, recovery) = pc().run_home_motion(None, || false);
    assert_eq!(result.unwrap_err(), Failure::At(Stage::Connection));
    let Recovery::Review(retry) = recovery else {
        panic!("no host retry")
    };
    drop(occupied);
    let next = pc();
    let until = Instant::now() + Duration::from_secs(8);
    let server =
        thread::spawn(move || next.run_home_motion(Some(retry), || Instant::now() >= until));
    // The test client can race initial listener setup. Only the fixture
    // retries a refused socket while no codec could have started.
    let laptop_report = loop {
        let (result, recovery) = client().run_home_motion(None, || Instant::now() >= until);
        if matches!(result, Err(Failure::At(Stage::Connection))) && Instant::now() < until {
            thread::sleep(Duration::from_millis(50));
            continue;
        }
        assert!(matches!(recovery, Recovery::None));
        break result.unwrap();
    };
    let (result, recovery) = server.join().unwrap();
    assert!(matches!(recovery, Recovery::None));
    for report in [result.unwrap(), laptop_report] {
        assert_eq!(report.preset, Preset::Balanced);
        assert_eq!(report.frames.len(), 2);
        assert!(!report.saved);
    }
    assert_eq!(
        review(&laptop, Role::Laptop, |_| true).unwrap(),
        Change::Revoked
    );
    let (result, recovery) = client().run_home_motion(None, || false);
    assert_eq!(result.unwrap_err(), Failure::At(Stage::Approval));
    assert!(matches!(recovery, Recovery::None));
    released();
}

#[test]
#[ignore = "uses disposable approved loopback pair and codec stand-ins"]
fn one_reviewed_retry_authenticates_again_without_carrying_save_permission() {
    let (host, laptop) = pair("retry-once");
    let balanced = Some(Preset::Balanced);
    let retry = interrupted(&laptop, balanced);
    let server = start(&host, "Balanced", 0);
    let (result, recovery) = trial(&laptop, balanced).run_reviewed(Some(retry), || false);
    server.finish(true);
    let report = result.unwrap();
    assert_eq!(report.preset, Preset::Balanced);
    assert_eq!(report.gpu_misses, None);
    assert_eq!(report.presentation_stats, None);
    assert_eq!(report.network_metrics().unwrap().samples, 2);
    assert!(!report.saved && !laptop.join("live.quality").exists());
    assert!(matches!(recovery, Recovery::None));
    released();

    let retry = interrupted(&laptop, balanced);
    let (result, recovery) = trial(&laptop, balanced).run_reviewed(Some(retry), || false);
    assert_eq!(result.unwrap_err(), Failure::At(Stage::Connection));
    assert!(matches!(recovery, Recovery::None));

    let retry = interrupted(&laptop, balanced);
    let (result, recovery) = trial(&laptop, balanced).run_reviewed(Some(retry), || true);
    assert_eq!(result.unwrap_err(), Failure::Cancelled);
    assert!(matches!(recovery, Recovery::None));
}

#[test]
#[ignore = "uses disposable approved loopback pair and codec stand-ins"]
fn fresh_review_refuses_replaced_revoked_or_unreadable_pair_before_connecting() {
    let balanced = Some(Preset::Balanced);
    for case in [
        "replaced",
        "revoked",
        "unreadable",
        "save",
        "preset",
        "presenter",
    ] {
        let (_, laptop) = pair(&format!("retry-{case}"));
        let retry = interrupted(&laptop, balanced);
        let mut next = trial(&laptop, balanced);
        match case {
            "replaced" | "revoked" => {
                assert_eq!(
                    review(&laptop, Role::Laptop, |_| true).unwrap(),
                    Change::Revoked
                );
                if case == "replaced" {
                    fs::copy(
                        fixtures().join("alternate-host.der"),
                        laptop.join("peer.der"),
                    )
                    .unwrap();
                    approve(&laptop, Role::Laptop);
                }
            }
            "unreadable" => fs::write(laptop.join("peer.der"), b"broken").unwrap(),
            "save" => next.save_working = true,
            "preset" => next.preset = Some(Preset::LowLatency),
            "presenter" => next.presenter = Presenter::D3d11,
            _ => unreachable!(),
        }
        let listener =
            TcpListener::bind(fs::read_to_string(laptop.join("host-address.txt")).unwrap())
                .unwrap();
        listener.set_nonblocking(true).unwrap();
        let (result, recovery) = next.run_reviewed(Some(retry), || false);
        assert_eq!(result.unwrap_err(), Failure::At(Stage::Approval));
        assert!(matches!(recovery, Recovery::Revoked) == (case == "revoked"));
        assert!(!matches!(recovery, Recovery::Review(_)));
        assert_eq!(
            listener.accept().unwrap_err().kind(),
            std::io::ErrorKind::WouldBlock
        );
    }
}

#[test]
#[ignore = "uses disposable approved loopback pair and codec stand-ins"]
fn explicit_restore_is_distinct_from_repeating_a_saved_trial() {
    let (host, laptop) = pair("retry-saved");
    complete(&host, &laptop, "Balanced", false, 8_000_000);
    let retry = interrupted(&laptop, Some(Preset::LowLatency));
    let server = start(&host, "Balanced", 0);
    let (result, recovery) = trial(&laptop, None).run_reviewed(Some(retry), || false);
    server.finish(true);
    assert_eq!(result.unwrap().preset, Preset::Balanced);
    assert!(matches!(recovery, Recovery::None));

    let retry = interrupted(&laptop, None);
    complete(&host, &laptop, "High Quality", false, 12_000_000);
    let (result, recovery) = trial(&laptop, None).run_reviewed(Some(retry), || false);
    assert_eq!(result.unwrap_err(), Failure::At(Stage::Approval));
    assert!(matches!(recovery, Recovery::Unverified));
    released();
}

#[test]
#[ignore = "uses disposable approved loopback pair and codec stand-ins"]
fn host_retry_reauthenticates_and_reports_local_revocation_during_transfer() {
    clear();
    let (host, laptop) = pair("retry-host");
    let balanced = Some(Preset::Balanced);
    let endpoint = fs::read_to_string(host.join("host-address.txt")).unwrap();
    let occupied = TcpListener::bind(&endpoint).unwrap();
    let request = || {
        let mut host_trial = local_trial(Role::Host, &host, balanced);
        host_trial.adapter = 7; // Synthetic encoder pauses between frames.
        host_trial
    };
    let (result, recovery) = request().run_reviewed(None, || false);
    assert_eq!(result.unwrap_err(), Failure::At(Stage::Connection));
    let Recovery::Review(retry) = recovery else {
        panic!("no host retry");
    };
    assert!(retry.can_repeat() && !retry.can_restore());
    drop(occupied);

    let next = request();
    let until = Instant::now() + Duration::from_secs(8);
    let server = thread::spawn(move || next.run_reviewed(Some(retry), || Instant::now() >= until));
    // The test client can race listener startup. A refused local connect
    // must not take the only authenticated connection from the server.
    let peer = thread::spawn(move || {
        loop {
            let result = trial(&laptop, balanced).run(|| false);
            if !matches!(result, Err(Failure::At(Stage::Connection))) || Instant::now() >= until {
                return result;
            }
            thread::sleep(Duration::from_millis(50));
        }
    });
    while !codecs().join("encoded").exists() {
        assert!(!server.is_finished() && Instant::now() < until);
        thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(
        review(&host, Role::Host, |_| true).unwrap(),
        Change::Revoked
    );
    let (result, recovery) = server.join().unwrap();
    assert!(result.is_err() && matches!(recovery, Recovery::Revoked));
    assert!(peer.join().unwrap().is_err());
    released();
}

#[test]
#[ignore = "requires the fixture runner in tests/runner and --first-run"]
fn guided_first_run_uses_the_same_approved_pair_for_all_three_presets() {
    let root = fixtures().join("guided");
    let host = root.join("host").join("Pair");
    let laptop = root.join("laptop").join("Pair");
    let pc = stream_io_native_session::SavedPc::load(&laptop);
    assert!(pc.checked_here(&laptop));
    assert_eq!(pc.saved_playback(&laptop), None);
    for (name, rate) in [
        ("Balanced", 8_000_000),
        ("Low Latency", 5_000_000),
        ("High Quality", 12_000_000),
    ] {
        complete(&host, &laptop, name, false, rate);
        assert_eq!(pc.saved_playback(&laptop), Some(name.parse().unwrap()));
    }
}
