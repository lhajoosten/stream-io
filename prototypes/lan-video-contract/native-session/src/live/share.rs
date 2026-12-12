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

    #[cfg(all(windows, not(feature = "loopback-fixture")))]
    pub(super) fn confirm(
        &self,
        profile: &Profile,
        pin: &[u8; 32],
        length: ShareLength,
        channels: Option<&Session>,
        stopped: &dyn Fn() -> bool,
    ) -> Result<()> {
        use std::time::Instant;
        let duration = match length {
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
        let mode = if channels.is_some() {
            format!(
                "1080p60 · 8 Mbps · {duration}. Starts view only. Both owners must separately approve sharing ALL playback on one selected host output or controlling the built-in test pad. No microphone or system input. Stop in the controls window."
            )
        } else {
            format!(
                "View only · 1080p60 · 8 Mbps · {duration}. No audio or remote input. Stop with Ctrl+C in this console."
            )
        };
        let prompt = format!(
            "{action}\n\n{mode}\n\nCheck the enrolled peer certificate SHA-256\n{peer}\n\nCheck the reviewed local codec SHA-256\n{executable}\n\nApprove only this attempt within 60 seconds."
        );
        let started = Instant::now();
        let approved = if let Some(session) = channels {
            let yes = prompt::confirm(&prompt, stopped, started);
            if !stopped() && started.elapsed() >= Duration::from_secs(60) {
                session.handle().set_reason(Some(Reason::Timeout));
                return Err("display approval expired".into());
            }
            yes
        } else {
            crate::desktop::confirm(&prompt)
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
        channels: Option<Session>,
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
        request.approve_mode(Mode::Display(self.endpoint, length, channels), stopped)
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
        self.execute(length, None, cancel)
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
        self.execute(length, Some(session), cancel)
    }

    fn execute(
        self,
        length: ShareLength,
        channels: Option<Session>,
        cancel: impl Fn() -> bool,
    ) -> std::result::Result<Report, Failure> {
        let handle = channels.as_ref().map(Session::handle);
        let stopped = || cancel() || handle.as_ref().is_some_and(Handle::requested);
        if stopped() {
            return Err(Failure::Cancelled);
        }
        let approval = self.approve(length, channels, &stopped);
        if stopped() {
            return Err(Failure::Cancelled);
        }
        let approved = approval.map_err(|_| {
            if handle.as_ref().and_then(Handle::reason) == Some(Reason::Timeout) {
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
