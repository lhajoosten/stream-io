use super::{
    Endpoint, Presenter, Profile, Result, Role, ShareLength,
    gameplay::Session,
    share::{Bitrate, Panel, Surface},
};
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

pub(super) enum MotionReview {
    Native,
    Home,
}

pub(super) enum Mode {
    Synthetic(MotionReview),
    Display(Endpoint, ShareLength, Surface),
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

    pub(super) fn approve(self, review: MotionReview) -> Result<Approved> {
        self.approve_mode(Mode::Synthetic(review), &|| false)
    }

    // Repeat the launcher identity and local build pin checks here. A
    // caller-supplied path and hash alone cannot suppress a native prompt.
    #[cfg(any(test, all(windows, not(feature = "loopback-fixture"))))]
    fn matches_home(&self, window: &std::path::Path, pin: Option<&str>) -> bool {
        let name = match self.role {
            Role::Host => "video-encode.exe",
            Role::Laptop => "video-decode.exe",
        };
        self.matches_installed(window, name, pin)
    }
    #[cfg(any(test, all(windows, not(feature = "loopback-fixture"))))]
    fn matches_installed(&self, window: &std::path::Path, name: &str, pin: Option<&str>) -> bool {
        self.adapter <= 15
            && window.is_absolute()
            && window
                .file_name()
                .is_some_and(|file| file.eq_ignore_ascii_case("stream-io-setup-window.exe"))
            && self.executable == window.with_file_name(name)
            && pin.is_some_and(|hex| {
                let expected: String = self
                    .expected_sha256
                    .iter()
                    .map(|b| format!("{b:02X}"))
                    .collect();
                expected.eq_ignore_ascii_case(hex)
            })
    }

