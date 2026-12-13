//! Only selected by the fixture runner with --synthetic-video BUNDLE.
use super::*;
use std::io::{Read, Write};
use std::sync::mpsc;
use stream_io_native_session::{Result, synthetic_video::subscribe};

fn video_host(host: &Path) -> Host {
    Host::launch(
        host_command(host, 5)
            .arg("--synthetic-video")
            .arg(fixtures()),
    )
}

fn check_decode(output: impl Read, first: mpsc::SyncSender<()>) -> Result<()> {
    let reference = fs::read_to_string(fixtures().join("offline.sha256"))?;
    let mut hashes = reference.lines();
    let mut count = 0;
    let mut receipt = BufReader::new(output.take(32_769));
    let mut bytes = 0;
    let mut line = String::new();
    loop {
        line.clear();
        let size = receipt.read_line(&mut line)?;
        if size == 0 {
            break;
        }
        bytes += size;
        if bytes > 32_768 {
            return Err("oversized decoder receipt".into());
        }
        if line.starts_with("0,") {
            if Some(line.rsplit(',').next().unwrap().trim()) != hashes.next() {
                return Err("decoded picture mismatch".into());
            }
            count += 1;
            if count == 1 {
                first.send(())?;
            }
        }
    }
    if count != 60 || hashes.next().is_some() {
        return Err("incomplete decoder receipt".into());
    }
    Ok(())
}

