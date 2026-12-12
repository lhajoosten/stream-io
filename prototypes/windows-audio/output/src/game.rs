//! One control surface and one device worker per authenticated video session.
//! The mutex protects only the short local state transitions. No COM calls,
//! waits, or calls back to the UI from inside the lock. The channel's own
//! short state lock always comes second, never across I/O or in reverse.
#![forbid(unsafe_code)]

use crate::trial::{Error, Output, Result};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use stream_io_native_session::Role;

mod play;
pub use play::Mark;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum AudioState {
    Off,
    Loading,
    Choosing,
    Waiting,
    Active,
    Lost,
    Failed,
    Closing,
    Unconfirmed,
}

#[derive(Clone)]
pub struct AudioStatus {
    pub state: AudioState,
    pub snapshot: u64,
    pub devices: Vec<String>,
    pub muted: bool,
    pub level: u8,
    pub blocks: u64,
    pub dropped: u64,
    pub underruns: u64,
    pub offset_us: Option<i64>,
    pub drift_us: Option<u64>,
}

struct Panel {
    status: AudioStatus,
    selected: Option<usize>,
}

#[derive(Clone)]
pub struct Audio {
    role: Role,
    panel: Arc<Mutex<Panel>>,
    channel: Arc<dyn Channel>,
}

#[derive(Default, Clone, Copy)]
pub struct Link {
    pub live: bool,
    pub ended: bool,
    pub local: bool,
    pub epoch: Option<u64>,
}

pub struct Block {
    pub pcm: [i16; 480],
    pub pts: u64,
    pub captured_us: Option<u64>,
    pub tick: u32,
    pub source_us: u64,
    pub arrived: Instant,
}

pub trait Channel: Send + Sync {
    fn link(&self) -> Link;
    fn grant(&self, enable: bool) -> bool;
    fn push(&self, epoch: u64, pcm: [i16; 480], captured_us: u64) -> bool;
    fn pull(&self, epoch: u64) -> Option<Block>;
}

// Only render devices appear here, owned by a single worker apartment.
// A fresh snapshot is held through selection. No lookup by label or default.
pub trait Devices {
    type Device;
    type Source: Capture;
    type Sink: Output;
    fn enumerate(&self) -> Result<Vec<(String, Self::Device)>>;
    fn capture(&self, device: &Self::Device) -> Result<Self::Source>;
    fn render(&self, device: &Self::Device) -> Result<Self::Sink>;
    fn clock_us(&self) -> Result<u64>;
}

pub trait Capture {
    fn start(&mut self) -> Result;
    /// Read at most one packet. Timestamp is the first frame's QPC in us.
    fn packet(&mut self, pcm: &mut Vec<i16>) -> Result<Option<u64>>;
    fn close(&mut self) -> Result;
}

impl Audio {
    pub fn new(role: Role, channel: impl Channel + 'static) -> Self {
        Self {
            role,
            panel: Arc::new(Mutex::new(Panel {
                selected: None,
                status: AudioStatus {
                    state: AudioState::Off,
                    snapshot: 0,
                    devices: Vec::new(),
                    muted: true,
                    level: 1,
                    blocks: 0,
                    dropped: 0,
                    underruns: 0,
                    offset_us: None,
                    drift_us: None,
                },
            })),
            channel: Arc::new(channel),
        }
    }

    pub fn status(&self) -> AudioStatus {
        self.panel.lock().unwrap().status.clone()
    }

    pub fn refresh(&self) {
        use AudioState::*;
        let mut panel = self.panel.lock().unwrap();
        let status = &mut panel.status;
        if matches!(status.state, Off | Lost | Failed) && self.channel.link().live {
            status.snapshot += 1;
            status.state = Loading;
        }
    }

    pub fn select(&self, snapshot: u64, index: usize) {
        let mut panel = self.panel.lock().unwrap();
        let status = &mut panel.status;
        if status.state == AudioState::Choosing
            && status.snapshot == snapshot
            && status.devices.get(index).is_some_and(|s| !s.is_empty())
            && self.channel.link().live
            && self.channel.grant(true)
        {
            status.state = AudioState::Waiting;
            status.devices.clear();
            status.muted = true;
            status.blocks = 0;
            status.dropped = 0;
            status.underruns = 0;
            status.offset_us = None;
            status.drift_us = None;
            panel.selected = Some(index);
        }
    }