    fn series_allowed(&self) -> bool {
        #[cfg(all(windows, not(feature = "loopback-fixture")))]
        {
            let (name, pin) = match self.role {
                Role::Host => (
                    "video-share-1440-120.exe",
                    option_env!("STREAM_IO_SHARE_1440_120_SHA256"),
                ),
                Role::Laptop => (
                    "video-decode-1440-120.exe",
                    option_env!("STREAM_IO_SHARE_DECODE_1440_120_SHA256"),
                ),
            };
            std::env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new("--home"))
                && std::env::current_exe()
                    .is_ok_and(|window| self.matches_installed(&window, name, pin))
        }
        #[cfg(not(all(windows, not(feature = "loopback-fixture"))))]
        {
            cfg!(feature = "loopback-fixture")
        }
    }

    fn home_motion_allowed(&self) -> bool {
        #[cfg(all(windows, not(feature = "loopback-fixture")))]
        {
            let pin = match self.role {
                Role::Host => option_env!("STREAM_IO_HOME_ENCODE_SHA256"),
                Role::Laptop => option_env!("STREAM_IO_SHARE_DECODE_SHA256"),
            };
            std::env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new("--home"))
                && std::env::current_exe().is_ok_and(|window| self.matches_home(&window, pin))
        }
        #[cfg(not(any(windows, feature = "loopback-fixture")))]
        {
            false
        }
        // The disposable fixture cannot connect to private LAN addresses.
        #[cfg(feature = "loopback-fixture")]
        {
            true
        }
    }

    pub(super) fn approve_mode(self, mode: Mode, _stopped: &dyn Fn() -> bool) -> Result<Approved> {
        self.validate_mode(&mode)?;
        let dir = directory(&self)?;
        let profile = Profile::load(&dir, self.role)?;
        let preset = profile.try_authorized(|| match self.preset {
            Some(p) => Ok(p),
            None => Preset::restore(&profile.dir, &profile.binding()),
        });
        if preset.is_err()
            && let Mode::Display(_, _, Surface::Gameplay(session)) = &mode
            && crate::SavedPc::for_role(&dir, self.role).status() == crate::LaptopPairing::Revoked
        {
            session
                .handle()
                .set_reason(Some(super::gameplay::Reason::Revoked));
        }
        let preset = preset?;
        let binding = profile.binding();
        self.validate_ticket(&mode, &binding)?;
        #[cfg(all(windows, not(feature = "loopback-fixture")))]
        self.confirm_mode(&mode, &profile, preset, _stopped)?;
        Ok(Approved {
            mode,
            request: self,
            preset,
            dir,
            binding,
        })
    }
    fn validate_ticket(&self, mode: &Mode, binding: &[u8; 32]) -> Result<()> {
        if let Mode::Display(endpoint, length, Surface::Test(ticket)) = mode
            && (ticket.role != self.role
                || endpoint.role() != self.role
                || &ticket.binding != binding
                || *length != ShareLength::Trial
                || !self.series_allowed())
        {
            return Err("invalid test ticket".into());
        }
        Ok(())
    }

    #[cfg(all(windows, not(feature = "loopback-fixture")))]
    fn confirm_mode(
        &self,
        mode: &Mode,
        profile: &Profile,
        preset: Preset,
        _stopped: &dyn Fn() -> bool,
    ) -> Result<()> {
        #[cfg(all(windows, not(feature = "loopback-fixture")))]
        if let Mode::Display(endpoint, length, surface) = mode {
            if !matches!(surface, Surface::Test(_)) {
                endpoint.confirm(
                    profile,
                    &self.expected_sha256,
                    super::share::DisplayReview {
                        length: *length,
                        surface,
                    },
                    _stopped,
                )?;
            }
        } else if let Mode::Synthetic(MotionReview::Native) = mode {
            let (action, prompt) = self.trial_prompt(preset);
            if !crate::first_run::approve_trial(&prompt, action) {
                return Err("declined".into());
            }
        }
        Ok(())
    }

    fn validate_mode(&self, mode: &Mode) -> Result<()> {
        if let Mode::Display(_, length, surface) = mode
            && !matches!(length, ShareLength::Trial | ShareLength::UpTo65Minutes)
            && !matches!(surface, Surface::Window(..))
        {
            return Err("duration requires a desktop window".into());
        }
        if matches!(mode, Mode::Synthetic(MotionReview::Home)) && !self.home_motion_allowed() {
            return Err("unavailable home motion review".into());
        }
        if self.presenter == Presenter::D3d11
            && (self.role != Role::Laptop || !matches!(mode, Mode::Synthetic(_)))
        {
            return Err("D3D11 presentation requires a synthetic laptop test".into());
        }
        if self.role == Role::Host && (self.preset.is_none() || self.save_working) {
            return Err("only a laptop can save or restore a preset".into());
        }
        Ok(())
    }
}

impl Approved {
    pub fn display(&self) -> bool {
        matches!(self.mode, Mode::Display(..))
    }

    pub fn length(&self) -> ShareLength {
        match self.mode {
            Mode::Synthetic(_) => ShareLength::Trial,
            Mode::Display(_, length, _) => length,
        }
    }

    pub fn channels(&self) -> Option<&Session> {
        match &self.mode {
            Mode::Display(_, _, surface) => surface.channels(),
            Mode::Synthetic(_) => None,
        }
    }

    pub fn window(&self) -> Option<(Panel, Bitrate)> {
        match self.mode {
            Mode::Display(_, _, Surface::Window(panel, rate)) => Some((panel, rate)),
            Mode::Display(_, _, Surface::Test(ref ticket)) => {
                let selection = ticket.selection();
                Some((selection.panel, selection.rate))
            }
            _ => None,
        }
    }

