use super::*;
use crate::trial::Packet;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
use std::time::Instant;

#[derive(Default)]
struct Fixture {
    link: Mutex<Link>,
    blocks: Mutex<VecDeque<(u64, Duration)>>,
    enumerations: AtomicUsize,
    renders: Mutex<Vec<usize>>,
    captures: AtomicUsize,
    writes: Mutex<Vec<i16>>,
    closed: AtomicUsize,
    fail: AtomicUsize,
}

impl Channel for Arc<Fixture> {
    fn link(&self) -> Link {
        *self.link.lock().unwrap()
    }
    fn grant(&self, enable: bool) -> bool {
        let mut link = self.link.lock().unwrap();
        link.local = enable;
        if !enable {
            link.epoch = None;
            self.blocks.lock().unwrap().clear();
        }
        true
    }
    fn push(&self, epoch: u64, pcm: [i16; 480], captured_us: u64) -> bool {
        assert_eq!(epoch, 1);
        assert_eq!(pcm, [5000; 480]);
        assert_eq!(captured_us, 34_000);
        self.link.lock().unwrap().epoch = None;
        true
    }
    fn pull(&self, epoch: u64) -> Option<Block> {
        (self.link().epoch == Some(epoch))
            .then(|| self.blocks.lock().unwrap().pop_front())
            .flatten()
            .map(|(pts, age)| Block {
                pts,
                pcm: [10_000; 480],
                captured_us: Some(515_000),
                source_us: 500_000,
                refresh_encoded_us: None,
                tick: 20,
                arrived: Instant::now() - age,
            })
    }
}

impl Fixture {
    fn enqueue(&self, pts: u64, age: Duration) {
        self.blocks.lock().unwrap().push_back((pts, age));
    }
}

impl Devices for Arc<Fixture> {
    type Device = usize;
    type Source = Self;
    type Sink = Self;
    fn enumerate(&self) -> Result<Vec<(String, usize)>> {
        let snapshot = self.enumerations.fetch_add(1, SeqCst);
        let mut list = vec![("wire".into(), 1), ("radio".into(), 2), ("\n".into(), 3)];
        if snapshot != 0 {
            list.reverse();
        }
        Ok(list)
    }
    fn capture(&self, device: &usize) -> Result<Self> {
        assert_eq!(*device, 1);
        self.captures.fetch_add(1, SeqCst);
        Ok(self.clone())
    }
    fn render(&self, device: &usize) -> Result<Self> {
        self.renders.lock().unwrap().push(*device);
        if self.fail.load(SeqCst) == 1 {
            return Err(Error::Device);
        }
        Ok(self.clone())
    }
    fn clock_us(&self) -> Result<u64> {
        if self.fail.load(SeqCst) == 5 {
            self.link.lock().unwrap().epoch = None;
        }
        Ok(3_000_000)
    }
}

impl Capture for Arc<Fixture> {
    fn start(&mut self) -> Result {
        Ok(())
    }
    fn packet(&mut self, pcm: &mut Vec<i16>) -> Result<Option<u64>> {
        pcm.extend([16384; 480]);
        Ok(Some(34_000))
    }
    fn close(&mut self) -> Result {
        self.closed.fetch_add(1, SeqCst);
        Ok(())
    }
}

impl Output for Arc<Fixture> {
    fn write(&mut self, packet: &Packet) -> Result {
        self.writes.lock().unwrap().push(packet[0][0]);
        Ok(())
    }
    fn start(&mut self) -> Result {
        Ok(())
    }
    fn pending(&mut self) -> Result<u32> {
        match self.fail.load(SeqCst) {
            2 => Err(Error::OutputLost),
            4 => Ok(0),
            _ => Ok(480),
        }
    }
    fn stop(&mut self) -> Result {
        self.closed.fetch_add(1, SeqCst);
        if self.fail.load(SeqCst) == 3 {
            return Err(Error::Device);
        }
        Ok(())
    }
    fn reset(&mut self) -> Result {
        Ok(())
    }
}

fn wait(mut done: impl FnMut() -> bool) {
    let end = Instant::now() + Duration::from_secs(3);
    while !done() {
        assert!(Instant::now() < end, "worker timed out");
        std::thread::sleep(Duration::from_millis(1));
    }
}

fn fixture(role: Role) -> (Audio, Arc<Fixture>, std::thread::JoinHandle<Vec<Mark>>) {
    let mock = Arc::new(Fixture::default());
    let audio = Audio::new(role, mock.clone());
    audio.refresh();
    assert_eq!(audio.status().state, AudioState::Off);
    mock.link.lock().unwrap().live = true;
    let devices = mock.clone();
    let worker = audio.clone();
    let thread = std::thread::spawn(move || worker.run(devices));
    (audio, mock, thread)
}

