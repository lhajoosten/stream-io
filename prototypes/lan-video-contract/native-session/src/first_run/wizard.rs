use super::{
    Endpoints, LaptopPairing, Pinned, Preparation, Profile, Role, SavedPc, Setup, codec,
    credentials,
    form::{choose, input},
    private_directory,
};
use crate::{
    desktop::{self, confirm, dialog},
    local::local,
};
use std::path::Path;
use windows_sys::Win32::UI::WindowsAndMessaging::{MB_ICONWARNING, MB_OK};

type Step<T> = std::result::Result<T, &'static str>;
const STORAGE: &str = "Close other first run windows. Check the owner-only folders under %LOCALAPPDATA%\\StreamIO on a fixed local drive and try again. Never delete policy or lock files.";
const CHANGED: &str = "Cannot verify the same local pairing. Check the device role, addresses, certificate dates and current approval. Do not connect. Reopen First run to review the pairing.";
const TRANSFER: &str = "Could not verify the public files. Copy only the requested files to %LOCALAPPDATA%\\StreamIO\\Exchange using the owner’s private channel. Check the addresses and clocks on both devices, then resume.";
const TOOL: &str = "Check your approved native OpenSSL 3 installation and its independent SHA-256. Use C:\\Program Files\\OpenSSL\\bin or C:\\Program Files\\OpenSSL-Win64\\bin. No installation or download is automatic.";

fn local_or_absent(path: &Path) -> bool {
    match path.symlink_metadata() {
        Ok(meta) => meta.is_dir() && local(path),
        Err(error) => error.kind() == std::io::ErrorKind::NotFound,
    }
}

fn device(role: Role) -> &'static str {
    if role == Role::Host {
        "Gaming PC"
    } else {
        "Laptop"
    }
}

fn create(draft: &Preparation) -> Step<bool> {
    let instructions = match draft.role {
        Role::Host => {
            "Gaming PC · Before continuing, copy only laptop.csr from the laptop into %LOCALAPPDATA%\\StreamIO\\Exchange on this PC. Use the owner’s private channel. Verify both private addresses."
        }
        Role::Laptop => {
            "Laptop · Agree on both private addresses and an unused port. Create the laptop key here. The next step exports only a public request. Keep the Pair folder private."
        }
    };
    let endpoints = loop {
        let Some([pc, client]) = input(
            instructions,
            ["&Gaming PC · private IPv4:port", "&Laptop · private IPv4"],
            "&Next",
        ) else {
            return Ok(false);
        };
        if let Ok(endpoints) = Endpoints::parse(&pc, &client) {
            break endpoints;
        }
        dialog(
            "Enter two different private IPv4 addresses. Include the approved port (1–65535) after the gaming PC address.",
            MB_ICONWARNING | MB_OK,
        );
    };
    let path = credentials::installation().ok_or(TOOL)?;
    let Some([pin]) = input(
        &format!(
            "Create fresh keys using your reviewed installation at {}. This replaces any unfinished draft. Use a SHA-256 from an independent build record. Never copy a key or the Pair folder.",
            path.display()
        ),
        ["&OpenSSL 3 executable SHA-256 · 64 hex digits"],
        "&Create keys",
    ) else {
        return Ok(false);
    };
    let tool = Pinned::open(path, "openssl.exe", &pin).map_err(|_| TOOL)?;
    draft.prepare(&tool, endpoints, |digest| {
        confirm(&format!(
            "Sign the laptop’s public request for {}?\n\nCompare EVERY group with the laptop before signing laptop.csr. Choose No if anything differs.\n\nSHA-256\n{digest}", endpoints.client
        ))
    }).map_err(|_| "Could not prepare credentials. Check OpenSSL 3, owner-only storage and the laptop request on the PC. Close both guides and retry. Never exchange private keys.")
}

fn prepare(dir: &Path, role: Role) -> Step<Option<SavedPc>> {
    let parent = dir.parent().ok_or(STORAGE)?;
    if !parent.try_exists().map_err(|_| STORAGE)? {
        private_directory(parent).map_err(|_| STORAGE)?;
    }
    let draft = Preparation::begin(dir, role).map_err(|_| STORAGE)?;
    let resume = if let Ok(endpoints) = draft.resume() {
        let Some(resume) = choose(
            &format!(
                "{} · Unfinished setup\r\nGaming PC {}     Laptop {}\r\nResume only if the addresses still match. Choose New keys to replace this draft.",
                device(role),
                endpoints.host,
                endpoints.client
            ),
            "&Resume",
            "&New keys",
            "Cancel",
        ) else {
            return Ok(None);
        };
        resume
    } else {
        false
    };
    if !resume && !create(&draft)? {
        return Ok(None);
    }
    let handoff = match draft.export().map_err(|_| STORAGE)? {
        Some(digest) => format!(
            "Open First run on the gaming PC. Choose Gaming PC, then Create or resume to prepare its Exchange folder.\n\nCopy only laptop.csr between the two %LOCALAPPDATA%\\StreamIO\\Exchange folders using your private channel. Compare EVERY group with the PC before signing.\n\nSHA-256\n{digest}\n\nWait for the PC to return pair-root.der, gaming-pc.der and laptop.der. Copy them into Exchange here. Never copy Pair.\n\nReady to review the certificates? Choose No to resume later."
        ),
        None => "Using the owner’s private channel, copy only pair-root.der, gaming-pc.der and laptop.der from %LOCALAPPDATA%\\StreamIO\\Exchange to the laptop’s Exchange folder. Never copy Pair.\n\nOpen the certificate review on the laptop too. Both devices must approve independently.\n\nReady to compare? Choose No to resume later.".to_owned(),
    };
    if !confirm(&handoff) {
        return Ok(None);
    }
    draft.candidate().map_err(|_| TRANSFER)?;
    if !draft.review(confirm).map_err(|_| "Could not save this approval. Check for changed files, a previous peer key or a busy profile. Keep both devices offline. After revocation, create new keys on both devices.")? {
        return Ok(None);
    }
    Ok(Some(SavedPc::for_role(dir, role)))
}

