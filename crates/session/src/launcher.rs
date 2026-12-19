//! One bounded, explicitly requested setup attempt. No free-form child commands.
use std::{ffi::OsString, path::PathBuf, process::Command, time::Duration};

mod diagnostics;
mod report;
mod supervisor;
#[cfg(test)]
mod tests;
mod window;
pub use report::Report;
pub use window::{Snapshot, Window};

const WATCHDOG: Duration = Duration::from_secs(120);

use crate::local::checked;
#[cfg(all(windows, not(feature = "loopback-fixture")))]
use crate::local::local;

pub struct Trial {
    receiver: Command,
    decoder: Command,
    windowed: bool,
}

impl Trial {
    /// Parse only this process's native arguments. Revalidate on every run.
    pub fn from_owner_args() -> Option<Self> {
        if cfg!(all(windows, not(feature = "loopback-fixture"))) {
            Self::parse(std::env::args_os().skip(1))
        } else {
            None
        }
    }

    pub fn run(self, cancelled: impl FnMut() -> bool) -> Report {
        supervisor::run(self, WATCHDOG, cancelled, |_| {})
    }

    fn parse(args: impl Iterator<Item = OsString>) -> Option<Self> {
        let ParsedArgs {
            laptop,
            decoder,
            fixture,
            index,
            windowed,
        } = parse_args(args)?;
        let adapter = parse_adapter(index?)?;
        let mut receiver = Command::new(checked(laptop?.into(), Some("stream-io-setup-test.exe"))?);
        let mut decoder = Command::new(checked(decoder?.into(), Some("video-decode.exe"))?);
        let fixture = checked_fixture(fixture?)?;
        // Only the existing owner command can prompt, open the paired
        // connection and verify the pins. Never pass a fixture profile.
        receiver.arg("laptop").arg(checked(fixture, None)?);
        decoder
            .arg(if windowed {
                "--show-received-window60"
            } else {
                "--show-received60"
            })
            .arg(adapter.to_string());
        Some(Self {
            receiver,
            decoder,
            windowed,
        })
    }
}

struct ParsedArgs {
    laptop: Option<OsString>,
    decoder: Option<OsString>,
    fixture: Option<OsString>,
    index: Option<OsString>,
    windowed: bool,
}

fn checked_fixture(fixture: OsString) -> Option<PathBuf> {
    let fixture = PathBuf::from(fixture);
    for name in ["synthetic-60.csv", "synthetic-60.h264"] {
        checked(fixture.join(name), Some(name))?;
    }
    Some(fixture)
}

fn parse_adapter(index: OsString) -> Option<u32> {
    let digits = index.to_str()?;
    if digits.len() > 10 || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    digits.parse().ok()
}

fn parse_args(mut args: impl Iterator<Item = OsString>) -> Option<ParsedArgs> {
    let mut parsed = ParsedArgs {
        laptop: None,
        decoder: None,
        fixture: None,
        index: None,
        windowed: false,
    };
    while let Some(flag) = args.next() {
        parsed.accept(flag, &mut args)?;
    }
    Some(parsed)
}

impl ParsedArgs {
    fn accept(&mut self, flag: OsString, args: &mut impl Iterator<Item = OsString>) -> Option<()> {
        match flag.to_str()? {
            "--laptop" => set_once(&mut self.laptop, args),
            "--decoder" => set_once(&mut self.decoder, args),
            "--fixture-dir" => set_once(&mut self.fixture, args),
            "--adapter-index" => set_once(&mut self.index, args),
            "--windowed" if !self.windowed => {
                self.windowed = true;
                Some(())
            }
            _ => None,
        }
    }
}

fn set_once(slot: &mut Option<OsString>, args: &mut impl Iterator<Item = OsString>) -> Option<()> {
    if slot.is_some() {
        return None;
    }
    *slot = Some(args.next()?);
    Some(())
}