fn list(audio: &Audio) -> AudioStatus {
    audio.refresh();
    wait(|| audio.status().state == AudioState::Choosing);
    audio.status()
}

fn end(mock: &Fixture) {
    *mock.link.lock().unwrap() = Link {
        ended: true,
        ..Default::default()
    };
}

#[test]
fn shared_output_requires_both_grants_and_closes_on_epoch_change() {
    let (audio, mock, thread) = fixture(Role::Host);
    let status = list(&audio);
    audio.select(status.snapshot, 2);
    assert!(!mock.link().local);
    audio.select(status.snapshot, 0);
    audio.mute(false);
    assert!(audio.status().muted);
    assert_eq!(audio.status().state, AudioState::Waiting);
    assert_eq!(mock.captures.load(SeqCst), 0);
    mock.link.lock().unwrap().epoch = Some(1);
    wait(|| audio.status().state == AudioState::Off);
    assert!(!mock.link().local);
    assert_eq!(audio.status().blocks, 1);
    assert_eq!(mock.closed.load(SeqCst), 1);
    end(&mock);
    assert!(thread.join().unwrap().is_empty());
}

#[test]
fn laptop_mute_gain_late_drop_loss_replacement_and_session_end() {
    let (audio, mock, thread) = fixture(Role::Laptop);
    let first = list(&audio);
    audio.select(first.snapshot, 0);
    assert!(mock.renders.lock().unwrap().is_empty());
    mock.link.lock().unwrap().epoch = Some(3);
    wait(|| audio.status().state == AudioState::Active);
    assert!(audio.status().muted);
    mock.enqueue(0, Duration::ZERO);
    wait(|| audio.status().blocks == 1);
    audio.set_level(4);
    audio.set_level(7);
    audio.mute(false);
    mock.enqueue(480, Duration::from_secs(1));
    mock.enqueue(960, Duration::ZERO);
    wait(|| audio.status().blocks == 2);
    assert_eq!(audio.status().dropped, 1);
    assert!(audio.status().drift_us.is_some());
    assert_eq!(&*mock.writes.lock().unwrap(), &[0, 400]);
    audio.mute(true);
    wait(|| mock.closed.load(SeqCst) >= 1);
    audio.mute(false);
    mock.fail.store(2, SeqCst);
    wait(|| audio.status().state == AudioState::Lost);
    assert!(audio.status().muted);
    assert!(!mock.link().local);
    assert_eq!(&*mock.renders.lock().unwrap(), &[1]);

    let second = list(&audio);
    assert_eq!(second.devices[1], "radio");
    audio.select(first.snapshot, 1);
    assert!(!mock.link().local);
    audio.select(second.snapshot, 1);
    mock.fail.store(0, SeqCst);
    mock.link.lock().unwrap().epoch = Some(5);
    wait(|| audio.status().state == AudioState::Active);
    assert_eq!(audio.status().level, 4);
    assert!(audio.status().muted);
    mock.enqueue(0, Duration::ZERO);
    wait(|| audio.status().blocks == 1);
    mock.fail.store(4, SeqCst);
    wait(|| audio.status().underruns == 1);
    assert_eq!(&*mock.renders.lock().unwrap(), &[1, 2]);
    assert_eq!(&*mock.writes.lock().unwrap(), &[0, 400, 0]);
    end(&mock);
    let marks = thread.join().unwrap();
    assert_eq!(marks.len(), 3);
    assert_eq!(marks[2].epoch, 5);
    assert_eq!(marks[2].tick, 20);
    let totals = audio.panel.lock().unwrap().totals;
    assert_eq!(totals.routes, 2);
    assert_eq!(totals.blocks, 3);
    assert_eq!(totals.failures, 1);
    assert_eq!(totals.underruns, 1);
    assert_eq!(totals.dropped, 1);
    assert!(audio.status().muted);
    assert_eq!(audio.status().state, AudioState::Off);
}

#[test]
fn cancellation_start_failure_and_uncertain_teardown_never_fall_back() {
    let (audio, mock, thread) = fixture(Role::Laptop);
    let status = list(&audio);
    audio.select(status.snapshot, 0);
    audio.stop();
    wait(|| audio.status().state == AudioState::Off);
    assert!(mock.renders.lock().unwrap().is_empty());
    let status = list(&audio);
    mock.fail.store(1, SeqCst);
    audio.select(status.snapshot, 1);
    mock.link.lock().unwrap().epoch = Some(1);
    wait(|| audio.status().state == AudioState::Failed);
    assert!(mock.link().live);
    let status = list(&audio);
    mock.fail.store(3, SeqCst);
    audio.select(status.snapshot, 1);
    mock.link.lock().unwrap().epoch = Some(3);
    wait(|| audio.status().state == AudioState::Active);
    audio.stop();
    wait(|| audio.status().state == AudioState::Unconfirmed);
    audio.refresh();
    assert_eq!(audio.status().state, AudioState::Unconfirmed);
    assert_eq!(mock.enumerations.load(SeqCst), 3);
    assert_eq!(&*mock.renders.lock().unwrap(), &[2, 2]);
    assert!(mock.link().live);
    end(&mock);
    assert!(thread.join().unwrap().is_empty());
}

