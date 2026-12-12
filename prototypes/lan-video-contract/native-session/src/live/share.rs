//! A display request is single-use, cannot restore or save synthetic preferences
//! and cannot be passed to the live test's retry API.
use super::{
    Failure, Preset, Profile, Report, Request, Result, Role, Stage, approval::Mode, supervisor,
};
use crate::policy;
use std::{
    fs::{self, File},
    path::PathBuf,
    process::{Command, Stdio},
};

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

    pub(super) fn configure(&self, command: &mut Command) {
        command.stdin(Stdio::piped());
        match self {
            Self::Host(display) => {
                command
                    .arg("--share-display-once")
                    .arg(display.adapter.to_string())
                    .arg(display.output.to_string())
                    .arg(&display.device)
                    .arg(&display.luid)
                    .arg(&display.label);
            }
            Self::Laptop(adapter) => {
                command.arg("--live-display").arg(adapter.to_string());
            }
        }
    }

    #[cfg(all(windows, not(feature = "loopback-fixture")))]
    pub(super) fn confirm(&self, profile: &Profile, pin: &[u8; 32]) -> Result<()> {
        use std::time::{Duration, Instant};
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
        let prompt = format!(
            "{action}\n\nView only · 1080p60 · 8 Mbps · up to 900 ticks (15 seconds). No audio or remote input. Stop with Ctrl+C in this console.\n\nCheck the enrolled peer certificate SHA-256\n{peer}\n\nCheck the reviewed local codec SHA-256\n{executable}\n\nApprove only this attempt within 60 seconds."
        );
        let started = Instant::now();
        if !crate::desktop::confirm(&prompt) || started.elapsed() >= Duration::from_secs(60) {
            return Err("display approval declined or expired".into());
        }
        Ok(())
    }
}

impl Share {
    fn approve(self) -> Result<super::Approved> {
        let request = Request {
            role: self.endpoint.role(),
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
        request.approve_mode(Mode::Display(self.endpoint))
    }

    /// Run once on a dedicated native worker. No connection or child exists
    /// while the first local prompt is open. Subsequent Stop is supervised.
    pub fn run(self, cancel: impl Fn() -> bool) -> std::result::Result<Report, Failure> {
        if cancel() {
            return Err(Failure::Cancelled);
        }
        let approved = self.approve().map_err(|_| Failure::At(Stage::Approval))?;
        if cancel() {
            return Err(Failure::Cancelled);
        }
        // Exclude overlapping attempts without holding the enrollment lock.
        // Leave an empty fence after a crash or unconfirmed cleanup. A later
        // process cannot prove that the previous encoder/viewer has stopped.
        let fence = approved.dir.join("share.active");
        File::create_new(&fence).map_err(|_| Failure::Cleanup)?;
        let result = supervisor::run(approved, cancel);
        if !matches!(result, Err(Failure::Cleanup)) {
            fs::remove_file(fence).map_err(|_| Failure::Cleanup)?;
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
