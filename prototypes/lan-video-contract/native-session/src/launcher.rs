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

    fn parse(mut args: impl Iterator<Item = OsString>) -> Option<Self> {
        let (mut laptop, mut decoder, mut fixture, mut index) = (None, None, None, None);
        let mut windowed = false;
        while let Some(flag) = args.next() {
            match flag.to_str()? {
                "--laptop" if laptop.is_none() => laptop = Some(args.next()?),
                "--decoder" if decoder.is_none() => decoder = Some(args.next()?),
                "--fixture-dir" if fixture.is_none() => fixture = Some(args.next()?),
                "--adapter-index" if index.is_none() => index = Some(args.next()?),
                "--windowed" if !windowed => windowed = true,
                _ => return None,
            }
        }
        let index = index?;
        let digits = index.to_str()?;
        if digits.len() > 10 || !digits.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        let adapter = digits.parse::<u32>().ok()?;
        let mut receiver = Command::new(checked(laptop?.into(), Some("stream-io-setup-test.exe"))?);
        let mut decoder = Command::new(checked(decoder?.into(), Some("video-decode.exe"))?);
        let fixture = PathBuf::from(fixture?);
        for name in ["synthetic-60.csv", "synthetic-60.h264"] {
            checked(fixture.join(name), Some(name))?;
        }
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
