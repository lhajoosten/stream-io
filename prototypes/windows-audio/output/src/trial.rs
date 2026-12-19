#![forbid(unsafe_code)]

use std::ffi::OsString;
use std::hash::{BuildHasher, RandomState};
use std::time::Duration;
use stream_io_audio_clock::{Block, Playout, SAMPLE_RATE, SAMPLES};

use stream_io_native_session::audio_trial::{
    BLOCKS, CONTENT, Preferences, Receiver, Source, TimedBlock, tone,
};

pub type Packet = [[i16; 2]; SAMPLES];
pub const QUEUE_FRAMES: u32 = 5 * SAMPLES as u32;
const BLOCK_MS: u64 = SAMPLES as u64 * 1000 / SAMPLE_RATE;
const LIMIT: Duration = Duration::from_secs(2);

#[derive(Debug, PartialEq, Eq)]
pub enum Error {
    InvalidChoice,
    NoOutput,
    Session,
    Capture,
    Cancelled,
    OutputLost,
    CleanupUnconfirmed,
    LostUnconfirmed,
    Device,
    Playout,
    Starved,
    Timeout,
    Timing,
}

pub type Result<T = ()> = std::result::Result<T, Error>;

#[derive(Debug, PartialEq, Eq)]
pub enum Mode {
    Single,
    AllowReselection,
}

pub fn mode(mut args: impl Iterator<Item = OsString>) -> Option<Mode> {
    if args.next()? != "--owner-approved" {
        return None;
    }
    match args.next() {
        None => Some(Mode::Single),
        Some(arg) if arg == "--allow-reselection" && args.next().is_none() => {
            Some(Mode::AllowReselection)
        }
        _ => None,
    }
}

pub enum Prompt<'a> {
    Select,
    Confirm {
        gain: u8,
        code: &'a str,
    },
    Reselect {
        lost: bool,
        paired: bool,
    },
    Receive {
        source: Source,
        settings: Preferences,
        code: &'a str,
        repeat: bool,
    },
}

pub trait Console {
    type Device;
    fn enumerate(&mut self) -> Result<Vec<(String, Self::Device)>>;
    fn read(&mut self, prompt: Prompt<'_>) -> Result<String>;
    fn check_cancelled(&self) -> Result;
    fn render(&mut self, device: Self::Device, choice: Choice) -> Result<Finished>;
}

// A fresh prompt guards against queued commands, not hostile input.
pub fn challenge() -> String {
    format!("{:08x}", RandomState::new().hash_one(()) as u32)
}

// Only the gain and outcome cross the boundary between trials. Never reuse
// a snapshot, endpoint index or selection command after returning.
fn attempt(console: &mut impl Console, required_gain: Option<u8>) -> Result<(u8, Finished)> {
    console.check_cancelled()?;
    let (names, mut devices): (Vec<_>, Vec<_>) = console.enumerate()?.into_iter().unzip();
    let choice = if let Some(gain) = required_gain {
        confirm_gain(console, gain, &names)?
    } else {
        select(&console.read(Prompt::Select)?, &names)?
    };
    let gain = choice.gain;
    console.check_cancelled()?;
    let finished = console.render(devices.swap_remove(choice.index), choice)?;
    Ok((gain, finished))
}

fn confirm_gain(console: &mut impl Console, gain: u8, names: &[String]) -> Result<Choice> {
    let code = challenge();
    let line = console.read(Prompt::Confirm { gain, code: &code })?;
    if line.trim() == "q" {
        return Err(Error::Cancelled);
    }
    let command = line
        .strip_prefix(&code)
        .and_then(|rest| rest.strip_prefix(' '))
        .ok_or(Error::InvalidChoice)?;
    let choice = select(command, names)?;
    if choice.gain != gain {
        return Err(Error::InvalidChoice);
    }
    Ok(choice)
}

pub fn run(console: &mut impl Console, mode: Mode) -> Result {
    let (gain, first) = attempt(console, None)?;
    if mode == Mode::Single {
        return first.result();
    }
    first.cleanup.map_err(|_| Error::CleanupUnconfirmed)?;
    let lost = match first.playback {
        Ok(()) => false,
        Err(Error::OutputLost) => true,
        Err(error) => return Err(error),
    };
    console.check_cancelled()?;
    match console
        .read(Prompt::Reselect {
            lost,
            paired: false,
        })?
        .trim()
    {
        "q" => first.playback,
        "reselect" => attempt(console, Some(gain))?.1.result(),
        _ => Err(Error::InvalidChoice),
    }
}

#[derive(Debug, PartialEq, Eq)]
pub struct Choice {
    pub index: usize,
    pub gain: u8,
}

pub fn output_index(number: &str, names: &[String]) -> Result<usize> {
    let index = number
        .parse::<usize>()
        .ok()
        .and_then(|n| n.checked_sub(1))
        .ok_or(Error::InvalidChoice)?;
    let name = names.get(index).ok_or(Error::InvalidChoice)?;
    if name.trim().is_empty() || names.iter().filter(|other| *other == name).count() != 1 {
        return Err(Error::InvalidChoice);
    }
    Ok(index)
}

fn select(line: &str, names: &[String]) -> Result<Choice> {
    let mut fields = line.split_ascii_whitespace();
    let number = match fields.next() {
        Some("q") => return Err(Error::Cancelled),
        Some(number) => number,
        None => return Err(Error::InvalidChoice),
    };
    let index = output_index(number, names)?;
    let gain = match (fields.next(), fields.next()) {
        (Some("mute"), None) => 0,
        (Some("level"), Some(value)) => match value.parse::<u8>() {
            Ok(level @ 1..=5) => level,
            _ => return Err(Error::InvalidChoice),
        },
        _ => return Err(Error::InvalidChoice),
    };
    if fields.next().is_some() {
        return Err(Error::InvalidChoice);
    }
    Ok(Choice { index, gain })
}

// A fresh shared stream. Exactly one owner writes, stops, resets and drops it.
pub trait Output {
    fn write(&mut self, packet: &Packet) -> Result;
    fn start(&mut self) -> Result;
    fn pending(&mut self) -> Result<u32>;
    fn stop(&mut self) -> Result;
    fn reset(&mut self) -> Result;
}

fn packet(audio: &mut Playout, block: usize, gain: u8, input: TimedBlock) -> Result<Packet> {
    let TimedBlock { pts, pcm } = input;
    // The strict one-block pull protocol permits no gaps or reorder. Never
    // relabel a late or future sample with the current submission position.
    if pts != (block * SAMPLES) as u64 {
        return Err(Error::Timing);
    }
    audio.push(Block { pts, pcm }).map_err(|_| Error::Playout)?;
    audio.set_muted(gain == 0 || !CONTENT.contains(&block));
    let mono = audio.render().map_err(|_| Error::Playout)?;
    Ok(mono.pcm.map(|s| [s, s]))
}

// Output loss alone is insufficient to offer recovery. Stop or Reset
// can also fail, even if an earlier error takes precedence for reporting.
pub struct Finished {
    playback: Result,
    cleanup: Result,
}

impl Finished {
    pub fn result(self) -> Result {
        self.playback.and(self.cleanup)
    }