fn open_motion(dir: &Path, role: Role, peer: &SavedPc) -> Step<()> {
    let Some(fields) = input(
        &format!(
            "{} · Use the approved adapter and independent build hashes for the files beside First run. Both devices need approval. Screen sharing, audio and input stay off.",
            device(role)
        ),
        [
            "&Adapter index",
            "&Setup window · stream-io-setup-window.exe SHA-256",
            &format!("&Codec · {} SHA-256", codec(role)),
        ],
        "&Verify files",
    ) else {
        return Ok(());
    };
    let current = std::env::current_exe().map_err(|_| STORAGE)?;
    let setup = Setup::new(current.parent().ok_or(STORAGE)?, role, fields)
        .map_err(|_| "Check the adapter number, 64-digit SHA-256 values and reviewed local files beside First run. Do not launch an unverified build.")?;
    if !confirm(
        "Open the generated motion test controls? This does not start a test.\n\nSelect the same preset on both devices. Review and approve once on the PC first, then on the laptop within 60 seconds. Compare both results. Stop on either device to end the test.",
    ) {
        return Ok(());
    }
    if desktop::directory().map_err(|_| CHANGED)? != dir {
        return Err(CHANGED);
    }
    let mut child = setup
        .dispatch(dir, role, peer, |command| Ok(command.spawn()?))
        .map_err(
            |_| "Could not open the setup window. Recheck local approval and the reviewed build.",
        )?;
    if !child.wait().is_ok_and(|status| status.success()) {
        return Err(
            "Setup window closed unexpectedly. Check both devices and confirm cleanup before testing again.",
        );
    }
    Ok(())
}

fn run() -> Step<()> {
    let role = match choose(
        "Which device is this? Start on the laptop.\r\nUse only an owner-approved pair on a private network. Nothing connects during pairing. For practice, open the separate offline demo.",
        "&Gaming PC",
        "&Laptop",
        "Close",
    ) {
        Some(true) => Role::Host,
        Some(false) => Role::Laptop,
        None => return Ok(()),
    };
    let dir = desktop::directory().map_err(|_| STORAGE)?;
    let app = dir.parent().ok_or(STORAGE)?;
    if !local(app.parent().ok_or(STORAGE)?) || !local_or_absent(app) || !local_or_absent(&dir) {
        return Err(STORAGE);
    }
    let peer = SavedPc::for_role(&dir, role);
    let peer = match peer.status() {
        LaptopPairing::Approved if peer.checked_here(&dir) => peer,
        LaptopPairing::Approved | LaptopPairing::Unreadable => {
            // Keep revocation available even after expiry or missing credentials.
            desktop::manage(role);
            return Ok(());
        }
        status => {
            let action = if status == LaptopPairing::Revoked {
                "Revoked here. Both devices need fresh credentials."
            } else {
                "No pairing saved here."
            };
            let next = choose(
                &format!(
                    "{} · {action}\r\nCreate keys with a reviewed native OpenSSL 3 installation or select the dedicated owner-only profile already in %LOCALAPPDATA%\\StreamIO\\Pair. No automatic connection.",
                    device(role)
                ),
                "C&reate or resume",
                "&Use local profile",
                "Cancel",
            );
            let selected = match next {
                Some(true) => prepare(&dir, role)?,
                Some(false) => {
                    Profile::load(&dir, role).map_err(|_| "Use a complete, unexpired Stream I/O profile for this role. For new credentials, reopen First run and choose Create or resume.")?;
                    desktop::review_here(role).map(|(_, peer)| peer)
                }
                None => None,
            };
            let Some(selected) = selected else {
                return Ok(());
            };
            selected
        }
    };
    let profile = Profile::load(&dir, role).map_err(|_| CHANGED)?;
    if !peer.checked_here(&dir) {
        return Err(CHANGED);
    }
    let saved = match role {
        Role::Host => "No screen, audio or input permission.",
        Role::Laptop if peer.saved_playback(&dir).is_none() => {
            "No saved preset. Select a preset to test."
        }
        Role::Laptop => "A saved preset is available for review.",
    };
    match choose(
        &format!(
            "{} · Paired here. Remote approval and availability are unchecked.\r\nGaming PC {}     Laptop {}\r\n{saved}\r\nTest only if both addresses and approvals still match.",
            device(role),
            profile.host,
            profile.client_ip
        ),
        "&Motion test",
        "&Review pairing",
        "Home",
    ) {
        Some(true) => open_motion(&dir, role, &peer)?,
        Some(false) => {
            if !peer.checked_here(&dir) {
                return Err(CHANGED);
            }
            if confirm(&format!(
                "Local approval only. Compare every SHA-256 group with the other device.\n\n{}\n\nContinue to manage or revoke this pairing? Choose No to return home.",
                profile.fingerprints()
            )) {
                desktop::manage(role);
            }
        }
        None => (),
    }
    Ok(())
}

pub fn start() {
    if let Err(message) = run() {
        dialog(message, MB_ICONWARNING | MB_OK);
    }
}
