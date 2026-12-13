//! Exercise the real paired receiver and video transport on separate disposable
//! loopback ports. No devices, OS mixer, live media, or production profiles.
use super::*;
use std::{
    fs, io,
    net::{Ipv4Addr, TcpListener},
    path::{Path, PathBuf},
    sync::{atomic::AtomicBool, mpsc},
    thread,
    time::Instant,
};
use stream_io_native_session::{
    Change, Role,
    audio_trial::{Host, Laptop},
    review, synthetic_video,
};

fn fixtures() -> PathBuf {
    std::env::var_os("STREAM_IO_FIXTURE_ROOT").unwrap().into()
}

fn pair(label: &str) -> (PathBuf, PathBuf) {
    let root = fixtures();
    let socket = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let profile = |local: &str, peer: &str, role| {
        let path = root.join(format!("{label}-{local}"));
        fs::create_dir(&path).unwrap();
        for (from, to) in [
            ("root".to_owned(), "root.der"),
            (local.to_owned(), "identity.der"),
            (format!("{local}-key"), "identity-key.der"),
            (peer.to_owned(), "peer.der"),
        ] {
            fs::copy(root.join(format!("{from}.der")), path.join(to)).unwrap();
        }
        fs::write(
            path.join("host-address.txt"),
            socket.local_addr().unwrap().to_string(),
        )
        .unwrap();
        fs::write(path.join("client-ip.txt"), "127.0.0.1").unwrap();
        assert!(matches!(
            review(&path, role, |_| true),
            Ok(Change::Approved)
        ));
        path
    };
    (
        profile("host", "laptop", Role::Host),
        profile("laptop", "host", Role::Laptop),
    )
}

struct Ready(Option<mpsc::Sender<()>>);

impl io::Write for Ready {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        Ok(data.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        if let Some(tx) = self.0.take() {
            tx.send(()).unwrap();
        }
        Ok(())
    }
}

fn approved_tone(host: &Path) -> thread::JoinHandle<bool> {
    let host = Host::enrolled(host).unwrap();
    let (tx, rx) = mpsc::channel();
    let handle = thread::spawn(move || {
        host.serve_tone(&AtomicBool::new(false), &mut Ready(Some(tx)))
            .is_ok()
    });
    rx.recv_timeout(Duration::from_secs(5)).unwrap();
    handle
}

// The video worker owns its own cancellation and progress. Neither side
// consults audio or waits for any audio event.
fn video(host: PathBuf, laptop: PathBuf, frames: mpsc::Sender<u32>) {
    let server = thread::spawn(move || {
        synthetic_video::serve(&host, Duration::from_secs(5), &fixtures()).unwrap();
    });
    let started = Instant::now();
    let mut count = 0;
    loop {
        let result =
            synthetic_video::subscribe(&laptop, &AtomicBool::new(false), &fixtures(), |picture| {
                assert_eq!(picture.id, count + 1);
                assert_eq!(picture.pts_100ns, u64::from(count) * 10_000_000 / 60);
                frames.send(count).unwrap();
                count += 1;
                thread::sleep(Duration::from_millis(16));
                Ok(())
            });
        // Only the test's video listener startup has no ready callback.
        if let Err(error) = &result
            && count == 0
            && started.elapsed() < Duration::from_secs(2)
            && error
                .downcast_ref::<io::Error>()
                .is_some_and(|e| e.kind() == io::ErrorKind::ConnectionRefused)
        {
            thread::sleep(Duration::from_millis(5));
            continue;
        }
        result.unwrap();
        break;
    }
    server.join().unwrap();
    assert_eq!(count, 60);
}

