//! Single-owner playout for a synthetic, already-decoded mono stream.
#![forbid(unsafe_code)]

use std::collections::VecDeque;

pub const SAMPLE_RATE: u64 = 48_000;
pub const SAMPLES: usize = 480;
pub const CAPACITY: usize = 4;
const STEP: u64 = SAMPLES as u64;

pub struct Block {
    /// Media timestamp of the first sample, in 48 kHz ticks.
    pub pts: u64,
    pub pcm: [i16; SAMPLES],
}

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum State {
    HostDisabled,
    NoOutput,
    PlaybackFailed,
    Running,
    Disconnected,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Error {
    InvalidState,
    InvalidVolume,
    InvalidTimestamp,
    Overrun,
}

#[derive(Debug, Default, PartialEq, Eq, Clone, Copy)]
pub struct Counters {
    pub underruns: u64,
    pub overruns: u64,
    pub high_water: usize,
}

pub struct Playout {
    state: State,
    muted: bool,
    volume: u8,
    next: u64,
    queue: VecDeque<Block>,
    counters: Counters,
}

impl Default for Playout {
    fn default() -> Self {
        Self {
            state: State::HostDisabled,
            muted: true,
            volume: 100,
            next: 0,
            queue: VecDeque::new(),
            counters: Counters::default(),
        }
    }
}

impl Playout {
    pub fn state(&self) -> State {
        self.state
    }

    pub fn muted(&self) -> bool {
        self.muted
    }

    pub fn set_muted(&mut self, muted: bool) {
        self.muted = muted;
    }

    pub fn set_volume(&mut self, percent: u8) -> Result<(), Error> {
        if percent > 100 {
            return Err(Error::InvalidVolume);
        }
        self.volume = percent;
        Ok(())
    }

    pub fn counters(&self) -> Counters {
        self.counters
    }

    pub fn queued(&self) -> usize {
        self.queue.len()
    }

    /// Models a separate, explicit grant for this synthetic session only.
    pub fn approve(&mut self) -> Result<(), Error> {
        if self.state != State::HostDisabled {
            return Err(Error::InvalidState);
        }
        self.state = State::NoOutput;
        Ok(())
    }

    /// Explicit local output selection. Re-anchor to the current media timeline.
    pub fn resume_at(&mut self, pts: u64) -> Result<(), Error> {
        if !matches!(self.state, State::NoOutput | State::PlaybackFailed) {
            return Err(Error::InvalidState);
        }
        pts.checked_add(STEP).ok_or(Error::InvalidTimestamp)?;
        self.next = pts;
        self.queue = VecDeque::with_capacity(CAPACITY);
        self.state = State::Running;
        Ok(())
    }

    /// Accept ordered blocks within the next 40 ms. Drop the incoming block
    /// on overflow, preserving the earlier samples closest to their deadline.
    pub fn push(&mut self, block: Block) -> Result<(), Error> {
        if self.state != State::Running {
            return Err(Error::InvalidState);
        }
        let ahead = block
            .pts
            .checked_sub(self.next)
            .ok_or(Error::InvalidTimestamp)?;
        if !ahead.is_multiple_of(STEP)
            || block.pts.checked_add(STEP).is_none()
            || self.queue.back().is_some_and(|last| last.pts >= block.pts)
        {
            return Err(Error::InvalidTimestamp);
        }
        if ahead >= STEP * CAPACITY as u64 {
            self.counters.overruns += 1;
            return Err(Error::Overrun);
        }
        self.queue.push_back(block);
        self.counters.high_water = self.counters.high_water.max(self.queue.len());
        Ok(())
    }

    /// One callback consumes exactly one slot, including intentional silence.
    pub fn render(&mut self) -> Result<Block, Error> {
        if self.state != State::Running {
            return Err(Error::InvalidState);
        }
        let pts = self.next;
        let Some(next) = pts.checked_add(STEP) else {
            self.playback_failed();
            return Err(Error::InvalidTimestamp);
        };
        self.next = next;
        let Some(mut block) = self.queue.pop_front_if(|front| front.pts == pts) else {
            self.counters.underruns += 1;
            return Ok(Block {
                pts,
                pcm: [0; SAMPLES],
            });
        };
        if self.muted {
            block.pcm.fill(0);
        } else if self.volume != 100 {
            for sample in &mut block.pcm {
                *sample = (i32::from(*sample) * i32::from(self.volume) / 100) as i16;
            }
        }
        Ok(block)
    }

    pub fn output_lost(&mut self) {
        if self.state == State::Running {
            self.stop(State::NoOutput);
        }
    }

    pub fn playback_failed(&mut self) {
        if self.state == State::Running {
            self.stop(State::PlaybackFailed);
        }
    }

    pub fn disconnect(&mut self) {
        self.stop(State::Disconnected);
    }

    fn stop(&mut self, state: State) {
        self.queue = VecDeque::new();
        self.next = 0;
        self.state = state;
    }
}
