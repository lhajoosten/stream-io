use super::{Profile, Result, Role};
use crate::{local, policy};
use ring::digest::{Context, SHA256};
use std::{
    fs::File,
    io::Read,
    path::PathBuf,
    process::{Command, Stdio},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Preset {
    Balanced,
    LowLatency,
    HighQuality,
}

impl Preset {
    pub fn name(self) -> &'static str {
        match self {
            Self::Balanced => "Balanced",
            Self::LowLatency => "Low Latency",
            Self::HighQuality => "High Quality",
        }
    }
    pub fn bps(self) -> u32 {
        match self {
            Self::Balanced => 8_000_000,
            Self::LowLatency => 5_000_000,
            Self::HighQuality => 12_000_000,
        }
    }
    // A different opening for every request. In particular OPEN, V601 and
    // V610 cannot acknowledge any live trial.
    pub(super) fn opening(self) -> &'static [u8; 4] {
        match self {
            Self::Balanced => b"L008",
            Self::LowLatency => b"L005",
            Self::HighQuality => b"L012",
        }
    }
}

impl std::str::FromStr for Preset {
    type Err = &'static str;
    fn from_str(name: &str) -> std::result::Result<Self, Self::Err> {
        [Self::Balanced, Self::LowLatency, Self::HighQuality]
            .into_iter()
            .find(|p| p.name() == name)
            .ok_or("unsupported preset")
    }
}

pub struct Request {
    pub role: Role,
    pub adapter: u32,
    /// None means explicitly restore the last locally saved request.
    pub preset: Option<Preset>,
    pub executable: PathBuf,
    pub expected_sha256: [u8; 32],
    pub save_working: bool,
    #[cfg(feature = "loopback-fixture")]
    pub fixture: PathBuf,
}

const QUALITY: &str = "live.quality";

fn preference(profile: &Profile, preset: Preset) -> Vec<u8> {
    let mut data = [preset.opening().as_slice(), &profile.binding()].concat();
    data.extend(policy::sha256(&data));
    data
}

fn restore(profile: &Profile) -> Result<Preset> {
    let data = crate::read(&profile.dir, QUALITY)?;
    [Preset::Balanced, Preset::LowLatency, Preset::HighQuality]
        .into_iter()
        .find(|&p| preference(profile, p) == data)
        .ok_or("no saved preset for current pair".into())
}

pub(super) fn save(profile: &Profile, preset: Preset) -> Result<()> {
    profile.try_authorized(|| {
        policy::replace(
            &profile.dir,
            "live.quality.next",
            QUALITY,
            &preference(profile, preset),
        )
    })
}

pub(super) struct Approved {
    pub request: Request,
    pub preset: Preset,
    pub dir: PathBuf,
    pub binding: [u8; 32],
}

fn directory(_request: &Request) -> Result<PathBuf> {
    #[cfg(feature = "loopback-fixture")]
    return Ok(_request.fixture.clone());
    #[cfg(all(windows, not(feature = "loopback-fixture")))]
    return crate::desktop::directory();
    #[cfg(not(any(windows, feature = "loopback-fixture")))]
    Err("requires Windows".into())
}

impl Request {
    pub(super) fn approve(self) -> Result<Approved> {
        if self.role == Role::Host && (self.preset.is_none() || self.save_working) {
            return Err("only a laptop can save or restore a preset".into());
        }
        let dir = directory(&self)?;
        let profile = Profile::load(&dir, self.role)?;
        let preset = profile.try_authorized(|| match self.preset {
            Some(p) => Ok(p),
            None => restore(&profile),
        })?;
        let binding = profile.binding();
        #[cfg(all(windows, not(feature = "loopback-fixture")))]
        {
            let action = if self.role == Role::Host {
                "Listen for up to 60 seconds, then generate, encode and send moving test pictures to the paired laptop"
            } else {
                "Connect to the paired PC, decode and show moving test pictures"
            };
            let tradeoff = match preset {
                Preset::Balanced => "Medium bandwidth.",
                Preset::LowLatency => {
                    "Less bandwidth. Fine detail may suffer. Delay is unverified."
                }
                Preset::HighQuality => "More bandwidth for detail. May congest this link.",
            };
            let save = if self.save_working {
                " Save this request locally only on success."
            } else {
                ""
            };
            let digest: String = self
                .expected_sha256
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect();
            let prompt = format!(
                "{action} once?\n\nRequest 1080p60 · {} · {} bps · adapter {}. {tradeoff}{save}\n\nUp to 900 synthetic ticks. No desktop, audio or remote input. Use Stop in the setup window or Ctrl+C in the console.\n\nOnly approve the reviewed local executable with SHA-256\n{digest}",
                preset.name(),
                preset.bps(),
                self.adapter
            );
            if !crate::desktop::confirm(&prompt) {
                return Err("declined".into());
            }
        }
        Ok(Approved {
            request: self,
            preset,
            dir,
            binding,
        })
    }
}

impl Approved {
    /// Keep a read-only, deny-write/deny-delete Windows handle through
    /// CreateProcess. The operator must also control the parent directories.
    pub fn command(&self) -> Result<(Command, File)> {
        let host = self.request.role == Role::Host;
        let name = if host {
            "video-encode.exe"
        } else {
            "video-decode.exe"
        };
        let path = local::checked(self.request.executable.clone(), Some(name))
            .ok_or("unsupported path")?;
        let mut options = File::options();
        options.read(true);
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            use windows_sys::Win32::Storage::FileSystem::FILE_SHARE_READ;
            options.share_mode(FILE_SHARE_READ);
        }
        let mut file = options.open(&path)?;
        let mut hash = Context::new(&SHA256);
        let mut buffer = [0; 16 * 1024];
        let mut remaining = 128 * 1024 * 1024usize;
        loop {
            let count = file.read(&mut buffer)?;
            if count == 0 {
                break;
            }
            remaining = remaining.checked_sub(count).ok_or("executable too large")?;
            hash.update(&buffer[..count]);
        }
        if hash.finish().as_ref() != self.request.expected_sha256 {
            return Err("executable changed".into());
        }
        let mut command = Command::new(&path);
        command
            .current_dir(path.parent().ok_or("invalid path")?)
            .arg("--live-synthetic")
            .arg(self.request.adapter.to_string())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        if host {
            command
                .stdin(Stdio::null())
                .arg("--preset")
                .arg(self.preset.name());
        } else {
            command.stdin(Stdio::piped());
        }
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            use windows_sys::Win32::System::Threading::CREATE_NEW_PROCESS_GROUP;
            command.creation_flags(CREATE_NEW_PROCESS_GROUP);
        }
        Ok((command, file))
    }
}