    pub fn opening(&self) -> [u8; 4] {
        match self.mode {
            // Fail closed against a stop-and-wait peer before either codec starts.
            Mode::Synthetic(_) => synthetic_opening(self.preset),
            Mode::Display(_, ShareLength::Trial, Surface::Console) => *b"DSP1",
            Mode::Display(_, ShareLength::UpTo65Minutes, Surface::Console) => *b"DSP2",
            Mode::Display(_, length, Surface::Window(panel, rate)) => panel.tags(length, rate).0,
            Mode::Display(_, _, Surface::Test(ref ticket)) => match ticket.rate {
                super::TestRate::Standard => *b"S060",
                super::TestRate::High => *b"S120",
            },
            Mode::Display(_, ShareLength::Trial, Surface::Gameplay(_)) => *b"PLY1",
            Mode::Display(_, ShareLength::UpTo65Minutes, Surface::Gameplay(_)) => *b"PLY2",
            // validate_mode rejects these combinations before an Approved exists.
            Mode::Display(_, _, Surface::Console | Surface::Gameplay(_)) => unreachable!(),
        }
    }

    pub fn greeting(&self) -> &'static str {
        match self.mode {
            Mode::Display(_, length, Surface::Window(panel, rate)) => panel.tags(length, rate).1,
            Mode::Display(_, _, Surface::Test(_)) => "T1415",
            _ => self.length().greeting(),
        }
    }

    /// Keep a read-only, deny-write/deny-delete Windows handle through
    /// CreateProcess. The operator must also control the parent directories.
    pub fn command(&self) -> Result<(Command, File)> {
        let host = self.request.role == Role::Host;
        let name = self.codec_name(host);
        let (mut command, file) = pinned_command(
            self.request.executable.clone(),
            &name,
            self.request.expected_sha256,
        )?;
        match &self.mode {
            Mode::Synthetic(_) => {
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
            Mode::Display(endpoint, length, _) => {
                endpoint.configure(&mut command, *length);
                if let Some((_, rate)) = self.window()
                    && let Some(mbps) = rate.mbps()
                {
                    command.arg("--mbps").arg(mbps.to_string());
                }
            }
        }
        // Both display codecs use pipes and their own native windows.
        // Ctrl+C stays with the console supervisor when launched by CLI.
        #[cfg(windows)]
        stream_io_windows::codec::set_process_group(&mut command, self.display());
        Ok((command, file))
    }
    fn codec_name(&self, host: bool) -> String {
        let codec = if host { "share" } else { "decode" };
        if let Some(height) = self.window().and_then(|(panel, _)| panel.fast_height()) {
            format!("video-{codec}-{height}-120.exe")
        } else if matches!(self.window(), Some((Panel::P1440, _))) {
            format!("video-{codec}-1440.exe")
        } else if host && !self.display() {
            "video-encode.exe".to_owned()
        } else {
            format!("video-{codec}.exe")
        }
    }
}

