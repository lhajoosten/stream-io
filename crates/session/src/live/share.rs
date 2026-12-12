//! A display request is single-use, cannot restore or save synthetic preferences
//! and cannot be passed to the live test's retry API.
use super::{
    Failure, Preset, Profile, Report, Request, Result, Role, Stage,
    approval::Mode,
    gameplay::{Handle, Reason, Session},
    supervisor,
};
use crate::{LaptopPairing, SavedPc, policy};
#[cfg(all(windows, not(feature = "loopback-fixture")))]
#[path = "gameplay/prompt.rs"]
mod prompt;
use std::{
    fs::{self, File},
    path::PathBuf,
    process::{Command, Stdio},
    time::Duration,
};

/// Both ends choose the same fixed budget before local approval. A live
/// session cannot be extended, repeated or converted to a different mode.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ShareLength {
    Trial,
    UpTo65Minutes,
}

impl ShareLength {
    pub const fn seconds(self) -> u32 {
        match self {
            Self::Trial => 15,
            Self::UpTo65Minutes => 65 * 60,
        }
    }

    pub const fn ticks(self) -> u32 {
        self.seconds() * 60
    }

    /// Tick ceiling for run_window_120 only. Other shares use ticks().
    pub const fn ticks_120(self) -> u32 {
        self.seconds() * 120
    }

    pub(super) const fn transfer(self) -> Duration {
        // Includes a fixed drain and encrypted close allowance.
        Duration::from_secs(self.seconds() as u64 + 15)
    }

    pub(super) const fn greeting(self) -> &'static str {
        match self {
            Self::Trial => "VIEW1",
            Self::UpTo65Minutes => "PLAY1",
        }
    }
}

pub struct Display {
    adapter: u32,
    output: u32,
    device: String,
    luid: String,
    label: String,
}

fn index(token: &str) -> Option<u32> {
    let n: u32 = token.parse().ok()?;
    (n.to_string() == token).then_some(n)
}

impl Display {
    /// Match the encoder's strict, local DXGI inventory syntax. The encoder
    /// rechecks the actual hardware and topology around its consent prompt.
    pub fn parse(
        adapter: &str,
        output: &str,
        device: &str,
        luid: &str,
        label: &str,
    ) -> Option<Self> {
        let pci = device
            .strip_prefix("0x")
            .or_else(|| device.strip_prefix("0X"))?;
        let (high, low) = luid.split_once(':')?;
        let display = label.strip_prefix("DISPLAY")?;
        let hex = |s: &str, n| s.len() == n && s.bytes().all(|b| b.is_ascii_hexdigit());
        if !hex(pci, 4)
            || pci == "0000"
            || !hex(high, 8)
            || !hex(low, 8)
            || luid == "00000000:00000000"
            || display.len() > 5
            || index(display)? == 0
        {
            return None;
        }
        Some(Self {
            adapter: index(adapter)?,
            output: index(output)?,
            device: device.into(),
            luid: luid.into(),
            label: label.into(),
        })
    }
}

pub enum Endpoint {
    Host(Display),
    Laptop(u32),
}

pub struct Share {
    pub endpoint: Endpoint,
    pub executable: PathBuf,
    pub expected_sha256: [u8; 32],
    #[cfg(feature = "loopback-fixture")]
    pub fixture: PathBuf,
}

#[derive(Clone, Copy)]
pub(super) enum HighRate {
    H1440,
    H1600,
    H1800,
}

impl HighRate {
    pub(super) fn height(self) -> u32 {
        match self {
            Self::H1440 => 1440,
            Self::H1600 => 1600,
            Self::H1800 => 1800,
        }
    }

    pub(super) fn tags(self, length: ShareLength) -> (&'static [u8; 4], &'static str) {
        match (self, length) {
            (Self::H1440, ShareLength::Trial) => (b"H141", "H1415"),
            (Self::H1440, ShareLength::UpTo65Minutes) => (b"H142", "H1465"),
            (Self::H1600, ShareLength::Trial) => (b"H161", "H1615"),
            (Self::H1600, ShareLength::UpTo65Minutes) => (b"H162", "H1665"),
            (Self::H1800, ShareLength::Trial) => (b"H181", "H1815"),
            (Self::H1800, ShareLength::UpTo65Minutes) => (b"H182", "H1865"),
        }
    }
}

/// A single choice binds the native review, authenticated opening,
/// executable pin and child greeting. Gameplay never uses the 1440 path.
pub(super) enum Surface {
    Console,
    Window,
    Window1440,
    Window120(HighRate),
    Gameplay(Session),
}

