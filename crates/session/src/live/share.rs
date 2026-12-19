//! A display request is single-use, cannot restore or save synthetic preferences
//! and cannot be passed to the live test's retry API.
use super::{
    DesktopTrace, Failure, Preset, Profile, Report, Request, Result, Role, Stage,
    TransportMeasurements,
    approval::Mode,
    gameplay::{Handle, Reason, Session},
    supervisor,
    trace::Recorder,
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
    OneMinute,
    FiveMinutes,
    FifteenMinutes,
    SixtyMinutes,
}

impl ShareLength {
    pub const fn seconds(self) -> u32 {
        match self {
            Self::Trial => 15,
            Self::UpTo65Minutes => 65 * 60,
            Self::OneMinute => 60,
            Self::FiveMinutes => 5 * 60,
            Self::FifteenMinutes => 15 * 60,
            Self::SixtyMinutes => 60 * 60,
        }
    }

    pub const fn ticks(self) -> u32 {
        self.seconds() * 60
    }

    /// Tick ceiling for all 120 fps windows. Other shares use ticks().
    pub const fn ticks_120(self) -> u32 {
        self.seconds() * 120
    }

    pub(super) const fn transfer(self) -> Duration {
        // Includes a fixed drain and encrypted close allowance.
        Duration::from_secs(self.seconds() as u64 + 15)
    }

    const fn tag_index(self) -> (u8, usize) {
        match self {
            Self::Trial => (b'1', 0),
            Self::UpTo65Minutes => (b'2', 1),
            Self::OneMinute => (b'3', 2),
            Self::FiveMinutes => (b'4', 3),
            Self::FifteenMinutes => (b'5', 4),
            Self::SixtyMinutes => (b'6', 5),
        }
    }

    const fn codec_args(self) -> (&'static str, &'static str) {
        match self {
            Self::Trial => ("--share-display-once", "--live-display"),
            Self::UpTo65Minutes => ("--share-display-session", "--live-display-session"),
            Self::OneMinute => ("--share-display-1m", "--live-display-1m"),
            Self::FiveMinutes => ("--share-display-5m", "--live-display-5m"),
            Self::FifteenMinutes => ("--share-display-15m", "--live-display-15m"),
            Self::SixtyMinutes => ("--share-display-60m", "--live-display-60m"),
        }
    }

    #[cfg(any(test, all(windows, not(feature = "loopback-fixture"))))]
    fn review_duration(self, surface: &Surface) -> &'static str {
        match self {
            Self::Trial if matches!(surface, Surface::Window(panel, _) if panel.fast_height().is_some()) => {
                "up to 1800 ticks (15 seconds)"
            }
            Self::Trial => "up to 900 ticks (15 seconds)",
            Self::UpTo65Minutes => "up to 65 minutes. Stay present throughout",
            Self::OneMinute => "up to 1 minute. Stay present throughout",
            Self::FiveMinutes => "up to 5 minutes. Stay present throughout",
            Self::FifteenMinutes => "up to 15 minutes. Stay present throughout",
            Self::SixtyMinutes => "up to 60 minutes. Stay present throughout",
        }
    }

    pub(super) const fn greeting(self) -> &'static str {
        match self {
            Self::Trial => "VIEW1",
            Self::UpTo65Minutes => "PLAY1",
            Self::OneMinute => "MA001",
            Self::FiveMinutes => "MA005",
            Self::FifteenMinutes => "MA015",
            Self::SixtyMinutes => "MA060",
        }
    }
}

#[derive(Clone, PartialEq, Eq)]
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