#[test]
fn labels_reject_duplicates_invisible_controls_and_clipped_names() {
    let mut names = ["OK", "Foo", "foo ", "Bad\u{202e}", " ", "line\nbreak"]
        .map(String::from)
        .to_vec();
    names.push("Ω".repeat(101));
    assert_eq!(labels(names).unwrap(), ["OK", "", "", "", "", "", ""]);
    assert_eq!(labels(vec!["".into()]), Err(Error::NoOutput));
}

#[test]
fn epoch_change_after_pull_discards_candidate_before_write() {
    let (audio, mock, thread) = fixture(Role::Laptop);
    let status = list(&audio);
    audio.select(status.snapshot, 0);
    mock.fail.store(5, SeqCst);
    mock.link.lock().unwrap().epoch = Some(1);
    mock.enqueue(0, Duration::ZERO);
    wait(|| audio.status().state == AudioState::Off);
    assert_eq!(mock.closed.load(SeqCst), 1);
    assert!(mock.writes.lock().unwrap().is_empty());
    assert!(audio.status().muted);
    end(&mock);
    assert!(thread.join().unwrap().is_empty());
}

fn report() -> stream_io_native_session::live::Report {
    use stream_io_native_session::live::{Preset, Report, Timing};
    Report {
        presenter: stream_io_native_session::live::Presenter::Reference,
        gpu_misses: None,
        presentation_stats: None,
        engine_activity: None,
        tcp_rtt_us: None,
        retransmitted_bytes: None,
        preset: Preset::Balanced,
        saved: false,
        frames: vec![],
        timing: Timing::default(),
    }
}

#[test]
fn real_session_is_inert_until_liveness_and_transport_owns_teardown() {
    for role in [Role::Host, Role::Laptop] {
        let mock = Arc::new(Fixture::default());
        let devices = mock.clone();
        let (ready, wait_for_ui) = std::sync::mpsc::channel();
        let outcome = session::supervise(
            role,
            move |session| {
                wait_for_ui.recv_timeout(Duration::from_secs(3)).unwrap();
                drop(session);
                Ok(report())
            },
            |owner, handle, audio| {
                assert!(owner == role);
                assert_eq!(handle.poll().phase, Phase::Connecting);
                assert!(!handle.grant(true));
                assert!(!handle.set_input(true));
                assert!(!handle.link().live);
                audio.refresh();
                audio.select(0, 0);
                assert_eq!(audio.status().state, AudioState::Off);
                assert!(!Channel::push(&handle, 0, [0; 480], 34_000));
                assert!(handle.pull(0).is_none());
                ready.send(()).unwrap();
                wait(|| handle.link().ended);
                assert!(audio.status().muted);
                Ok(())
            },
            move |audio| Ok(audio.run(devices)),
        )
        .unwrap();
        assert_eq!(outcome.audio.routes, 0);
        assert!(outcome.video.frames.is_empty());
        assert_eq!(outcome.sync, session::SyncEstimate::default());
        assert_eq!(mock.enumerations.load(SeqCst), 0);
    }
}

#[test]
fn control_failure_ends_all_handles_and_transport_failure_stays_distinct() {
    use stream_io_native_session::live::{Failure, Stage};
    for ui_failed in [true, false] {
        let mut saved = None;
        let result = session::supervise(
            Role::Laptop,
            |_| Err(Failure::Timeout(Stage::Transfer)),
            |_, handle, _| {
                saved = Some(handle);
                if ui_failed {
                    Err("controls unavailable")
                } else {
                    Ok(())
                }
            },
            |audio| Ok(audio.run(Arc::new(Fixture::default()))),
        );
        assert!(saved.unwrap().link().ended);
        let expected = if ui_failed {
            Failure::At(Stage::Setup)
        } else {
            Failure::Timeout(Stage::Transfer)
        };
        let end = result.err().unwrap();
        assert_eq!(end.failure, expected);
        assert!(end.reason.is_none());
    }
}

