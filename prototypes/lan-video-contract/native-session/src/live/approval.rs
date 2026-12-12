use super::{Endpoint, Presenter, Profile, Result, Role, ShareLength, gameplay::Session};
pub use crate::Preset;
use crate::{local, playback, policy};
use ring::digest::{Context, SHA256};
use std::{
    fs::File,
    io::Read,
    path::PathBuf,
    process::{Command, Stdio},
};

pub struct Request {
    pub role: Role,
    pub presenter: Presenter,
    pub adapter: u32,
    /// None means explicitly restore the last locally saved request.
    pub preset: Option<Preset>,
    pub executable: PathBuf,
    pub expected_sha256: [u8; 32],
    pub save_working: bool,
    #[cfg(feature = "loopback-fixture")]
    pub fixture: PathBuf,
}

pub(super) fn save(profile: &Profile, preset: Preset) -> Result<()> {
    profile.try_authorized(|| {
        policy::replace(
            &profile.dir,
            playback::STAGE,
            playback::QUALITY,
            &preset.preference(&profile.binding()),
        )
    })
}

pub(super) enum Mode {
    Synthetic,
    Display(Endpoint, ShareLength, Option<Session>),
}

pub(super) struct Approved {
    pub mode: Mode,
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
    #[cfg(any(test, all(windows, not(feature = "loopback-fixture"))))]
    fn trial_prompt(&self, preset: Preset) -> (&'static str, String) {
        let (action, task) = match (self.role, self.presenter) {
            (Role::Host, _) => (
                "&Send test once",
                "Gaming PC · Listen for up to 60 seconds, then generate, encode and send moving test pictures to the paired laptop.",
            ),
            (Role::Laptop, Presenter::D3d11) => (
                "&View test once",
                "Laptop · Connect to the paired PC, decode and show moving test pictures with experimental D3D11. No automatic fallback.",
            ),
            (Role::Laptop, Presenter::Reference) => (
                "&View test once",
                "Laptop · Connect to the paired PC, decode and show moving test pictures with the GDI reference player.",
            ),
        };
        let tradeoff = match preset {
            Preset::Balanced => "Medium bandwidth.",
            Preset::LowLatency => "Less bandwidth. Fine detail may suffer. Delay is unverified.",
            Preset::HighQuality => "More bandwidth for detail. May congest this link.",
        };
        let save = if self.save_working {
            " Save only the quality preset locally on success."
        } else {
            ""
        };
        // Wrap explicitly so all 64 hexadecimal digits remain visible.
        let digest: String = self
            .expected_sha256
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        let prompt = format!(
            "{task}\r\n\r\nRequest 1080p60 · {} · {} bps · adapter {}\r\n{tradeoff}{save}\r\n\r\nUp to 900 synthetic ticks. No desktop, audio or remote input.\r\nStop in the app or press Ctrl+C in the console.\r\n\r\nVerify the reviewed local codec’s SHA-256 before approving.\r\n{}\r\n{}",
            preset.name(),
            preset.bps(),
            self.adapter,
            &digest[..32],
            &digest[32..]
        );
        (action, prompt)
    }

    pub(super) fn approve(self) -> Result<Approved> {
        self.approve_mode(Mode::Synthetic, None)
    }

    pub(super) fn approve_mode(
        self,
        mode: Mode,
        _window_stop: Option<&dyn Fn() -> bool>,
    ) -> Result<Approved> {
        if self.presenter == Presenter::D3d11
            && (self.role != Role::Laptop || !matches!(mode, Mode::Synthetic))
        {
            return Err("D3D11 presentation requires a synthetic laptop test".into());
        }
        if self.role == Role::Host && (self.preset.is_none() || self.save_working) {
            return Err("only a laptop can save or restore a preset".into());
        }
        let dir = directory(&self)?;
        let profile = Profile::load(&dir, self.role)?;
        let preset = profile.try_authorized(|| match self.preset {
            Some(p) => Ok(p),
            None => Preset::restore(&profile.dir, &profile.binding()),
        });
        if preset.is_err()
            && let Mode::Display(_, _, Some(session)) = &mode
            && crate::SavedPc::for_role(&dir, self.role).status() == crate::LaptopPairing::Revoked
        {
            session
                .handle()
                .set_reason(Some(super::gameplay::Reason::Revoked));
        }
        let preset = preset?;
        let binding = profile.binding();
        #[cfg(all(windows, not(feature = "loopback-fixture")))]
        if let Mode::Display(endpoint, length, channels) = &mode {
            endpoint.confirm(
                &profile,
                &self.expected_sha256,
                *length,
                channels.as_ref(),
                _window_stop,
            )?;
        } else {
            let (action, prompt) = self.trial_prompt(preset);
            if !crate::first_run::approve_trial(&prompt, action) {
                return Err("declined".into());
            }
        }
        Ok(Approved {
            mode,
            request: self,
            preset,
            dir,
            binding,
        })
    }
}

