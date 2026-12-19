#![forbid(unsafe_code)]

use crate::trial::{self, Choice, Console, Error, Prompt, Result, challenge, output_index};
use std::ffi::OsString;
use std::path::PathBuf;
use stream_io_native_session::audio_trial::{Mono, Preferences, Source};

#[derive(Debug, PartialEq, Eq)]
pub enum Mode {
    Send(Source, PathBuf),
    Receive(Source, PathBuf, trial::Mode),
}

pub fn mode(mut args: impl Iterator<Item = OsString>) -> Option<Mode> {
    if args.next()? != "--owner-approved" {
        return None;
    }
    let flag = args.next()?;
    let dir = args.next()?;
    if dir.is_empty() || dir == "--allow-reselection" {
        return None;
    }
    let mode = reselection_mode(&mut args)?;
    transfer_mode(flag.to_str()?, dir.into(), mode)
}

fn transfer_mode(flag: &str, dir: PathBuf, mode: trial::Mode) -> Option<Mode> {
    Some(match flag {
        "--send-tone" if mode == trial::Mode::Single => Mode::Send(Source::Tone, dir),
        "--share-system-playback" if mode == trial::Mode::Single => {
            Mode::Send(Source::SystemPlayback, dir)
        }
        "--receive-tone" => Mode::Receive(Source::Tone, dir, mode),
        "--receive-system-playback" => Mode::Receive(Source::SystemPlayback, dir, mode),
        _ => return None,
    })
}

fn reselection_mode(args: &mut impl Iterator<Item = OsString>) -> Option<trial::Mode> {
    match args.next() {
        None => Some(trial::Mode::Single),
        Some(arg) if arg == "--allow-reselection" && args.next().is_none() => {
            Some(trial::Mode::AllowReselection)
        }
        _ => None,
    }
}

pub fn approve_share(line: &str, code: &str, names: &[String]) -> Result<usize> {
    let mut words = line.split_ascii_whitespace();
    match (words.next(), words.next(), words.next(), words.next()) {
        (Some(input), Some("share"), Some(number), None) if input == code => {
            output_index(number, names)
        }
        _ => Err(Error::InvalidChoice),
    }
}

// Saved volume is never consent. Every fresh list requires a typed
// confirmation, including the decision to play with sound.
fn choose(
    line: &str,
    code: &str,
    names: &[String],
    mut settings: Preferences,
    repeat: bool,
) -> Result<(Choice, Preferences)> {
    let mut words = line.split_ascii_whitespace();
    if words.next() != Some(code) {
        return Err(Error::InvalidChoice);
    }
    let index = output_index(words.next().ok_or(Error::InvalidChoice)?, names)?;
    apply_selection(&mut settings, repeat, words.next(), words.next())?;
    if words.next().is_some() {
        return Err(Error::InvalidChoice);
    }
    let gain = if settings.muted { 0 } else { settings.level };
    Ok((Choice { index, gain }, settings))
}

fn apply_selection(
    settings: &mut Preferences,
    repeat: bool,
    action: Option<&str>,
    value: Option<&str>,
) -> Result {
    match (action, value) {
        (Some("mute"), None) => settings.muted = true,
        (Some("unmute"), None) if !repeat => settings.muted = false,
        (Some("saved"), None) if !repeat => {}
        (Some("keep"), None) if repeat => {}
        (Some("level"), Some(value)) if !repeat => {
            settings.level = value
                .parse::<u8>()
                .ok()
                .filter(|n| (1..=5).contains(n))
                .ok_or(Error::InvalidChoice)?;
            settings.muted = false;
        }
        _ => return Err(Error::InvalidChoice),
    }
    Ok(())
}

// A transfer owns its device and one grant. It must close both and
// confirm cleanup before returning success or recoverable output loss.
pub fn receive<C: Console>(
    console: &mut C,
    source: Source,
    mode: trial::Mode,
    mut settings: Preferences,
    mut transfer: impl FnMut(&mut C, C::Device, Choice, Preferences) -> Result,
) -> Result {
    let mut repeat = false;
    loop {
        console.check_cancelled()?;
        let (names, mut devices): (Vec<_>, Vec<_>) = console.enumerate()?.into_iter().unzip();
        if devices.is_empty() {
            return Err(Error::NoOutput);
        }
        let code = challenge();
        let line = console.read(Prompt::Receive {
            source,
            settings,
            code: &code,
            repeat,
        })?;
        if line.trim() == "q" {
            return Err(Error::Cancelled);
        }
        // Carry the current selection even if storage failed. A change of
        // route can preserve the level or mute it, never raise it or unmute.
        let (choice, selected) = choose(&line, &code, &names, settings, repeat)?;
        settings = selected;
        let device = devices.swap_remove(choice.index);
        drop(devices);
        drop(names);
        console.check_cancelled()?;
        let result = transfer(console, device, choice, settings);
        if repeat || mode == trial::Mode::Single {
            return result;
        }
        let lost = match result {
            Ok(()) => false,
            Err(Error::OutputLost) => true,
            Err(error) => return Err(error),
        };
        console.check_cancelled()?;
        match console
            .read(Prompt::Reselect { lost, paired: true })?
            .trim()
        {
            "q" => return result,
            "reselect" => repeat = true,
            _ => return Err(Error::InvalidChoice),
        }
    }
}