    pub fn stop(&self) {
        use AudioState::*;
        let mut panel = self.panel.lock().unwrap();
        let status = &mut panel.status;
        if matches!(status.state, Loading | Choosing | Waiting | Active) {
            status.state = Closing;
            status.muted = true;
            status.devices.clear();
            self.channel.grant(false);
        }
    }

    pub fn mute(&self, muted: bool) {
        let mut panel = self.panel.lock().unwrap();
        if self.role == Role::Laptop && panel.status.state == AudioState::Active {
            panel.status.muted = muted;
        }
    }

    pub fn set_level(&self, level: u8) {
        if self.role == Role::Laptop && (1..=5).contains(&level) {
            self.panel.lock().unwrap().status.level = level;
        }
    }

    fn current(&self, epoch: u64) -> bool {
        let link = self.channel.link();
        link.live && link.local && link.epoch == Some(epoch)
    }

    fn finish(&self, result: Result) {
        use AudioState::*;
        let mut panel = self.panel.lock().unwrap();
        panel.selected = None;
        let status = &mut panel.status;
        status.muted = true;
        status.devices.clear();
        self.channel.grant(false);
        status.state = match result {
            Err(Error::CleanupUnconfirmed) => Unconfirmed,
            Err(Error::OutputLost | Error::NoOutput) => Lost,
            Err(_) => Failed,
            Ok(()) => Off,
        };
    }

    /// The caller starts this once on a dedicated thread and joins on exit.
    /// No devices are even enumerated until a local request during Live.
    pub fn run(&self, devices: impl Devices) -> Vec<Mark> {
        use AudioState::*;
        let mut marks = Vec::new();
        loop {
            let link = self.channel.link();
            if link.ended {
                self.stop();
                if self.status().state == Closing {
                    self.finish(Ok(()));
                }
                return marks;
            }
            match self.status().state {
                Loading => self.finish(self.route(&devices, &mut marks)),
                Closing => self.finish(Ok(())),
                _ => std::thread::sleep(Duration::from_millis(5)),
            }
        }
    }

    fn route(&self, devices: &impl Devices, marks: &mut Vec<Mark>) -> Result {
        use AudioState::*;
        if !self.channel.link().live {
            return Ok(());
        }
        let (names, mut snapshot): (Vec<_>, Vec<_>) = devices.enumerate()?.into_iter().unzip();
        let names = labels(names)?;
        {
            let mut panel = self.panel.lock().unwrap();
            if panel.status.state != Loading {
                return Ok(());
            }
            panel.status.devices = names;
            panel.status.state = Choosing;
        }
        let (index, epoch) = loop {
            {
                let panel = self.panel.lock().unwrap();
                let link = self.channel.link();
                if !link.live || panel.status.state == Closing {
                    return Ok(());
                }
                if let Some(index) = panel.selected {
                    if !link.local {
                        return Ok(());
                    }
                    if let Some(epoch) = link.epoch {
                        break (index, epoch);
                    }
                }
            }
            std::thread::sleep(Duration::from_millis(5));
        };
        let device = snapshot.swap_remove(index);
        drop(snapshot);
        if !self.current(epoch) {
            return Ok(());
        }
        match self.role {
            Role::Host => self.send(epoch, devices.capture(&device)?),
            Role::Laptop => self.receive(epoch, devices.render(&device)?, devices, marks),
        }
    }

    fn activate(&self, epoch: u64) -> bool {
        let mut panel = self.panel.lock().unwrap();
        if panel.status.state != AudioState::Waiting || !self.current(epoch) {
            return false;
        }
        panel.status.state = AudioState::Active;
        true
    }
}

// Empty labels stay unselectable, preserving snapshot indices. Avoid
// ambiguity from clipping, duplicates, embedded newlines or bidi controls.
fn labels(mut names: Vec<String>) -> Result<Vec<String>> {
    if names.len() > 64 {
        return Err(Error::Device);
    }
    let keys: Vec<_> = names
        .iter()
        .map(|name| name.trim().to_uppercase())
        .collect();
    for (name, key) in names.iter_mut().zip(&keys) {
        if key.is_empty()
            || keys.iter().filter(|other| *other == key).count() != 1
            || name.encode_utf16().count() > 100
            || name.chars().any(|c| {
                c.is_control()
                    || matches!(c, '\u{061c}' | '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}')
            })
        {
            name.clear();
        }
    }
    if names.iter().all(String::is_empty) {
        return Err(Error::NoOutput);
    }
    Ok(names)
}

#[cfg(test)]
mod tests;
