pub mod build;
pub mod compare;
pub mod lifecycle;
pub mod notices;
pub mod release;
pub mod windows_runner;

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::path::Path;

use anyhow::{Context, Result, ensure};
use first_run_kit::{read_program, verify_motion_pins};
use windows_packages::TARGET;

pub const SETUP: &str = "Stream-IO-Setup.exe";
pub const INVENTORY: &str = "INVENTORY.txt";
pub const NOTICES: &str = "THIRD-PARTY-NOTICES.txt";
pub const LAUNCHER: &str = "Stream-IO Uninstaller.exe";
pub const FIRST_RUN: &str = "stream-io-first-run.exe";
pub const WINDOW: &str = "stream-io-setup-window.exe";
pub const GUIDE: &str = "Start-Here.txt";
pub const TOOLS: &str = "tools/windows-hardware";
pub const SETUP_INPUTS: &[&str] = &["installer.iss", "icon.ico", "wizard.png", "mark.png"];
pub const DOCS: &[(&str, &str)] = &[
    (GUIDE, "tools/windows-hardware/Start-Here.txt"),
    (
        "Hardware-Test-Guide.txt",
        "docs/release/hardware-test-guide.md",
    ),
    ("LICENSE.md", "LICENSE.md"),
];
pub const COMMON: &[&str] = &[
    FIRST_RUN,
    WINDOW,
    "stream-io-live-test.exe",
    "stream-io-share.exe",
    "stream-io-audio-output.exe",
    "stream-io-input-fixture.exe",
    "windows_preflight.exe",
    LAUNCHER,
];
const HOST: &[&str] = &[
    "stream-io-pair.exe",
    "stream-io-host.exe",
    "video-encode.exe",
    "video-share.exe",
    "video-share-1440.exe",
    "dxgi-routing.exe",
    "video-share-1440-120.exe",
    "video-share-1600-120.exe",
    "video-share-1800-120.exe",
];
const LAPTOP: &[&str] = &[
    "stream-io-laptop-shell.exe",
    "video-decode.exe",
    "video-decode-1440.exe",
    "video-decode-1440-120.exe",
    "video-decode-1600-120.exe",
    "video-decode-1800-120.exe",
];
pub const GUI: &[&str] = &[
    LAUNCHER,
    FIRST_RUN,
    WINDOW,
    "stream-io-pair.exe",
    "stream-io-laptop-shell.exe",
];

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum Role {
    Host,
    Laptop,
}

impl Role {
    pub const ALL: [Self; 2] = [Self::Host, Self::Laptop];

    pub fn id(self) -> &'static str {
        match self {
            Self::Host => "host",
            Self::Laptop => "laptop",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Host => "Host",
            Self::Laptop => "Laptop",
        }
    }

    pub fn installer(self) -> &'static str {
        match self {
            Self::Host => "Stream-IO-Desktop.exe",
            Self::Laptop => "Stream-IO-Laptop.exe",
        }
    }

    pub fn programs(self) -> impl Iterator<Item = &'static str> {
        COMMON
            .iter()
            .chain(match self {
                Self::Host => HOST,
                Self::Laptop => LAPTOP,
            })
            .copied()
    }

    pub fn payload(self) -> BTreeSet<&'static str> {
        self.programs()
            .chain(DOCS.iter().map(|(name, _)| *name))
            .chain([NOTICES])
            .collect()
    }
}

pub type Hashes = BTreeMap<String, String>;

pub fn inventory(revision: &str, tag: &str, hashes: &BTreeMap<Role, Hashes>) -> Result<Vec<u8>> {
    let mut buffer = format!(
        "Source {revision}\nTag {tag}\nTarget {TARGET}\nUnsigned hardware preview\nSHA-256\n"
    );
    for role in Role::ALL {
        let hashes = hashes.get(&role).context("Missing role inventory")?;
        ensure!(
            hashes.keys().map(String::as_str).collect::<BTreeSet<_>>() == role.payload(),
            "Unexpected {} inventory",
            role.id()
        );
        for (name, hash) in hashes {
            writeln!(buffer, "{hash}  {}/{name}", role.id())?;
        }
    }
    Ok(buffer.into_bytes())
}

pub fn verify_pins(folder: &Path, role: Role, hashes: &Hashes) -> Result<()> {
    verify_motion_pins(folder, hashes)?;
    let window = read_program(&folder.join(WINDOW))?;
    for name in build::DESKTOP_HELPERS {
        if role.programs().any(|program| program == name) {
            ensure!(
                contains(
                    &window,
                    hashes
                        .get(name)
                        .context("Missing desktop hash")?
                        .to_ascii_uppercase()
                        .as_bytes()
                ),
                "Missing desktop pin for {name}"
            );
        }
    }
    Ok(())
}

pub fn payload_script<'a>(names: impl IntoIterator<Item = &'a str>) -> String {
    names
        .into_iter()
        .map(|name| format!("Source: \"{name}\"; DestDir: \"{{app}}\"; Flags: ignoreversion\n"))
        .collect()
}

fn contains(bytes: &[u8], needle: &[u8]) -> bool {
    bytes.windows(needle.len()).any(|window| window == needle)
}