impl Approved {
    pub fn display(&self) -> bool {
        matches!(self.mode, Mode::Display(..))
    }

    pub fn length(&self) -> ShareLength {
        match self.mode {
            Mode::Synthetic => ShareLength::Trial,
            Mode::Display(_, length, _) => length,
        }
    }

    pub fn channels(&self) -> Option<&Session> {
        match &self.mode {
            Mode::Display(_, _, channels) => channels.as_ref(),
            Mode::Synthetic => None,
        }
    }

    pub fn opening(&self) -> &'static [u8; 4] {
        match self.mode {
            // Fail closed against a stop-and-wait peer before either codec starts.
            Mode::Synthetic => match self.preset {
                Preset::LowLatency => b"L205",
                Preset::Balanced => b"L208",
                Preset::HighQuality => b"L212",
            },
            Mode::Display(_, ShareLength::Trial, None) => b"DSP1",
            Mode::Display(_, ShareLength::UpTo65Minutes, None) => b"DSP2",
            Mode::Display(_, ShareLength::Trial, Some(_)) => b"PLY1",
            Mode::Display(_, ShareLength::UpTo65Minutes, Some(_)) => b"PLY2",
        }
    }

    /// Keep a read-only, deny-write/deny-delete Windows handle through
    /// CreateProcess. The operator must also control the parent directories.
    pub fn command(&self) -> Result<(Command, File)> {
        let host = self.request.role == Role::Host;
        let name = if host && self.display() {
            "video-share.exe"
        } else if host {
            "video-encode.exe"
        } else {
            "video-decode.exe"
        };
        let (mut command, file) = pinned_command(
            self.request.executable.clone(),
            name,
            self.request.expected_sha256,
        )?;
        match &self.mode {
            Mode::Synthetic => {
                command
                    .arg(match self.request.presenter {
                        Presenter::Reference => "--live-synthetic",
                        Presenter::D3d11 => "--live-synthetic-d3d11",
                    })
                    .arg(self.request.adapter.to_string());
                if host {
                    command
                        .stdin(Stdio::null())
                        .arg("--preset")
                        .arg(self.preset.name());
                } else {
                    command.stdin(Stdio::piped());
                }
            }
            Mode::Display(endpoint, length, _) => endpoint.configure(&mut command, *length),
        }
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            use windows_sys::Win32::System::Threading::{
                CREATE_NEW_PROCESS_GROUP, CREATE_NO_WINDOW,
            };
            // Both display codecs use pipes and their own native windows.
            // Ctrl+C stays with the console supervisor when launched by CLI.
            let mut flags = CREATE_NEW_PROCESS_GROUP;
            if self.display() {
                flags |= CREATE_NO_WINDOW;
            }
            command.creation_flags(flags);
        }
        Ok((command, file))
    }
}

/// Keep the returned file alive through child teardown. Both inventory
/// and streaming must launch the same reviewed binary by absolute path.
pub(super) fn pinned_command(
    executable: PathBuf,
    name: &str,
    expected_sha256: [u8; 32],
) -> Result<(Command, File)> {
    let path = local::checked(executable, Some(name)).ok_or("unsupported path")?;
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
    if hash.finish().as_ref() != expected_sha256 {
        return Err("executable changed".into());
    }
    let mut command = Command::new(&path);
    command
        .current_dir(path.parent().ok_or("invalid path")?)
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    Ok((command, file))
}

#[test]
fn trial_consent_shows_the_resolved_request_and_full_codec_pin() {
    let mut request = Request {
        role: Role::Laptop,
        presenter: Presenter::D3d11,
        adapter: 9,
        preset: None,
        executable: "video-decode.exe".into(),
        expected_sha256: std::array::from_fn(|i| i as u8),
        save_working: true,
        #[cfg(feature = "loopback-fixture")]
        fixture: PathBuf::new(),
    };
    let (action, prompt) = request.trial_prompt(Preset::HighQuality);
    assert_eq!(action, "&View test once");
    for detail in [
        "experimental D3D11",
        "No automatic fallback",
        "adapter 9",
        Preset::HighQuality.name(),
        "12000000 bps",
        "locally on success",
        "No desktop, audio or remote input",
        "000102030405060708090a0b0c0d0e0f\r\n101112131415161718191a1b1c1d1e1f",
    ] {
        assert!(prompt.contains(detail), "{detail}");
    }
    request.presenter = Presenter::Reference;
    assert!(
        request
            .trial_prompt(Preset::Balanced)
            .1
            .contains("GDI reference")
    );
    request.role = Role::Host;
    request.save_working = false;
    let (action, prompt) = request.trial_prompt(Preset::LowLatency);
    assert_eq!(action, "&Send test once");
    assert!(prompt.contains("60 seconds") && prompt.contains("Delay is unverified"));
    assert!(!prompt.contains("on success"));
}