fn valid_device(pci: &str, luid: &str) -> bool {
    let Some((high, low)) = luid.split_once(':') else {
        return false;
    };
    let hex = |s: &str, n| s.len() == n && s.bytes().all(|b| b.is_ascii_hexdigit());
    hex(pci, 4) && pci != "0000" && hex(high, 8) && hex(low, 8) && luid != "00000000:00000000"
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
        let display = label.strip_prefix("DISPLAY")?;
        if !valid_device(pci, luid) || display.len() > 5 || index(display)? == 0 {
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

#[derive(Clone)]
pub enum Endpoint {
    Host(Display),
    Laptop(u32),
}

#[derive(Clone)]
pub struct Share {
    pub endpoint: Endpoint,
    pub executable: PathBuf,
    pub expected_sha256: [u8; 32],
    #[cfg(feature = "loopback-fixture")]
    pub fixture: PathBuf,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Panel {
    P1080,
    P1440,
    H1440,
    H1600,
    H1800,
}

#[derive(Clone, Copy)]
pub(super) enum Bitrate {
    Default,
    Mbps120,
    Mbps240,
}

impl Bitrate {
    pub(super) fn mbps(self) -> Option<u32> {
        match self {
            Self::Default => None,
            Self::Mbps120 => Some(120),
            Self::Mbps240 => Some(240),
        }
    }
}

impl Panel {
    fn select(height: u32, fps: u32) -> std::result::Result<Self, Failure> {
        [
            Self::P1080,
            Self::P1440,
            Self::H1440,
            Self::H1600,
            Self::H1800,
        ]
        .into_iter()
        .find(|panel| panel.height_and_fps() == (height, fps))
        .ok_or(Failure::At(Stage::Approval))
    }

    pub fn height_and_fps(self) -> (u32, u32) {
        match self {
            Self::P1080 => (1080, 60),
            Self::P1440 => (1440, 60),
            Self::H1440 => (1440, 120),
            Self::H1600 => (1600, 120),
            Self::H1800 => (1800, 120),
        }
    }

    pub(super) fn fast_height(self) -> Option<u32> {
        let (height, fps) = self.height_and_fps();
        (fps == 120).then_some(height)
    }

    pub(super) fn mbps(self, rate: Bitrate) -> u32 {
        rate.mbps()
            .unwrap_or(if self.fast_height().is_some() { 60 } else { 8 })
    }

    pub(super) fn tags(self, length: ShareLength, rate: Bitrate) -> ([u8; 4], &'static str) {
        let (prefix, code, greetings) = match self {
            Self::P1080 => (
                b"DSP",
                b'A',
                ["VIEW1", "PLAY1", "MA001", "MA005", "MA015", "MA060"],
            ),
            Self::P1440 => (
                b"DQP",
                b'B',
                ["QHD15", "QHD65", "MB001", "MB005", "MB015", "MB060"],
            ),
            Self::H1440 => (
                b"H14",
                b'C',
                ["H1415", "H1465", "MC001", "MC005", "MC015", "MC060"],
            ),
            Self::H1600 => (
                b"H16",
                b'D',
                ["H1615", "H1665", "MD001", "MD005", "MD015", "MD060"],
            ),
            Self::H1800 => (
                b"H18",
                b'E',
                ["H1815", "H1865", "ME001", "ME005", "ME015", "ME060"],
            ),
        };
        let (duration, index) = length.tag_index();
        let greeting = greetings[index];
        let opening = match rate {
            Bitrate::Default => [prefix[0], prefix[1], prefix[2], duration],
            Bitrate::Mbps120 => [b'B', b'1', code, duration],
            Bitrate::Mbps240 => [b'B', b'2', code, duration],
        };
        (opening, greeting)
    }
}

/// Requested window format and optional bitrate, validated at execution.
#[derive(Clone, Copy)]
pub struct WindowSelection {
    pub height: u32,
    pub fps: u32,
    pub mbps: Option<u32>,
}

/// Requested window format with an explicit bitrate override.
#[derive(Clone, Copy)]
pub struct BitrateSelection {
    pub height: u32,
    pub fps: u32,
    pub mbps: u32,
}

/// Resolved desktop format and rate. The same choice drives execution and evidence.
#[derive(Clone, Copy)]
pub struct DesktopSelection {
    pub(super) panel: Panel,
    pub(super) rate: Bitrate,
}

impl DesktopSelection {
    pub fn new(panel: Panel, mbps: Option<u32>) -> std::result::Result<Self, Failure> {
        let rate = match mbps {
            None => Bitrate::Default,
            Some(120) => Bitrate::Mbps120,
            Some(240) => Bitrate::Mbps240,
            _ => return Err(Failure::At(Stage::Approval)),
        };
        Ok(Self { panel, rate })
    }

    pub fn profile(self) -> Panel {
        self.panel
    }

    pub fn override_mbps(self) -> Option<u32> {
        self.rate.mbps()
    }

    pub fn height_and_fps(self) -> (u32, u32) {
        self.panel.height_and_fps()
    }

    pub fn mbps(self) -> u32 {
        self.panel.mbps(self.rate)
    }
}

/// A single choice binds the native review, authenticated opening,
/// executable pin and child greeting. Gameplay never uses the 1440 path.
pub(super) enum Surface {
    Console,
    Window(Panel, Bitrate),
    Test(super::TestRun),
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

#[cfg(any(test, all(windows, not(feature = "loopback-fixture"))))]
fn review_mode(surface: &Surface, duration: &str) -> String {
    if matches!(surface, Surface::Gameplay(_)) {
        format!(
            "1080p60 · 8 Mbps · {duration}. Starts view only. Both owners must separately approve sharing ALL playback on one selected host output or controlling the built-in test pad. No microphone or system input. Stop in the controls window."
        )
    } else if let Surface::Window(panel, rate) = surface {
        let mbps = panel.mbps(*rate);
        let quality = match rate {
            Bitrate::Default => "Balanced (8 Mbps)".to_owned(),
            _ => format!("{mbps} Mbps"),
        };
        if let Some(height) = panel.fast_height() {
            let width = if height == 1440 { 2560 } else { 2880 };
            format!(
                "View only · GDI · Experimental {width} × {height} · 120 fps target ({mbps} Mbps) · {duration}. Requires a 2560 × 1440 source. Fits with black padding as needed. No fallback, audio or remote input. Select Stop in the app to end this attempt."
            )
        } else if matches!(panel, Panel::P1440) {
            format!(
                "View only · GDI · Experimental 2560 × 1440 at 60 Hz · {quality} · {duration}. Exact source size only. No fallback, audio or remote input. Select Stop in the app to end this attempt."
            )
        } else {
            format!(
                "View only · GDI · 1080p60 · {quality} · {duration}. No audio or remote input. Select Stop in the app to end this attempt."
            )
        }
    } else {
        format!(
            "View only · 1080p60 · 8 Mbps · {duration}. No audio or remote input. Stop with Ctrl+C in this console."
        )
    }
}

#[cfg(all(windows, not(feature = "loopback-fixture")))]
pub(super) struct DisplayReview<'a> {
    pub length: ShareLength,
    pub surface: &'a Surface,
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
                    .arg(length.codec_args().0)
                    .arg(display.adapter.to_string())
                    .arg(display.output.to_string())
                    .arg(&display.device)
                    .arg(&display.luid)
                    .arg(&display.label);
            }
            Self::Laptop(adapter) => {
                command.arg(length.codec_args().1).arg(adapter.to_string());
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
        let duration = length.review_duration(surface);
        let action = match self {
            Self::Host(d) => format!(
                "Listen for up to 60 seconds for the paired laptop at {}?\n\nAfter authentication, review sharing the entire contents of {} (adapter {}, output {}, PCI {}, LUID {}) in a separate prompt. Keep sensitive windows and notifications off this display.",
                profile.client_ip, d.label, d.adapter, d.output, d.device, d.luid
            ),
            Self::Laptop(adapter) if matches!(surface, Surface::Window(..)) => format!(
                "Find your paired PC at {} and view the entire display its owner approves?\n\nUse decoder adapter {adapter}. Keep the screen private.",
                profile.host.ip()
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
        let mode = review_mode(surface, duration);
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
        review: DisplayReview<'_>,
        stopped: &dyn Fn() -> bool,
    ) -> Result<()> {
        let DisplayReview { length, surface } = review;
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
        self.execute(
            length,
            Surface::Window(Panel::P1080, Bitrate::Default),
            cancel,
        )
    }

    /// One experimental view-only 2560 × 1440 attempt. The caller must
    /// supply the separately reviewed 1440 executable and its build pin.
    /// Both peers must explicitly choose the same resolution and length.
    pub fn run_window_1440(
        self,
        length: ShareLength,
        cancel: impl Fn() -> bool,
    ) -> std::result::Result<Report, Failure> {
        self.execute(
            length,
            Surface::Window(Panel::P1440, Bitrate::Default),
            cancel,
        )
    }

    /// One view-only attempt from a 2560 × 1440 source. The chosen output
    /// height selects a dedicated pinned helper and authenticated 120 fps mode.
    pub fn run_window_120(
        self,
        length: ShareLength,
        height: u32,
        cancel: impl Fn() -> bool,
    ) -> std::result::Result<Report, Failure> {
        let panel = Panel::select(height, 120)?;
        self.execute(length, Surface::Window(panel, Bitrate::Default), cancel)
    }

    /// One installed, view-only attempt with a non-default bitrate.
    /// Both owners must explicitly choose the same profile, duration and rate.
    pub fn run_window_bitrate(
        self,
        length: ShareLength,
        selection: BitrateSelection,
        cancel: impl Fn() -> bool,
    ) -> std::result::Result<Report, Failure> {
        let selection = WindowSelection {
            height: selection.height,
            fps: selection.fps,
            mbps: Some(selection.mbps),
        };
        self.run_window_measured(length, selection, cancel)
            .map(|(report, _)| report)
    }

    /// Installed, view-only attempt. A selection without a bitrate uses the profile default.
    /// Only 120 fps hosts observe the two-picture send and wait intervals.
    pub fn run_window_measured(
        self,
        length: ShareLength,
        selection: WindowSelection,
        cancel: impl Fn() -> bool,
    ) -> std::result::Result<(Report, TransportMeasurements), Failure> {
        let surface = Self::window_surface(selection.height, selection.fps, selection.mbps)?;
        self.execute_measured(length, surface, cancel, Recorder::default())
    }

    /// As run_window_measured, retaining a bounded numeric history on
    /// either outcome. Replace any previous attempt even on early refusal.
    pub fn run_window_traced(
        self,
        length: ShareLength,
        selection: WindowSelection,
        cancel: impl Fn() -> bool,
        trace: &mut DesktopTrace,
    ) -> std::result::Result<(Report, TransportMeasurements), Failure> {
        let selection = Panel::select(selection.height, selection.fps)
            .and_then(|panel| DesktopSelection::new(panel, selection.mbps))
            .inspect_err(|_| {
                *trace = DesktopTrace::default();
            })?;
        self.run_selected_traced(length, selection, cancel, trace)
    }

    /// Run a previously resolved choice, retaining the usual trace semantics.
    pub fn run_selected_traced(
        self,
        length: ShareLength,
        selection: DesktopSelection,
        cancel: impl Fn() -> bool,
        trace: &mut DesktopTrace,
    ) -> std::result::Result<(Report, TransportMeasurements), Failure> {
        let collecting = trace.collecting_enabled();
        *trace = DesktopTrace::default();
        let surface = Surface::Window(selection.panel, selection.rate);
        let recorder = if collecting {
            Recorder::collecting()
        } else {
            Recorder::new()
        };
        let result = self.execute_measured(length, surface, cancel, recorder.clone());
        *trace = recorder.finish();
        result
    }

    pub fn run_test(
        self,
        ticket: super::TestRun,
        cancel: impl Fn() -> bool,
        trace: &mut DesktopTrace,
    ) -> std::result::Result<(Report, TransportMeasurements), Failure> {
        let recorder = Recorder::collecting();
        let result = self.execute_measured(
            ShareLength::Trial,
            Surface::Test(ticket),
            cancel,
            recorder.clone(),
        );
        *trace = recorder.finish();
        result
    }

    fn window_surface(
        height: u32,
        fps: u32,
        mbps: Option<u32>,
    ) -> std::result::Result<Surface, Failure> {
        let selection = DesktopSelection::new(Panel::select(height, fps)?, mbps)?;
        Ok(Surface::Window(selection.panel, selection.rate))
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
        self.execute_measured(length, surface, cancel, Recorder::default())
            .map(|(report, _)| report)
    }

    fn execute_measured(
        self,
        length: ShareLength,
        surface: Surface,
        cancel: impl Fn() -> bool,
        recorder: Recorder,
    ) -> std::result::Result<(Report, TransportMeasurements), Failure> {
        let handle = surface.channels().map(Session::handle);
        let stopped = || cancel() || handle.as_ref().is_some_and(Handle::requested);
        if stopped() {
            return Err(Failure::Cancelled);
        }
        recorder.begin(super::Operation::Approval);
        let approval = self.approve(length, surface, &stopped);
        if stopped() {
            return Err(Failure::Cancelled);
        }
        let approved = approval.map_err(|error| {
            recorder.error(error.as_ref());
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
        let result = supervisor::run_measured(approved, stopped, recorder);
        let result = if !matches!(result, Err(Failure::Cleanup)) && fs::remove_file(&fence).is_err()
        {
            Err(Failure::Cleanup)
        } else {
            result
        };
        if let Some(owner) = handle {
            owner.finish();
            let reason = gameplay_reason(&result, &owner, &dir);
            owner.set_reason(reason);
        }
        result
    }
}

fn gameplay_reason(
    result: &std::result::Result<(Report, TransportMeasurements), Failure>,
    owner: &Handle,
    dir: &std::path::Path,
) -> Option<Reason> {
    match &result {
        Err(Failure::At(_) | Failure::Timeout(_))
            if owner.reason() == Some(Reason::HostStopped) =>
        {
            Some(Reason::HostStopped)
        }
        Err(Failure::At(_) | Failure::Timeout(_))
            if SavedPc::for_role(dir, owner.role()).status() == LaptopPairing::Revoked =>
        {
            Some(Reason::Revoked)
        }
        Err(Failure::Timeout(_)) => Some(Reason::Timeout),
        _ => None,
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
    fn minute_choices_bind_profiles_rates_arguments_and_budgets() {
        let profiles = [
            (Panel::P1080, b'A', *b"DSP"),
            (Panel::P1440, b'B', *b"DQP"),
            (Panel::H1440, b'C', *b"H14"),
            (Panel::H1600, b'D', *b"H16"),
            (Panel::H1800, b'E', *b"H18"),
        ];
        let lengths = [
            (ShareLength::OneMinute, 60, b'3', "001", "1m"),
            (ShareLength::FiveMinutes, 300, b'4', "005", "5m"),
            (ShareLength::FifteenMinutes, 900, b'5', "015", "15m"),
            (ShareLength::SixtyMinutes, 3600, b'6', "060", "60m"),
        ];
        let mut tags = std::collections::HashSet::new();
        for (panel, _, _) in profiles {
            for length in [ShareLength::Trial, ShareLength::UpTo65Minutes] {
                for rate in [Bitrate::Default, Bitrate::Mbps120, Bitrate::Mbps240] {
                    assert!(tags.insert(panel.tags(length, rate).0));
                }
            }
        }
        for tag in [*b"PLY1", *b"PLY2", *b"S060", *b"S120"] {
            assert!(tags.insert(tag));
        }
        let host = Endpoint::Host(
            Display::parse("0", "1", "0x2704", "00000000:0000ABCD", "DISPLAY3").unwrap(),
        );
        let laptop = Endpoint::Laptop(7);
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
        for (length, seconds, suffix, minutes, arg) in lengths {
            assert_eq!(length.seconds(), seconds);
            assert_eq!(length.ticks(), seconds * 60);
            assert_eq!(length.ticks_120(), seconds * 120);
            assert_eq!(
                length.transfer(),
                Duration::from_secs(u64::from(seconds) + 15)
            );
            for (endpoint, prefix) in [(&host, "--share-display-"), (&laptop, "--live-display-")] {
                let mut command = Command::new("codec");
                endpoint.configure(&mut command, length);
                assert_eq!(
                    command.get_args().next().unwrap(),
                    std::ffi::OsString::from(format!("{prefix}{arg}"))
                );
                let text = endpoint.review_text(
                    &profile,
                    &[0; 32],
                    length,
                    &Surface::Window(Panel::P1080, Bitrate::Default),
                );
                assert!(text.contains(&format!("up to {} minute", seconds / 60)));
                assert!(text.contains("Select Stop in the app"));
            }
            for (panel, code, prefix) in profiles {
                for (rate, expected_prefix) in [
                    (Bitrate::Default, prefix),
                    (Bitrate::Mbps120, [b'B', b'1', code]),
                    (Bitrate::Mbps240, [b'B', b'2', code]),
                ] {
                    let (tag, greeting) = panel.tags(length, rate);
                    assert_eq!(
                        tag,
                        [
                            expected_prefix[0],
                            expected_prefix[1],
                            expected_prefix[2],
                            suffix
                        ]
                    );
                    assert_eq!(greeting, format!("M{}{minutes}", char::from(code)));
                    assert!(tags.insert(tag));
                }
            }
        }
    }

    #[test]
    fn manual_selection_rejects_unsupported_formats_and_rates() {
        for (height, fps, mbps) in [
            (1080, 120, None),
            (1600, 60, None),
            (1440, 90, Some(120)),
            (1440, 120, Some(60)),
            (1080, 60, Some(8)),
        ] {
            assert!(matches!(
                Share::window_surface(height, fps, mbps),
                Err(Failure::At(Stage::Approval))
            ));
        }
    }

    #[test]
    fn window_calls_reject_invalid_selections_and_clear_trace() {
        let share = Share {
            endpoint: Endpoint::Laptop(0),
            executable: PathBuf::new(),
            expected_sha256: [0; 32],
            #[cfg(feature = "loopback-fixture")]
            fixture: PathBuf::new(),
        };
        let mut trace = DesktopTrace::collecting();
        trace.attempt = Some(([1; 16], [2; 32]));
        let invalid = WindowSelection {
            height: 1080,
            fps: 120,
            mbps: None,
        };
        assert!(matches!(
            share
                .clone()
                .run_window_traced(ShareLength::Trial, invalid, || false, &mut trace),
            Err(Failure::At(Stage::Approval))
        ));
        assert!(trace.attempt.is_none());
        trace.attempt = Some(([1; 16], [2; 32]));
        let invalid_rate = WindowSelection {
            height: 1080,
            fps: 60,
            mbps: Some(8),
        };
        assert!(matches!(
            share
                .clone()
                .run_window_traced(ShareLength::Trial, invalid_rate, || false, &mut trace),
            Err(Failure::At(Stage::Approval))
        ));
        assert!(trace.attempt.is_none());
        let invalid_rate = BitrateSelection {
            height: 1080,
            fps: 60,
            mbps: 8,
        };
        assert!(matches!(
            share
                .clone()
                .run_window_bitrate(ShareLength::Trial, invalid_rate, || false),
            Err(Failure::At(Stage::Approval))
        ));
        let invalid_rate = WindowSelection {
            height: 1080,
            fps: 60,
            mbps: Some(8),
        };
        assert!(matches!(
            share.run_window_measured(ShareLength::Trial, invalid_rate, || false),
            Err(Failure::At(Stage::Approval))
        ));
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
        let share = host.review_text(
            &profile,
            &pin,
            long,
            &Surface::Window(Panel::P1080, Bitrate::Default),
        );
        let view = laptop.review_text(
            &profile,
            &pin,
            short,
            &Surface::Window(Panel::P1080, Bitrate::Default),
        );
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
        assert!(view.contains("Find your paired PC at 127.0.0.1 and view"));
        let cli_view = laptop.review_text(&profile, &pin, short, &Surface::Console);
        assert!(cli_view.contains("Connect once to your paired PC at 127.0.0.1:8000"));
        assert!(view.contains("decoder adapter 7"));
        assert!(view.contains("15 seconds") && !view.contains("65 minutes"));
        for (endpoint, length) in [(&host, long), (&laptop, short)] {
            for panel in [
                Panel::P1080,
                Panel::P1440,
                Panel::H1440,
                Panel::H1600,
                Panel::H1800,
            ] {
                for (rate, expected) in [
                    (Bitrate::Mbps120, "120 Mbps"),
                    (Bitrate::Mbps240, "240 Mbps"),
                ] {
                    let text =
                        endpoint.review_text(&profile, &pin, length, &Surface::Window(panel, rate));
                    assert!(text.contains(expected));
                    assert!(!text.contains("Balanced") && !text.contains("60 Mbps"));
                    assert!(text.contains("View only"));
                }
            }
            for output in [Panel::H1440, Panel::H1600, Panel::H1800] {
                let text = endpoint.review_text(
                    &profile,
                    &pin,
                    length,
                    &Surface::Window(output, Bitrate::Default),
                );
                assert!(text.contains(&format!(
                    "× {} · 120 fps target (60 Mbps)",
                    output.fast_height().unwrap()
                )));
                assert!(text.contains("Requires a 2560 × 1440 source"));
                assert!(text.contains("No fallback, audio or remote input"));
                assert_eq!(text.contains("1800 ticks (15 seconds)"), length == short);
                assert_eq!(text.contains("65 minutes"), length == long);
                assert!(!text.contains("Balanced"));
            }
            let high = endpoint.review_text(
                &profile,
                &pin,
                length,
                &Surface::Window(Panel::P1440, Bitrate::Default),
            );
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