    pub fn confirmed(self) -> Result {
        if self.cleanup.is_err() {
            return Err(if self.playback == Err(Error::OutputLost) {
                Error::LostUnconfirmed
            } else {
                Error::CleanupUnconfirmed
            });
        }
        self.playback
    }
}

pub fn play(
    output: impl Output,
    choice: Choice,
    elapsed: impl FnMut() -> Result<Duration>,
    wait: impl FnMut(),
) -> Finished {
    play_from(output, choice, elapsed, wait, |index| {
        Ok(TimedBlock {
            pts: (index * SAMPLES) as u64,
            pcm: tone(index),
        })
    })
}

// Compare device consumption (submitted minus padding) to a local media
// clock. A shared buffer can advance in bursts. Allow 20 ms of skew.
// This is a starvation/drift guard, not a physical A/V offset measurement.
fn check_clock(elapsed: Duration, submitted: usize, pending: u32) -> Result {
    let expected = elapsed.as_nanos() * u128::from(SAMPLE_RATE) / 1_000_000_000;
    let consumed = (submitted * SAMPLES) as u128 - u128::from(pending);
    if consumed.abs_diff(expected) > u128::from(SAMPLE_RATE / 50) {
        return Err(Error::Timing);
    }
    Ok(())
}

// Consumes the single-use grant. On any failure release the connection
// before control can return to a selection prompt.
pub fn play_received(
    mut receiver: Receiver<'_>,
    output: impl Output,
    choice: Choice,
    elapsed: impl FnMut() -> Result<Duration>,
    wait: impl FnMut(),
) -> Result {
    play_from(output, choice, elapsed, wait, |_| {
        receiver.pull_timed().map_err(|_| Error::Session)
    })
    .confirmed()?;
    receiver.finish().map_err(|_| Error::Session)
}

pub fn play_from(
    mut output: impl Output,
    choice: Choice,
    mut elapsed: impl FnMut() -> Result<Duration>,
    mut wait: impl FnMut(),
    mut pull: impl FnMut(usize) -> Result<TimedBlock>,
) -> Finished {
    let mut audio = Playout::default();
    let mut check = || {
        let now = elapsed()?;
        if now >= LIMIT {
            return Err(Error::Timeout);
        }
        Ok(now)
    };
    let run = (|| {
        audio.approve().map_err(|_| Error::Playout)?;
        audio.set_volume(choice.gain).map_err(|_| Error::Playout)?;
        audio.resume_at(0).map_err(|_| Error::Playout)?;

        // Prime only with muted frames. Cap application writes at 50 ms
        // even if the device offers a larger shared buffer.
        let mut submitted = 0;
        while submitted < QUEUE_FRAMES as usize / SAMPLES {
            check()?;
            let pcm = pull(submitted)?;
            check()?;
            output.write(&packet(&mut audio, submitted, choice.gain, pcm)?)?;
            submitted += 1;
        }
        let started = check()?;
        output.start()?;
        loop {
            check()?;
            let pending = output.pending()?;
            let now = check()?;
            if pending > QUEUE_FRAMES {
                return Err(Error::Device);
            }
            if pending == 0 {
                return if submitted == BLOCKS {
                    Ok(())
                } else {
                    Err(Error::Starved)
                };
            }
            check_clock(
                now.checked_sub(started).ok_or(Error::Timing)?,
                submitted,
                pending,
            )?;
            if submitted == BLOCKS || QUEUE_FRAMES - pending < SAMPLES as u32 {
                wait();
                continue;
            }
            let pcm = pull(submitted)?;
            // A network wait can cross the deadline or consume all padding.
            // Check again before queueing, even on a muted stream.
            let now = check()?;
            if now >= started + Duration::from_millis(submitted as u64 * BLOCK_MS) {
                return Err(Error::Starved);
            }
            output.write(&packet(&mut audio, submitted, choice.gain, pcm)?)?;
            submitted += 1;
        }
    })();
    audio.disconnect();
    // Try both operations even after failure, then release the stream.
    let cleanup = output.stop().and(output.reset());
    drop(output);
    Finished {
        playback: run,
        cleanup,
    }
}

#[cfg(test)]
mod tests;