impl Surface {
    pub(super) fn channels(&self) -> Option<&Session> {
        match self {
            Self::Gameplay(session) => Some(session),
            _ => None,
        }
    }
}

// Keep an explicit native decline distinct from a missing/revoked
// profile or a dialog creation error at the shared approval boundary.
#[derive(Debug)]
struct WindowRefusal(Failure);

impl std::fmt::Display for WindowRefusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("display review not approved")
    }
}

impl std::error::Error for WindowRefusal {}

#[cfg(any(test, all(windows, not(feature = "loopback-fixture"))))]
fn window_decision(answer: Option<bool>, elapsed: Duration) -> Result<()> {
    let failure = match answer {
        _ if elapsed >= Duration::from_secs(60) => Failure::Timeout(Stage::Approval),
        Some(true) => return Ok(()),
        Some(false) => Failure::Cancelled,
        None => Failure::At(Stage::Approval),
    };
    Err(WindowRefusal(failure).into())
}

pub(super) fn peer_hint(profile: &Profile) -> String {
    policy::sha256(profile.peer.as_ref())[..8]
        .iter()
        .map(|b| format!("{b:02X}"))
        .collect()
}

impl Endpoint {
    pub fn role(&self) -> Role {
        match self {
            Self::Host(_) => Role::Host,
            Self::Laptop(_) => Role::Laptop,
        }
    }

    pub(super) fn configure(&self, command: &mut Command, length: ShareLength) {
        command.stdin(Stdio::piped());
        match self {
            Self::Host(display) => {
                command
                    .arg(match length {
                        ShareLength::Trial => "--share-display-once",
                        ShareLength::UpTo65Minutes => "--share-display-session",
                    })
                    .arg(display.adapter.to_string())
                    .arg(display.output.to_string())
                    .arg(&display.device)
                    .arg(&display.luid)
                    .arg(&display.label);
            }
            Self::Laptop(adapter) => {
                command
                    .arg(match length {
                        ShareLength::Trial => "--live-display",
                        ShareLength::UpTo65Minutes => "--live-display-session",
                    })
                    .arg(adapter.to_string());
            }
        }
    }

    #[cfg(any(test, all(windows, not(feature = "loopback-fixture"))))]
    fn review_text(
        &self,
        profile: &Profile,
        pin: &[u8; 32],
        length: ShareLength,
        surface: &Surface,
    ) -> String {
        let duration = match length {
            ShareLength::Trial if matches!(surface, Surface::Window120(_)) => {
                "up to 1800 ticks (15 seconds)"
            }
            ShareLength::Trial => "up to 900 ticks (15 seconds)",
            ShareLength::UpTo65Minutes => "up to 65 minutes. Stay present throughout",
        };
        let action = match self {
            Self::Host(d) => format!(
                "Listen for up to 60 seconds for the paired laptop at {}?\n\nAfter authentication, review sharing the entire contents of {} (adapter {}, output {}, PCI {}, LUID {}) in a separate prompt. Keep sensitive windows and notifications off this display.",
                profile.client_ip, d.label, d.adapter, d.output, d.device, d.luid
            ),
            Self::Laptop(adapter) => format!(
                "Connect once to your paired PC at {} and view the entire display its owner approves?\n\nUse decoder adapter {adapter}. Keep the screen private.",
                profile.host
            ),
        };
        let peer: String = policy::sha256(profile.peer.as_ref())
            .iter()
            .map(|b| format!("{b:02X}"))
            .collect();
        let executable: String = pin.iter().map(|b| format!("{b:02X}")).collect();
        let mode = if matches!(surface, Surface::Gameplay(_)) {
            format!(
                "1080p60 · 8 Mbps · {duration}. Starts view only. Both owners must separately approve sharing ALL playback on one selected host output or controlling the built-in test pad. No microphone or system input. Stop in the controls window."
            )
        } else if let Surface::Window120(output) = surface {
            let height = output.height();
            let width = if height == 1440 { 2560 } else { 2880 };
            format!(
                "View only · GDI · Experimental {width} × {height} · 120 fps target (60 Mbps) · {duration}. Requires a 2560 × 1440 source. Fits with black padding as needed. No fallback, audio or remote input. Select Stop in the app to end this attempt."
            )
        } else if matches!(surface, Surface::Window1440) {
            format!(
                "View only · GDI · Experimental 2560 × 1440 at 60 Hz · Balanced (8 Mbps) · {duration}. Exact source size only. No fallback, audio or remote input. Select Stop in the app to end this attempt."
            )
        } else if matches!(surface, Surface::Window) {
            format!(
                "View only · GDI · 1080p60 · Balanced (8 Mbps) · {duration}. No audio or remote input. Select Stop in the app to end this attempt."
            )
        } else {
            format!(
                "View only · 1080p60 · 8 Mbps · {duration}. No audio or remote input. Stop with Ctrl+C in this console."
            )
        };
        // Keep both full fingerprints visible in the fixed-width native dialog.
        let wrap = |digest: String| match surface {
            Surface::Console => digest,
            _ => format!("{}\n{}", &digest[..32], &digest[32..]),
        };
        format!(
            "{action}\n\n{mode}\n\nCheck the enrolled peer certificate SHA-256\n{}\n\nCheck the reviewed local codec SHA-256\n{}\n\nApprove only this attempt within 60 seconds.",
            wrap(peer),
            wrap(executable)
        )
    }

