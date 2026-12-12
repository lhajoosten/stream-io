//! Two isolated test processes drive the same parser, session supervisor,
//! authenticated transport and endpoint workers as the owner launcher.
//! Replace User32, WASAPI and the video codec only. No desktop or devices.
use super::*;
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use stream_io_native_session::{
    Change,
    live::gameplay::{Action, PadEvent},
    review,
};

#[derive(Clone)]
struct DevicesForTest {
    mock: Arc<Fixture>,
    second: Arc<AtomicBool>,
}

struct Source {
    first_us: u64,
    second: Arc<AtomicBool>,
    emitted: u8,
}

impl Capture for Source {
    fn start(&mut self) -> Result {
        Ok(())
    }

    fn packet(&mut self, pcm: &mut Vec<i16>) -> Result<Option<u64>> {
        let stamp = match self.emitted {
            0 => self.first_us,
            1 if self.second.load(SeqCst) => self.first_us + 10_000,
            _ => return Ok(None),
        };
        self.emitted += 1;
        pcm.extend([16384; 480]);
        Ok(Some(stamp))
    }

    fn close(&mut self) -> Result {
        Ok(())
    }
}

impl Devices for DevicesForTest {
    type Device = usize;
    type Source = Source;
    type Sink = Arc<Fixture>;

    fn enumerate(&self) -> Result<Vec<(String, usize)>> {
        self.mock.enumerate()
    }

    fn capture(&self, device: &usize) -> Result<Source> {
        self.mock.capture(device)?;
        Ok(Source {
            first_us: if self.mock.captures.load(SeqCst) == 1 {
                211_000
            } else {
                431_000
            },
            second: self.second.clone(),
            emitted: 0,
        })
    }

    fn render(&self, device: &usize) -> Result<Self::Sink> {
        self.mock.render(device)
    }

    fn clock_us(&self) -> Result<u64> {
        // Pace both mock audio clocks by submitted samples. The codec
        // uses 201000 + tick for refresh encode, 401000 + tick for fresh
        // acquisition and 3000 + tick for paint. The sink
        // simulates 10 ms of device padding, including on replacement.
        Ok(3_000 + 10_000 * self.mock.writes.lock().unwrap().len() as u64)
    }
}

fn choose(audio: &Audio, label: &str) {
    let choices = list(audio);
    let index = choices
        .devices
        .iter()
        .position(|name| name == label)
        .unwrap();
    audio.select(choices.snapshot, index);
    wait(|| audio.status().state == AudioState::Active);
    assert!(audio.status().muted);
}

fn owner(role: Role, handle: Handle, audio: &Audio, devices: &DevicesForTest) {
    wait(|| handle.poll().phase == Phase::Live);
    let initial = handle.status();
    assert!(!initial.audio && !initial.input);
    assert!(handle.set_input(true));
    choose(audio, "wire");
    let mock = &devices.mock;
    if role == Role::Host {
        // The laptop signals unmute readiness using the actual approved
        // fixture button. No second block until the host sees the action.
        wait(|| handle.poll().a);
        devices.second.store(true, SeqCst);
        wait(|| audio.status().state == AudioState::Off);
        devices.second.store(false, SeqCst);
        wait(|| !handle.poll().a && handle.status().tick > 20);
        assert!(handle.status().input);
        choose(audio, "wire");
    } else {
        wait(|| audio.status().blocks == 1 && handle.poll().input);
        assert_eq!(&*mock.writes.lock().unwrap(), &[0]);
        audio.set_level(4);
        audio.mute(false);
        assert!(handle.pad_event(PadEvent::Focus));
        assert!(handle.pad_event(PadEvent::Input(Action::A(true))));
        wait(|| audio.status().blocks == 2);
        assert_eq!(&*mock.writes.lock().unwrap(), &[0, 200]);

        // Lose the chosen output while holding A. Wait for the host to
        // acknowledge the audio withdrawal without losing video or input.
        mock.fail.store(2, SeqCst);
        wait(|| audio.status().state == AudioState::Lost && !handle.poll().peer_audio);
        let status = handle.status();
        assert!(status.input && status.a && !status.audio);
        assert_eq!(&*mock.renders.lock().unwrap(), &[1]);
        assert!(handle.pad_event(PadEvent::Blur));
        mock.fail.store(0, SeqCst);
        choose(audio, "radio");
        wait(|| audio.status().blocks == 1);
        assert_eq!(audio.status().level, 4);
        assert_eq!(&*mock.renders.lock().unwrap(), &[1, 2]);
        assert_eq!(&*mock.writes.lock().unwrap(), &[0, 200, 0]);
        assert!(handle.poll().tick > status.tick);
    }
    wait(|| handle.poll().phase == Phase::Ended);
    let ended = handle.status();
    assert!(!ended.audio && !ended.input && !ended.a);
}

#[test]
#[ignore = "run tests/gameplay.py with temporary paired profiles and generated codecs"]
fn simultaneous_video_audio_device_replacement_and_held_input() {
    let root = PathBuf::from(std::env::var_os("STREAM_IO_FIXTURE_ROOT").unwrap());
    let role = std::env::var("STREAM_IO_FIXTURE_ROLE").unwrap();
    let (args, binary) = match role.as_str() {
        "host" => (
            "host 40 2 0x2704 00000000:0000ABCD DISPLAY3",
            "video-share.exe",
        ),
        "laptop" => ("laptop 40", "video-decode.exe"),
        _ => panic!("unknown role"),
    };
    let args = ["--owner-approved", "--play"]
        .into_iter()
        .chain(args.split_ascii_whitespace())
        .map(std::ffi::OsString::from)
        .chain([
            root.join(binary).into_os_string(),
            std::env::var_os("STREAM_IO_FIXTURE_PIN").unwrap(),
        ]);
    let request = crate::launch::mode(args).unwrap();
    let profile = root.join(role);
    let (share, length) = request.into_share(profile.clone());
    let role = share.endpoint.role();
    assert!(matches!(
        review(&profile, role, |_| true),
        Ok(Change::Approved)
    ));

    let devices = DevicesForTest {
        mock: Arc::new(Fixture::default()),
        second: Arc::new(AtomicBool::new(false)),
    };
    let worker = devices.clone();
    let outcome = session::supervise(
        role,
        move |session| share.run_gameplay(length, session, || false),
        |role, handle, audio| {
            owner(role, handle, audio, &devices);
            Ok(())
        },
        move |audio| Ok(audio.run(worker)),
    )
    .unwrap();
    assert_eq!(outcome.video.frames.len(), 48);
    assert_eq!(outcome.video.frames[20].source_us, 1_000);
    assert_eq!(outcome.video.frames[20].encoded_us, 201_020);
    assert_eq!(outcome.video.frames[21].source_us, 401_021);
    assert_eq!(outcome.audio.routes, 2);
    assert_eq!(outcome.audio.blocks, 3);
    assert_eq!(outcome.audio.dropped, 0);
    if role == Role::Laptop {
        assert_eq!(outcome.audio.failures, 1);
        assert_eq!(outcome.sync.matched, 3);
        assert_eq!(outcome.sync.peak_offset_us, 0);
        assert_eq!(outcome.sync.peak_drift_us, 0);
        assert_eq!(outcome.sync.within_reference(3), Some(true));
    }
    assert!(!profile.join("share.active").exists());
    assert!(!profile.join("audio.level").exists());
}
