use super::{
    LaptopPairing, Preparation, Profile, Role, SavedPc, Setup, codec,
    form::{choose, input},
    private_directory,
};
use crate::{
    check_storage,
    desktop::{self, confirm, dialog},
    local::local,
    policy,
};
use std::path::Path;
use windows_sys::Win32::UI::WindowsAndMessaging::{MB_ICONINFORMATION, MB_OK};

mod bluetooth;
mod invitation;
mod network;
mod pairing;
mod progress;

use invitation::Lan;

type Step<T> = std::result::Result<T, &'static str>;
const STORAGE: &str = "Close other first run windows. Check the owner-only folders under %LOCALAPPDATA%\\StreamIO on a fixed local drive and try again. Never delete policy or lock files.";
const CHANGED: &str = "Cannot verify the same local pairing. Check the device role, addresses, certificate dates and current approval. Do not connect. Reopen First run to review the pairing.";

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

fn open_motion(dir: &Path, role: Role, peer: &SavedPc) -> Step<()> {
    let codec_pin = match role {
        Role::Host => option_env!("STREAM_IO_ENCODE_SHA256"),
        Role::Laptop => option_env!("STREAM_IO_DECODE_SHA256"),
    };
    let (Some(window_pin), Some(codec_pin)) = (option_env!("STREAM_IO_WINDOW_SHA256"), codec_pin)
    else {
        return Err(
            "Motion test is unavailable in this build. Use First Run from the matching reviewed kit. Your local pairing is unchanged.",
        );
    };
    let Some([adapter]) = input(
        &format!(
            "{} · Enter your approved graphics adapter index. First Run will verify the setup window and {} against this kit. Screen sharing, audio and input stay off.",
            device(role),
            codec(role)
        ),
        ["&Adapter index"],
        "&Verify files",
    ) else {
        return Ok(());
    };
    let current = std::env::current_exe().map_err(|_| STORAGE)?;
    let fields = [adapter, window_pin.to_owned(), codec_pin.to_owned()];
    let setup = Setup::new(current.parent().ok_or(STORAGE)?, role, fields)
        .map_err(|_| "Check the adapter number and use the matching setup window and codec from this kit. Do not launch an unverified build.")?;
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

// Keep revocation available even when a key is missing or expired. This
// path can only retire the reviewed approval, never approve a local file.
fn review(dir: &Path, role: Role, peer: &SavedPc, profile: Option<&Profile>) -> Step<()> {
    check_storage(dir).map_err(|_| STORAGE)?;
    let before = policy::snapshot_with(dir, role, policy::LockMode::Try)
        .map_err(|_| STORAGE)?
        .filter(|policy| policy.active)
        .ok_or(CHANGED)?;
    if SavedPc::for_role(dir, role) != *peer {
        return Err(CHANGED);
    }
    let details = if let Some(profile) = profile {
        if !peer.checked_here(dir)
            || Profile::load(dir, role).map_err(|_| CHANGED)?.binding() != profile.binding()
        {
            return Err(CHANGED);
        }
        format!(
            "Local approval only. Compare these fingerprints on both devices.\n\n{}",
            profile.fingerprints()
        )
    } else {
        "Could not verify the saved pairing. Keep both devices offline. You can still revoke this approval.".to_owned()
    };
    if confirm(&format!(
        "{details}\n\nRevoke pairing on this device and end active access? The other device keeps its approval. Choose No to keep this pairing."
    )) {
        check_storage(dir).map_err(|_| STORAGE)?;
        policy::commit_with(dir, role, Some(before), None, policy::LockMode::Try, || Ok(()))
            .map_err(|_| "Could not revoke the same pairing. Close any sessions, keep both devices offline and check local approval again.")?;
        dialog(
            "Revoked here. Revoke on the other device too. Pair again with a fresh code on both devices.",
            MB_ICONINFORMATION | MB_OK,
        );
    }
    Ok(())
}

fn run() -> Step<()> {
    let role = match choose(
        "Which device is this? Start on the gaming PC.\r\nKeep both devices nearby on the same private network. Pairing needs your approval on each screen. It does not start a stream.",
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
            return review(&dir, role, &peer, None);
        }
        status => {
            let Some(selected) = pairing::enroll(&dir, role, status == LaptopPairing::Revoked)?
            else {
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
        Some(false) => review(&dir, role, &peer, Some(&profile))?,
        None => (),
    }
    Ok(())
}

pub fn start() {
    while let Err(message) = run() {
        if !confirm(&format!(
            "{message}\n\nReturn to device choice? Any new attempt needs a fresh code."
        )) {
            break;
        }
    }
}