    #[cfg(all(windows, not(feature = "loopback-fixture")))]
    pub(super) fn confirm(
        &self,
        profile: &Profile,
        pin: &[u8; 32],
        length: ShareLength,
        surface: &Surface,
        stopped: &dyn Fn() -> bool,
    ) -> Result<()> {
        use std::time::Instant;
        let prompt = self.review_text(profile, pin, length, surface);
        let started = Instant::now();
        let approved = if matches!(surface, Surface::Console) {
            crate::desktop::confirm(&prompt)
        } else {
            let channels = surface.channels();
            let answer = prompt::confirm(&prompt, stopped, started, channels.is_some());
            let Some(session) = channels else {
                return window_decision(answer, started.elapsed());
            };
            if !stopped() && started.elapsed() >= Duration::from_secs(60) {
                session.handle().set_reason(Some(Reason::Timeout));
                return Err("display approval expired".into());
            }
            answer == Some(true)
        };
        if !approved || started.elapsed() >= Duration::from_secs(60) {
            return Err("display approval declined or expired".into());
        }
        Ok(())
    }
}

impl Share {
    fn approve(
        self,
        length: ShareLength,
        surface: Surface,
        stopped: &dyn Fn() -> bool,
    ) -> Result<super::Approved> {
        let request = Request {
            role: self.endpoint.role(),
            presenter: super::Presenter::Reference,
            adapter: match &self.endpoint {
                Endpoint::Host(display) => display.adapter,
                Endpoint::Laptop(adapter) => *adapter,
            },
            preset: Some(Preset::Balanced),
            save_working: false,
            executable: self.executable,
            expected_sha256: self.expected_sha256,
            #[cfg(feature = "loopback-fixture")]
            fixture: self.fixture,
        };
        request.approve_mode(Mode::Display(self.endpoint, length, surface), stopped)
    }

    /// Run once on a dedicated native worker. No connection or child exists
    /// while the first local prompt is open. Subsequent Stop is supervised.
    pub fn run(self, cancel: impl Fn() -> bool) -> std::result::Result<Report, Failure> {
        self.run_for(ShareLength::Trial, cancel)
    }

    /// The longer ceiling needs an explicit choice here, on the paired
    /// peer and in the native confirmations. It never follows from a trial.
    pub fn run_for(
        self,
        length: ShareLength,
        cancel: impl Fn() -> bool,
    ) -> std::result::Result<Report, Failure> {
        self.execute(length, Surface::Console, cancel)
    }

    /// Run one view-only share on a dedicated native worker. Keep the
    /// app's Stop control available and cancellation latched through return.
    /// The local native review polls Stop before opening any connection.
    pub fn run_window(
        self,
        length: ShareLength,
        cancel: impl Fn() -> bool,
    ) -> std::result::Result<Report, Failure> {
        self.execute(length, Surface::Window, cancel)
    }

    /// One experimental view-only 2560 × 1440 attempt. The caller must
    /// supply the separately reviewed 1440 executable and its build pin.
    /// Both peers must explicitly choose the same resolution and length.
    pub fn run_window_1440(
        self,
        length: ShareLength,
        cancel: impl Fn() -> bool,
    ) -> std::result::Result<Report, Failure> {
        self.execute(length, Surface::Window1440, cancel)
    }