#[test]
#[ignore = "requires pinned synthetic fixture and software FFmpeg"]
fn authenticated_pictures_decode_before_tail_then_reconnect() {
    let (host, client) = pair("pictures");
    let index = fs::read_to_string(fixtures().join("synthetic-60.csv")).unwrap();
    let server = video_host(&host);
    // Keep both pipes draining independently. The supervisor kills and reaps
    // FFmpeg on timeout, including when a stalled decoder blocks stdin writes.
    let mut decoder = Command::new("ffmpeg")
        .args([
            "-nostdin",
            "-v",
            "error",
            "-xerror",
            "-hwaccel",
            "none",
            "-c:v",
            "h264",
            "-threads",
            "1",
            "-probesize",
            "2048",
            "-analyzeduration",
            "1",
            "-f",
            "h264",
            "-i",
            "pipe:0",
            "-map",
            "0:v:0",
            "-fps_mode",
            "passthrough",
            "-flush_packets",
            "1",
            "-f",
            "framehash",
            "-hash",
            "sha256",
            "pipe:1",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let mut input = decoder.stdin.take().unwrap();
    let output = decoder.stdout.take().unwrap();
    let (first, matched) = mpsc::sync_channel(1);
    thread::scope(|scope| {
        let reader = scope.spawn(move || check_decode(output, first));
        let client = &client;
        let writer = scope.spawn(move || {
            let mut rows = index.lines().skip(4);
            let mut offset = 0;
            let mut count = 0;
            subscribe(client, &AtomicBool::new(false), &fixtures(), |picture| {
                let row = rows.next().ok_or("missing index row")?;
                let fields: Vec<_> = row
                    .split(',')
                    .map(str::parse::<u64>)
                    .collect::<std::result::Result<_, _>>()?;
                assert_eq!(u64::from(picture.id), fields[0]);
                assert_eq!(offset, fields[1]);
                assert_eq!(picture.bytes.len() as u64, fields[2]);
                assert_eq!(picture.pts_100ns, fields[6]);
                input.write_all(picture.bytes)?;
                offset += fields[2];
                count += 1;
                if count == 30 {
                    // Withhold NEXT(31) and leave decoder stdin open until
                    // its first decoded hash matches the offline reference.
                    matched.recv_timeout(Duration::from_secs(4))?;
                    println!("Matched first software decode before requesting picture 31");
                }
                Ok(())
            })
            .unwrap();
            assert!(rows.next().is_none());
            assert_eq!((count, offset), (60, 21_243));
        });
        let start = Instant::now();
        loop {
            if let Some(status) = decoder.try_wait().unwrap() {
                assert!(status.success());
                break;
            }
            if start.elapsed() >= Duration::from_secs(20) {
                let _ = decoder.kill();
                let _ = decoder.wait();
                panic!("decoder timed out");
            }
            thread::sleep(Duration::from_millis(10));
        }
        writer.join().unwrap();
        reader.join().unwrap().unwrap();
    });
    server.finish(true);
    println!("Verified all 60 indexed access units and decoded SHA-256 hashes");

    let server = video_host(&host);
    let mut count = 0;
    subscribe(&client, &AtomicBool::new(false), &fixtures(), |picture| {
        count += 1;
        assert_eq!(picture.id, count);
        Ok(())
    })
    .unwrap();
    assert_eq!(count, 60);
    server.finish(true);
}

#[test]
#[ignore = "disposable synthetic runner only"]
fn both_endpoints_must_opt_in_and_match_pins() {
    let (host, client) = pair("plain-host");
    let server = Host::start(&host);
    let denied = |dir: &Path, cancel: bool| {
        assert!(
            subscribe(dir, &AtomicBool::new(cancel), &fixtures(), |_| panic!(
                "unexpected picture"
            ))
            .is_err()
        );
    };
    denied(&client, false);
    server.finish(false);

    let (host, client) = pair("plain-client");
    let server = video_host(&host);
    denied_client(&client);
    server.finish(false);

    let (host, _) = pair("wrong-pin");
    let other = profile("other-client", "alternate-laptop", "host", 1);
    fs::copy(
        host.join("host-address.txt"),
        other.join("host-address.txt"),
    )
    .unwrap();
    let server = video_host(&host);
    denied(&other, false); // no local enrollment
    approve(&other, Role::Laptop);
    denied(&other, false); // approved locally but not pinned by host
    server.finish(false);

    let (host, client) = pair("pre-cancel");
    let server = video_host(&host);
    denied(&client, true);
    // Cancellation before OPEN must leave the single admission available.
    subscribe(&client, &AtomicBool::new(false), &fixtures(), |_| Ok(())).unwrap();
    server.finish(true);
}

#[test]
#[ignore = "disposable synthetic runner only"]
fn cancellation_interruption_and_revocation_stop_at_one_picture() {
    for case in ["cancel", "interrupt", "revoke-host", "revoke-client"] {
        let (host, client) = pair(case);
        let server = video_host(&host);
        let cancel = AtomicBool::new(false);
        let mut count = 0;
        let result = subscribe(&client, &cancel, &fixtures(), |_| {
            count += 1;
            match case {
                "cancel" => cancel.store(true, Ordering::Release),
                "interrupt" => return Err("sink disconnected".into()),
                "revoke-host" => assert_eq!(review(&host, Role::Host, |_| true)?, Change::Revoked),
                _ => assert_eq!(review(&client, Role::Laptop, |_| true)?, Change::Revoked),
            }
            Ok(())
        });
        assert!(result.is_err());
        assert_eq!(count, 1);
        server.finish(false);
    }
}

#[test]
#[ignore = "disposable synthetic runner only"]
fn invalid_local_source_rejected_on_both_sides() {
    let (host, client) = pair("invalid-clip");
    let dir = fixtures().join("invalid");
    fs::create_dir(&dir).unwrap();
    let sizes = [0, 21_242, 21_243, 21_244];
    for size in sizes {
        fs::write(dir.join("synthetic-60.h264"), vec![0; size]).unwrap();
        let output = host_command(&host, 1)
            .arg("--synthetic-video")
            .arg(&dir)
            .output()
            .unwrap();
        assert!(!output.status.success());
        assert!(output.stdout.is_empty());
    }
    let server = video_host(&host);
    for size in sizes {
        fs::write(dir.join("synthetic-60.h264"), vec![0; size]).unwrap();
        assert!(subscribe(&client, &AtomicBool::new(false), &dir, |_| panic!()).is_err());
    }
    // Invalid client fixtures must fail before attempting to connect.
    subscribe(&client, &AtomicBool::new(false), &fixtures(), |_| Ok(())).unwrap();
    server.finish(true);
}

#[test]
#[ignore = "disposable synthetic runner only"]
fn stalled_consumer_expires_without_a_second_picture() {
    let (host, client) = pair("stall");
    let mut server = video_host(&host);
    let mut count = 0;
    let result = subscribe(&client, &AtomicBool::new(false), &fixtures(), |picture| {
        count += 1;
        assert_eq!(picture.id, 1);
        // Keep TLS open but withhold NEXT. The host must enforce its own
        // deadline and exit without relying on a socket close from us.
        let start = Instant::now();
        while server.0.try_wait()?.is_none() {
            assert!(start.elapsed() < Duration::from_secs(8));
            thread::sleep(Duration::from_millis(20));
        }
        Ok(())
    });
    assert!(result.is_err());
    assert_eq!(count, 1);
    server.finish(false);
}