#[test]
#[ignore = "run through the disposable fixture runner with --paired-output and the pinned synthetic bundle"]
fn loss_and_muted_reselection_leave_video_running() {
    let (video_host, video_laptop) = pair("video");
    let (tx, rx) = mpsc::channel();
    let worker = thread::spawn(move || video(video_host, video_laptop, tx));
    assert_eq!(rx.recv_timeout(Duration::from_secs(5)).unwrap(), 0);

    let (host, laptop) = pair("audio");
    let app = Laptop::enrolled(&laptop).unwrap();
    let previous = Preferences {
        level: 4,
        muted: false,
    };
    let silent = Preferences {
        level: 4,
        muted: true,
    };
    app.save_preferences(previous).unwrap();
    // Simulate unavailable storage while the initial mute takes effect.
    fs::write(laptop.join("audio.next"), b"occupied").unwrap();
    let mut script = Script::new("{code} 1 mute\nreselect\n{code} 1 keep", Fault::Lost);
    script.paired = true;
    crate::paired::receive(
        &mut script,
        Source::Tone,
        Mode::AllowReselection,
        app.preferences().unwrap(),
        |console, device, choice, settings| {
            assert_eq!(settings, silent);
            let first = console.opens.is_empty();
            assert_eq!(app.save_preferences(settings).is_err(), first);
            let sender = approved_tone(&host);
            let cancel = AtomicBool::new(false);
            let receiver = app.connect(Source::Tone, &cancel).unwrap();
            let ms = Cell::new(0);
            let mut trace = Trace::default();
            console.opens.push((device, choice.gain));
            let result = play_received(
                receiver,
                Mock {
                    trace: &mut trace,
                    ms: &ms,
                    fault: if first { Fault::Lost } else { Fault::None },
                },
                choice,
                || Ok(Duration::from_millis(ms.get())),
                || {},
            );
            assert_eq!(sender.join().unwrap(), !first);
            assert_eq!(trace.shutdown, ["stop", "reset", "drop"]);
            assert!(trace.packets.iter().flatten().all(|f| *f == [0, 0]));
            assert_eq!(trace.packets.len(), if first { 20 } else { BLOCKS });
            console.traces.push(trace);
            if first {
                assert_eq!(result, Err(Error::OutputLost));
                assert_eq!(app.preferences().unwrap(), previous);
                // After the failed audio connection has closed, require fresh
                // video progress before selecting a replacement output.
                for _ in rx.try_iter() {}
                assert!(rx.recv_timeout(Duration::from_secs(2)).unwrap() > 0);
                fs::rename(laptop.join("audio.next"), laptop.join("occupied")).unwrap();
            }
            result
        },
    )
    .unwrap();
    assert_eq!(script.opens, [('A', 0), ('B', 0)]);
    assert_eq!(
        Laptop::enrolled(&laptop).unwrap().preferences().unwrap(),
        silent
    );
    assert!(!host.join("audio.level").exists());
    worker.join().unwrap();
}

#[test]
#[ignore = "run through the disposable fixture runner with --paired-output and the pinned synthetic bundle"]
fn revoked_laptop_cannot_resume_on_a_replacement_output() {
    let (host, laptop) = pair("revoked");
    let app = Laptop::enrolled(&laptop).unwrap();
    let mut script = Script::new("{code} 1 level 2\nreselect\n{code} 1 keep", Fault::Lost);
    script.paired = true;
    let result = crate::paired::receive(
        &mut script,
        Source::Tone,
        Mode::AllowReselection,
        Preferences::default(),
        |console, device, choice, settings| {
            let cancel = AtomicBool::new(false);
            if !console.opens.is_empty() {
                assert!(matches!(
                    review(&laptop, Role::Laptop, |_| true),
                    Ok(Change::Revoked)
                ));
                assert!(app.save_preferences(settings).is_err());
                assert!(app.connect(Source::Tone, &cancel).is_err());
                return Err(Error::Session);
            }
            let sender = approved_tone(&host);
            let receiver = app.connect(Source::Tone, &cancel).unwrap();
            let ms = Cell::new(0);
            let mut trace = Trace::default();
            console.opens.push((device, choice.gain));
            let result = play_received(
                receiver,
                Mock {
                    trace: &mut trace,
                    ms: &ms,
                    fault: Fault::Lost,
                },
                choice,
                || Ok(Duration::from_millis(ms.get())),
                || {},
            );
            assert!(!sender.join().unwrap());
            assert_eq!(
                trace.packets.iter().flatten().flatten().copied().max(),
                Some(200)
            );
            console.traces.push(trace);
            result
        },
    );
    assert_eq!(result, Err(Error::Session));
    assert_eq!(script.opens, [('A', 2)]);
}