    /// One view-only attempt from a 2560 × 1440 source. The chosen output
    /// height selects a dedicated pinned helper and authenticated 120 fps mode.
    pub fn run_window_120(
        self,
        length: ShareLength,
        height: u32,
        cancel: impl Fn() -> bool,
    ) -> std::result::Result<Report, Failure> {
        let output = match height {
            1440 => HighRate::H1440,
            1600 => HighRate::H1600,
            1800 => HighRate::H1800,
            _ => return Err(Failure::At(Stage::Approval)),
        };
        self.execute(length, Surface::Window120(output), cancel)
    }

    /// The caller owns a local, attended control surface throughout this
    /// single display share. No optional channel is approved by this call.
    pub fn run_gameplay(
        self,
        length: ShareLength,
        session: Session,
        cancel: impl Fn() -> bool,
    ) -> std::result::Result<Report, Failure> {
        if self.endpoint.role() != session.handle().role() {
            return Err(Failure::At(Stage::Approval));
        }
        self.execute(length, Surface::Gameplay(session), cancel)
    }

    fn execute(
        self,
        length: ShareLength,
        surface: Surface,
        cancel: impl Fn() -> bool,
    ) -> std::result::Result<Report, Failure> {
        let handle = surface.channels().map(Session::handle);
        let stopped = || cancel() || handle.as_ref().is_some_and(Handle::requested);
        if stopped() {
            return Err(Failure::Cancelled);
        }
        let approval = self.approve(length, surface, &stopped);
        if stopped() {
            return Err(Failure::Cancelled);
        }
        let approved = approval.map_err(|error| {
            if let Some(refusal) = error.downcast_ref::<WindowRefusal>() {
                refusal.0
            } else if handle.as_ref().and_then(Handle::reason) == Some(Reason::Timeout) {
                Failure::Timeout(Stage::Approval)
            } else {
                Failure::At(Stage::Approval)
            }
        })?;
        // Exclude overlapping attempts without holding the enrollment lock.
        // Leave an empty fence after a crash or unconfirmed cleanup. A later
        // process cannot prove that the previous encoder/viewer has stopped.
        let dir = approved.dir.clone();
        let fence = dir.join("share.active");
        File::create_new(&fence).map_err(|_| Failure::Cleanup)?;
        let result = supervisor::run(approved, stopped);
        let result = if !matches!(result, Err(Failure::Cleanup)) && fs::remove_file(&fence).is_err()
        {
            Err(Failure::Cleanup)
        } else {
            result
        };
        if let Some(owner) = handle {
            owner.finish();
            let reason = match &result {
                Err(Failure::At(_) | Failure::Timeout(_))
                    if owner.reason() == Some(Reason::HostStopped) =>
                {
                    Some(Reason::HostStopped)
                }
                Err(Failure::At(_) | Failure::Timeout(_))
                    if SavedPc::for_role(&dir, owner.role()).status() == LaptopPairing::Revoked =>
                {
                    Some(Reason::Revoked)
                }
                Err(Failure::Timeout(_)) => Some(Reason::Timeout),
                _ => None,
            };
            owner.set_reason(reason);
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fixed_tick_and_drain_budgets_keep_trial_defaults() {
        let short = ShareLength::Trial;
        let long = ShareLength::UpTo65Minutes;
        assert_eq!(short.ticks(), 900);
        assert_eq!(short.transfer(), Duration::from_secs(30));
        assert_eq!(long.ticks(), 234_000);
        assert_eq!(long.transfer(), Duration::from_secs(3915));
        assert_ne!(short.greeting(), long.greeting());
    }

    #[test]
    fn only_a_timely_explicit_native_decision_can_approve() {
        let deny = |answer, seconds| {
            window_decision(answer, Duration::from_secs(seconds))
                .unwrap_err()
                .downcast::<WindowRefusal>()
                .unwrap()
                .0
        };
        assert!(window_decision(Some(true), Duration::from_secs(59)).is_ok());
        assert_eq!(deny(Some(false), 0), Failure::Cancelled);
        assert_eq!(deny(None, 0), Failure::At(Stage::Approval));
        for answer in [Some(true), None] {
            assert_eq!(deny(answer, 60), Failure::Timeout(Stage::Approval));
        }
    }

    #[test]
    fn native_review_binds_display_peer_codec_duration_and_local_controls() {
        let profile = Profile {
            dir: PathBuf::new(),
            role: Role::Host,
            root: vec![].into(),
            identity: vec![].into(),
            key: vec![],
            peer: b"abc".to_vec().into(),
            host: "127.0.0.1:8000".parse().unwrap(),
            client_ip: "127.0.0.2".parse().unwrap(),
        };
        let host = Endpoint::Host(
            Display::parse("0", "1", "0x2704", "00000000:0000ABCD", "DISPLAY3").unwrap(),
        );
        let laptop = Endpoint::Laptop(7);
        let pin = std::array::from_fn(|i| i as u8);
        let short = ShareLength::Trial;
        let long = ShareLength::UpTo65Minutes;
        let share = host.review_text(&profile, &pin, long, &Surface::Window);
        let view = laptop.review_text(&profile, &pin, short, &Surface::Window);
        for prompt in [&share, &view] {
            for detail in [
                "View only · GDI · 1080p60 · Balanced (8 Mbps)",
                "No audio or remote input.",
                "Select Stop in the app",
                "BA7816BF8F01CFEA414140DE5DAE2223\nB00361A396177A9CB410FF61F20015AD",
                "000102030405060708090A0B0C0D0E0F\n101112131415161718191A1B1C1D1E1F",
                "Approve only this attempt within 60 seconds.",
            ] {
                assert!(prompt.contains(detail), "{detail}");
            }
            assert!(!prompt.contains("Ctrl+C") && !prompt.contains("test pad"));
        }
        assert!(share.contains("paired laptop at 127.0.0.2"));
        assert!(share.contains("entire contents of DISPLAY3 (adapter 0, output 1, PCI 0x2704, LUID 00000000:0000ABCD) in a separate prompt"));
        assert!(share.contains("65 minutes") && !share.contains("15 seconds"));
        assert!(view.contains("paired PC at 127.0.0.1:8000"));
        assert!(view.contains("decoder adapter 7"));
        assert!(view.contains("15 seconds") && !view.contains("65 minutes"));
        for (endpoint, length) in [(&host, long), (&laptop, short)] {
            for output in [HighRate::H1440, HighRate::H1600, HighRate::H1800] {
                let text =
                    endpoint.review_text(&profile, &pin, length, &Surface::Window120(output));
                assert!(
                    text.contains(&format!("× {} · 120 fps target (60 Mbps)", output.height()))
                );
                assert!(text.contains("Requires a 2560 × 1440 source"));
                assert!(text.contains("No fallback, audio or remote input"));
                assert_eq!(text.contains("1800 ticks (15 seconds)"), length == short);
                assert_eq!(text.contains("65 minutes"), length == long);
                assert!(!text.contains("Balanced"));
            }
            let high = endpoint.review_text(&profile, &pin, length, &Surface::Window1440);
            assert!(high.contains("Experimental 2560 × 1440 at 60 Hz"));
            assert!(high.contains("Balanced (8 Mbps)"));
            assert!(high.contains("No fallback, audio or remote input"));
            assert!(high.contains("Select Stop in the app"));
            assert!(!high.contains("1080") && !high.contains("test pad"));
            assert_eq!(high.contains("65 minutes"), length == long);
            assert_eq!(high.contains("15 seconds"), length == short);
        }
        let cli = host.review_text(&profile, &pin, short, &Surface::Console);
        assert!(cli.contains("Ctrl+C in this console") && !cli.contains("in the app"));
        let (session, _) = Session::new(Role::Host);
        let play = host.review_text(&profile, &pin, long, &Surface::Gameplay(session));
        assert!(play.contains("Stop in the controls window") && play.contains("test pad"));
    }

    #[test]
    fn exact_boot_local_selector() {
        let fields = ["1", "0", "0x2704", "00000000:0000ABCD", "DISPLAY1"];
        let parse = |[a, b, c, d, e]: [&str; 5]| Display::parse(a, b, c, d, e);
        assert!(parse(fields).is_some());
        assert!(parse(["0", "255", "0Xaffe", "00000aaa:00000000", "DISPLAY99999"]).is_some());
        for (i, token) in [
            (0, "01"),
            (0, "+1"),
            (1, "4294967296"),
            (1, " 0"),
            (2, "0x0000"),
            (2, "0x270G"),
            (2, "0x27040"),
            (3, "00000000:00000000"),
            (3, "00000000:+0000001"),
            (3, "001:00000000"),
            (4, "DISPLAY0"),
            (4, "DISPLAY01"),
            (4, "DISPLAY100000"),
            (4, "DISPLAY1\n"),
            (4, r"\\.\DISPLAY1"),
        ] {
            let mut bad = fields;
            bad[i] = token;
            assert!(parse(bad).is_none());
        }
    }
}
