#![forbid(unsafe_code)]

use std::ffi::OsString;
use std::hash::{BuildHasher, RandomState};
use std::time::Duration;
use stream_io_audio_clock::{Block, Playout, SAMPLE_RATE, SAMPLES};

pub type Packet = [[i16; 2]; SAMPLES];
pub const QUEUE_FRAMES: u32 = 5 * SAMPLES as u32;
const BLOCKS: usize = 80;
const TONE: std::ops::Range<usize> = 10..70;
const LIMIT: Duration = Duration::from_secs(2);

#[derive(Debug, PartialEq, Eq)]
pub enum Error {
    InvalidChoice,
    Cancelled,
    OutputLost,
    CleanupUnconfirmed,
    Device,
    Playout,
    Starved,
    Timeout,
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
    Confirm { gain: u8, code: &'a str },
    Reselect { lost: bool },
}

pub trait Console {
    type Device;
    fn enumerate(&mut self) -> Result<Vec<(String, Self::Device)>>;
    fn read(&mut self, prompt: Prompt<'_>) -> Result<String>;
    fn check_cancelled(&self) -> Result;
    fn render(&mut self, device: Self::Device, choice: Choice) -> Result<Finished>;
}

// Only the gain and outcome cross the boundary between trials. Never reuse
// a snapshot, endpoint index or selection command after returning.
fn attempt(console: &mut impl Console, required_gain: Option<u8>) -> Result<(u8, Finished)> {
    console.check_cancelled()?;
    let (names, mut devices): (Vec<_>, Vec<_>) = console.enumerate()?.into_iter().unzip();
    let choice = if let Some(gain) = required_gain {
        // Generate only after refresh and accept once for this snapshot.
        // This guards against queued commands. It provides no authentication.
        let code = format!("{:08x}", RandomState::new().hash_one(()) as u32);
        let line = console.read(Prompt::Confirm { gain, code: &code })?;
        if line.trim() == "q" {
            return Err(Error::Cancelled);
        }
        let command = line
            .strip_prefix(&code)
            .and_then(|rest| rest.strip_prefix(' '))
            .ok_or(Error::InvalidChoice)?;
        let choice = select(command, &names)?;
        if choice.gain != gain {
            return Err(Error::InvalidChoice);
        }
        choice
    } else {
        select(&console.read(Prompt::Select)?, &names)?
    };
    let gain = choice.gain;
    console.check_cancelled()?;
    let finished = console.render(devices.swap_remove(choice.index), choice)?;
    Ok((gain, finished))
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
    match console.read(Prompt::Reselect { lost })?.trim() {
        "q" => first.playback,
        "reselect" => attempt(console, Some(gain))?.1.result(),
        _ => Err(Error::InvalidChoice),
    }
}

#[derive(Debug, PartialEq, Eq)]
pub struct Choice {
    index: usize,
    gain: u8,
}

fn select(line: &str, names: &[String]) -> Result<Choice> {
    let mut fields = line.split_ascii_whitespace();
    let number = match fields.next() {
        Some("q") => return Err(Error::Cancelled),
        Some(number) => number,
        None => return Err(Error::InvalidChoice),
    };
    let index = number
        .parse::<usize>()
        .ok()
        .and_then(|n| n.checked_sub(1))
        .ok_or(Error::InvalidChoice)?;
    let name = names.get(index).ok_or(Error::InvalidChoice)?;
    if name.trim().is_empty() || names.iter().filter(|other| *other == name).count() != 1 {
        return Err(Error::InvalidChoice);
    }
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

fn packet(audio: &mut Playout, block: usize, gain: u8) -> Result<Packet> {
    let pts = (block * SAMPLES) as u64;
    let pcm = std::array::from_fn(|i| {
        // 500 Hz. Fade each edge over one block and leave gain to Playout.
        let phase = std::f32::consts::TAU * 500.0 * i as f32 / SAMPLE_RATE as f32;
        let fade = match block {
            b if b == TONE.start => i,
            b if b == TONE.end - 1 => SAMPLES - 1 - i,
            _ => SAMPLES,
        };
        (phase.sin() * 10_000.0 * fade as f32 / SAMPLES as f32) as i16
    });
    audio.push(Block { pts, pcm }).map_err(|_| Error::Playout)?;
    audio.set_muted(gain == 0 || !TONE.contains(&block));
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
    fn result(self) -> Result {
        self.playback.and(self.cleanup)
    }
}

pub fn play(
    mut output: impl Output,
    choice: Choice,
    mut elapsed: impl FnMut() -> Result<Duration>,
    mut wait: impl FnMut(),
) -> Finished {
    let mut audio = Playout::default();
    let mut check = || {
        if elapsed()? >= LIMIT {
            return Err(Error::Timeout);
        }
        Ok(())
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
            output.write(&packet(&mut audio, submitted, choice.gain)?)?;
            submitted += 1;
        }
        check()?;
        output.start()?;
        loop {
            check()?;
            let pending = output.pending()?;
            check()?;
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
            if submitted == BLOCKS || QUEUE_FRAMES - pending < SAMPLES as u32 {
                wait();
                continue;
            }
            output.write(&packet(&mut audio, submitted, choice.gain)?)?;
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