#[test]
fn audio_worker_init_failure_does_not_cancel_video_or_leave_a_grant() {
    let (permit, resume) = std::sync::mpsc::channel();
    let result = session::supervise(
        Role::Host,
        move |session| {
            resume.recv_timeout(Duration::from_secs(3)).unwrap();
            drop(session);
            Ok(report())
        },
        |_, handle, audio| {
            wait(|| audio.status().state == AudioState::Unconfirmed);
            assert!(!handle.link().ended);
            assert!(!handle.link().local);
            permit.send(()).unwrap();
            Ok(())
        },
        |_| Err(Error::Device),
    );
    let outcome = result.unwrap();
    assert_eq!(outcome.audio.routes, 0);
    assert_eq!(outcome.audio.failures, 1);
}

#[test]
fn paint_metrics_require_matching_ticks_and_restart_drift_per_approval() {
    use stream_io_native_session::live::Frame;
    let frame = |tick, paint_us| Frame {
        tick,
        source_us: 0,
        encoded_us: 0,
        bytes: 42,
        decoded_us: None,
        paint_us,
    };
    let frames = [
        frame(2, None),
        frame(3, Some(99_900)),
        frame(4, Some(119_900)),
    ];
    let marker = |tick, epoch, capture_delta| Mark {
        epoch,
        tick,
        capture_delta,
        render_us: 100_000,
    };
    let marks = [
        marker(1, 1, 500_000),
        marker(2, 1, 500_000),
        marker(3, 1, 50),
        marker(3, 1, 1_000),
        marker(4, 3, 100),
        marker(5, 3, 100_000),
    ];
    assert_eq!(
        session::SyncEstimate::measure(&marks, &frames),
        session::SyncEstimate {
            matched: 3,
            peak_offset_us: 20_000,
            peak_drift_us: 950
        }
    );
}

#[test]
fn simulated_full_length_clock_detects_drift_with_skipped_or_missing_paints() {
    use stream_io_native_session::live::Frame;
    const VIDEO_HZ: u64 = 60;
    const SECONDS: u64 = 65 * 60;
    let frames: Vec<_> = (0..SECONDS * VIDEO_HZ)
        .map(|tick| {
            let us = tick * 1_000_000 / VIDEO_HZ;
            Frame {
                tick: tick as u32,
                source_us: us + 400_000,
                encoded_us: us + 405_000,
                bytes: 42,
                decoded_us: Some(us + 10_000),
                paint_us: Some(us + 24_000),
            }
        })
        .collect();
    // Laptop audio initially leads the painted video by 10 ms and its
    // clock runs 1 ppm fast. Pair each block with its carrying video tick.
    let mut marks: Vec<_> = (0..SECONDS * 100)
        .map(|i| {
            let us = i * 10_000;
            let tick = us * VIDEO_HZ / 1_000_000;
            let captured = us + 400_000;
            Mark {
                epoch: 1,
                tick: tick as u32,
                capture_delta: (captured - frames[tick as usize].source_us) as i64,
                render_us: us + 14_000 - us / 1_000_000,
            }
        })
        .collect();
    let count = marks.len() as u64;
    let estimate = session::SyncEstimate::measure(&marks, &frames);
    assert_eq!(estimate.matched, 390_000);
    assert_eq!(estimate.peak_offset_us, 13_899);
    assert_eq!(estimate.peak_drift_us, 3_899);
    assert_eq!(estimate.within_reference(count), Some(true));
    let missing = session::SyncEstimate::measure(&marks, &frames[1..]);
    assert_eq!(missing.within_reference(count), None);
    assert_eq!(session::SyncEstimate::default().within_reference(0), None);

    // Increase the lead in the final submission. Offset stays within
    // 20 ms while change from the first marker violates 5 ms.
    marks.last_mut().unwrap().render_us -= 2_000;
    let failed = session::SyncEstimate::measure(&marks, &frames);
    assert_eq!(failed.peak_offset_us, 15_899);
    assert_eq!(failed.peak_drift_us, 5_899);
    assert_eq!(failed.within_reference(count), Some(false));
}

#[test]
fn closing_during_a_five_second_connect_preserves_local_cancellation() {
    use stream_io_native_session::live::Failure;
    let (closed, stop) = std::sync::mpsc::channel();
    let result = session::supervise(
        Role::Laptop,
        move |session| {
            stop.recv_timeout(Duration::from_secs(3)).unwrap();
            // The OS connect can occupy its full deadline before the
            // supervisor sees that the deck already requested cancellation.
            std::thread::sleep(Duration::from_secs(5));
            drop(session);
            Err(Failure::Cancelled)
        },
        |_, handle, _| {
            handle.stop();
            closed.send(()).unwrap();
            Ok(())
        },
        |audio| Ok(audio.run(Arc::new(Fixture::default()))),
    );
    let end = result.err().unwrap();
    assert_eq!(end.failure, Failure::Cancelled);
    assert_eq!(end.reason, None);
}

#[cfg(target_os = "linux")]
mod live;