fn synthetic_opening(preset: Preset) -> [u8; 4] {
    match preset {
        Preset::LowLatency => *b"L205",
        Preset::Balanced => *b"L208",
        Preset::HighQuality => *b"L212",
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
    let mut file = stream_io_windows::codec::open_read_only(&path)?;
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

#[test]
fn home_motion_requires_the_installed_sibling_and_reviewed_codec_pin() {
    let dir = std::env::temp_dir();
    let window = dir.join("stream-io-setup-window.exe");
    let pin = "AB".repeat(32);
    for (role, name) in [
        (Role::Host, "video-encode.exe"),
        (Role::Laptop, "video-decode.exe"),
    ] {
        let mut request = Request {
            role,
            presenter: Presenter::Reference,
            adapter: 0,
            preset: Some(Preset::Balanced),
            executable: dir.join(name),
            expected_sha256: [0xab; 32],
            save_working: false,
            #[cfg(feature = "loopback-fixture")]
            fixture: PathBuf::new(),
        };
        assert!(request.matches_home(&window, Some(&pin)));
        assert!(!request.matches_home(&window, None));
        assert!(!request.matches_home(&window, Some(&pin[1..])));
        assert!(!request.matches_home(&dir.join("other.exe"), Some(&pin)));
        assert!(!request.matches_home(&dir.join("other/stream-io-setup-window.exe"), Some(&pin)));
        request.adapter = 16;
        assert!(!request.matches_home(&window, Some(&pin)));
        request.adapter = 0;
        request.expected_sha256[0] ^= 1;
        assert!(!request.matches_home(&window, Some(&pin)));
        request.expected_sha256[0] ^= 1;
        request.executable = dir.join("video-share.exe");
        assert!(!request.matches_home(&window, Some(&pin)));
    }
}

#[test]
fn display_opening_and_local_greeting_bind_both_dimensions_and_duration() {
    use Panel::{H1440, H1600, H1800, P1080, P1440};
    use ShareLength::{Trial, UpTo65Minutes};
    let mut openings = std::collections::HashSet::new();
    let default = |panel| Surface::Window(panel, Bitrate::Default);
    for (surface, length, opening, greeting) in [
        (default(H1440), Trial, b"H141", "H1415"),
        (default(H1440), UpTo65Minutes, b"H142", "H1465"),
        (default(H1600), Trial, b"H161", "H1615"),
        (default(H1600), UpTo65Minutes, b"H162", "H1665"),
        (default(H1800), Trial, b"H181", "H1815"),
        (default(H1800), UpTo65Minutes, b"H182", "H1865"),
        (default(P1080), ShareLength::Trial, b"DSP1", "VIEW1"),
        (default(P1080), ShareLength::UpTo65Minutes, b"DSP2", "PLAY1"),
        (default(P1440), ShareLength::Trial, b"DQP1", "QHD15"),
        (default(P1440), ShareLength::UpTo65Minutes, b"DQP2", "QHD65"),
    ] {
        let approved = Approved {
            mode: Mode::Display(Endpoint::Laptop(0), length, surface),
            request: Request {
                role: Role::Laptop,
                presenter: Presenter::Reference,
                adapter: 0,
                preset: Some(Preset::Balanced),
                executable: PathBuf::new(),
                expected_sha256: [0; 32],
                save_working: false,
                #[cfg(feature = "loopback-fixture")]
                fixture: PathBuf::new(),
            },
            preset: Preset::Balanced,
            dir: PathBuf::new(),
            binding: [0; 32],
        };
        assert!(openings.insert(approved.opening()));
        let (panel, _) = approved.window().unwrap();
        for rate in [Bitrate::Mbps120, Bitrate::Mbps240] {
            let (tag, local) = panel.tags(length, rate);
            assert_eq!(local, greeting);
            assert!(openings.insert(tag));
        }
        assert_eq!(&approved.opening(), opening);
        assert_eq!(approved.greeting(), greeting);
        assert!(approved.channels().is_none());
    }
}

#[test]
fn minute_choices_reject_legacy_modes_before_approval() {
    let request = Request {
        role: Role::Laptop,
        presenter: Presenter::Reference,
        adapter: 0,
        preset: Some(Preset::Balanced),
        executable: PathBuf::new(),
        expected_sha256: [0; 32],
        save_working: false,
        #[cfg(feature = "loopback-fixture")]
        fixture: PathBuf::new(),
    };
    for length in [
        ShareLength::OneMinute,
        ShareLength::FiveMinutes,
        ShareLength::FifteenMinutes,
        ShareLength::SixtyMinutes,
    ] {
        assert!(
            request
                .validate_mode(&Mode::Display(
                    Endpoint::Laptop(0),
                    length,
                    Surface::Console
                ))
                .is_err()
        );
        let (game, _) = Session::new(Role::Laptop);
        assert!(
            request
                .validate_mode(&Mode::Display(
                    Endpoint::Laptop(0),
                    length,
                    Surface::Gameplay(game)
                ))
                .is_err()
        );
        assert!(
            request
                .validate_mode(&Mode::Display(
                    Endpoint::Laptop(0),
                    length,
                    Surface::Window(Panel::P1080, Bitrate::Default)
                ))
                .is_ok()
        );
    }
}
