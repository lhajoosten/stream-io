use super::*;
use crate::trial::Packet;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};

#[derive(Default)]
struct Fixture {
    link: Mutex<Link>,
    blocks: Mutex<VecDeque<Block>>,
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
    }
}

impl Fixture {
    fn enqueue(&self, pts: u64, age: Duration) {
        self.blocks.lock().unwrap().push_back(Block {
            pts,
            pcm: [10_000; 480],
            captured_us: Some(515_000),
            source_us: 500_000,
            tick: 20,
            arrived: Instant::now() - age,
        });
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