// Capture packets need not be multiples of 10 ms. Retain at most one
// bounded native packet plus the block being assembled, then fail closed
// on starvation, discontinuity or oversize, without returning partial PCM.
#[derive(Default)]
pub struct Capture {
    samples: Vec<i16>,
    start: usize,
}

pub const MAX_PACKET: usize = 2400;

impl Capture {
    pub fn block(&mut self, mut packet: impl FnMut(&mut Vec<i16>) -> Result) -> Result<Mono> {
        let mut output = [0; 480];
        let mut cursor = 0;
        while cursor < output.len() {
            if self.start == self.samples.len() {
                self.samples.clear();
                self.start = 0;
                packet(&mut self.samples)?;
                if !(1..=MAX_PACKET).contains(&self.samples.len()) {
                    return Err(Error::Capture);
                }
            }
            let count = (output.len() - cursor).min(self.samples.len() - self.start);
            output[cursor..cursor + count]
                .copy_from_slice(&self.samples[self.start..self.start + count]);
            cursor += count;
            self.start += count;
        }
        Ok(output)
    }
}

pub fn downmix(left: i16, right: i16) -> i16 {
    ((i32::from(left) + i32::from(right)) / 2) as i16
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flags_are_distinct_and_exact() {
        let parse = |s: &str| mode(s.split_ascii_whitespace().map(OsString::from));
        assert_eq!(
            parse("--owner-approved --share-system-playback DIR"),
            Some(Mode::Send(Source::SystemPlayback, "DIR".into()))
        );
        assert_eq!(
            parse("--owner-approved --receive-tone DIR"),
            Some(Mode::Receive(
                Source::Tone,
                "DIR".into(),
                trial::Mode::Single
            ))
        );
        assert_eq!(
            parse("--owner-approved --receive-system-playback DIR --allow-reselection"),
            Some(Mode::Receive(
                Source::SystemPlayback,
                "DIR".into(),
                trial::Mode::AllowReselection
            ))
        );
        for args in [
            "--owner-approved --receive-tone --allow-reselection",
            "--owner-approved --send-tone DIR --allow-reselection",
            "--owner-approved --share-system-playback DIR --allow-reselection",
            "--owner-approved --receive-tone DIR --allow-reselection extra",
            "--share-system-playback DIR",
            "--owner-approved --send-tone",
            "--owner-approved --receive-tone DIR extra",
            "--owner-approved --default DIR",
        ] {
            assert_eq!(parse(args), None);
        }
    }

    #[test]
    fn host_confirmation_is_snapshot_specific_and_separate_from_the_laptop() {
        let names = ["A", "B", "A"].map(String::from);
        assert_eq!(approve_share("abc share 2", "abc", &names), Ok(1));
        for line in [
            "wrong share 2",
            "abc share 1",
            "abc 2 mute",
            "abc share 2 extra",
            "share 2",
        ] {
            assert_eq!(
                approve_share(line, "abc", &names),
                Err(Error::InvalidChoice)
            );
        }
    }

    #[test]
    fn mute_preserves_level_and_every_launch_requires_a_fresh_choice() {
        let names = ["A", "B"].map(String::from);
        let select = |line, saved| choose(line, "new", &names, saved, false);
        let (choice, loud) = select("new 2 level 4", Preferences::default()).unwrap();
        assert_eq!(choice, Choice { index: 1, gain: 4 });
        let (choice, quiet) = select("new 2 mute", loud).unwrap();
        assert_eq!(choice.gain, 0);
        assert_eq!(
            quiet,
            Preferences {
                level: 4,
                muted: true
            }
        );
        assert_eq!(select("new 1 saved", quiet).unwrap().0.gain, 0);
        assert_eq!(select("new 1 unmute", quiet).unwrap().0.gain, 4);
        for line in [
            "old 2 saved",
            "new 2",
            "new 2 level 0",
            "new 2 level 6",
            "new 2 mute extra",
            "new 1 share",
            "new 1 keep",
        ] {
            assert!(select(line, loud).is_err());
        }
    }

    #[test]
    fn mock_capture_reblocks_bounded_packets_and_propagates_loss() {
        let mut buffer = Capture::default();
        let mut start = 0;
        for i in 0..3 {
            let got = buffer
                .block(|packet| {
                    packet.extend(start..start + 360);
                    start += 360;
                    Ok(())
                })
                .unwrap();
            assert_eq!(got, std::array::from_fn(|j| i * 480 + j as i16));
        }
        assert_eq!(
            buffer.block(|_| Err(Error::OutputLost)),
            Err(Error::OutputLost)
        );
        for size in [0, MAX_PACKET + 1] {
            assert_eq!(
                buffer.block(|packet| {
                    packet.resize(size, 0);
                    Ok(())
                }),
                Err(Error::Capture)
            );
        }
        assert_eq!(downmix(i16::MAX, i16::MAX), i16::MAX);
        assert_eq!(downmix(i16::MIN, i16::MIN), i16::MIN);
        assert_eq!(downmix(1000, -1000), 0);
    }
}
