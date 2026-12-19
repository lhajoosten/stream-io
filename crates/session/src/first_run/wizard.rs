use super::{
    LaptopPairing, Preparation, Profile, Role, SavedPc, Setup, form, installed_role,
    pairing_status, private_directory,
};
use crate::{
    check_storage,
    desktop::{self, dialog},
    local::local,
    policy,
};
use std::path::{Path, PathBuf};
use windows_sys::Win32::UI::WindowsAndMessaging::{MB_ICONINFORMATION, MB_ICONWARNING, MB_OK};

mod bluetooth;
mod invitation;
mod network;
mod pairing;
mod progress;

use invitation::Lan;

type Step<T> = std::result::Result<T, &'static str>;
const STORAGE: &str = "Check the installed role and close other pairing windows. Check the owner-only folders under %LOCALAPPDATA%\\StreamIO on a fixed local drive and try again. Never delete policy or lock files.";
const CHANGED: &str = "Cannot verify the same local pairing. Check the device role, addresses, certificate dates and current approval. Do not connect. Review the pairing on each device.";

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
    if form::revoke(&format!(
        "{details}\n\nRevoke pairing on this device and end active access? The other device keeps its approval."
    ).replace('\n', "\r\n")) {
        check_storage(dir).map_err(|_| STORAGE)?;
        policy::commit_with(dir, policy::CommitContext { role, mode: policy::LockMode::Try }, Some(before), None, || Ok(()))
            .map_err(|_| "Could not revoke the same pairing. Close any sessions, keep both devices offline and check local approval again.")?;
        dialog(
            "Revoked here. Revoke on the other device too. Pair again with a fresh code on both devices.",
            MB_ICONINFORMATION | MB_OK,
        );
    }
    Ok(())
}

fn directory() -> Step<PathBuf> {
    let dir = desktop::directory().map_err(|_| STORAGE)?;
    let app = dir.parent().ok_or(STORAGE)?;
    if !local(app.parent().ok_or(STORAGE)?) || !local_or_absent(app) || !local_or_absent(&dir) {
        return Err(STORAGE);
    }
    Ok(dir)
}

pub fn home_status(role: Role) -> &'static str {
    directory().map_or("unavailable", |dir| pairing_status(&dir, role))
}

fn manage(role: Role) -> Step<()> {
    let dir = directory()?;
    let peer = SavedPc::for_role(&dir, role);
    match peer.status() {
        LaptopPairing::Approved if peer.checked_here(&dir) => {
            let profile = Profile::load(&dir, role).map_err(|_| CHANGED)?;
            review(&dir, role, &peer, Some(&profile))
        }
        LaptopPairing::Approved | LaptopPairing::Unreadable => review(&dir, role, &peer, None),
        status => {
            if let Some(selected) = pairing::enroll(&dir, role, status == LaptopPairing::Revoked)?
                && !selected.checked_here(&dir)
            {
                return Err(CHANGED);
            }
            Ok(())
        }
    }
}

// The home controller runs this on a dedicated native dialog thread.
// Review and pairing end here. Neither path opens a session or trial.
pub fn home_manage(role: Role) {
    if let Err(message) = manage(role) {
        dialog(message, MB_ICONWARNING | MB_OK);
    }
}

fn choose_role() -> Option<Role> {
    form::choose(
        "Which device is this? Start on the gaming PC.\r\nKeep both devices nearby on the same private network. Pairing needs your approval on each screen.",
        "&Gaming PC",
        "&Laptop",
        "&Close",
    ).map(|host| if host { Role::Host } else { Role::Laptop })
}

fn run() -> Step<()> {
    let pins = (
        option_env!("STREAM_IO_WINDOW_SHA256"),
        option_env!("STREAM_IO_ENCODE_SHA256"),
        option_env!("STREAM_IO_DECODE_SHA256"),
    );
    if pins == (None, None, None) {
        return run_standalone();
    }

    run_installed(pins)
}

fn run_installed(pins: (Option<&str>, Option<&str>, Option<&str>)) -> Step<()> {
    const KIT: &str = "Could not verify Stream I/O. Check the installed role, setup window and codec against the same reviewed build.";
    let current = std::env::current_exe().map_err(|_| KIT)?;
    let folder = current.parent().filter(|path| local(path)).ok_or(KIT)?;
    let Some(role) = installed_role(folder)
        .map_err(|_| KIT)?
        .or_else(choose_role)
    else {
        return Ok(());
    };
    let codec_pin = match role {
        Role::Host => pins.1,
        Role::Laptop => pins.2,
    };
    let mut setup =
        Setup::new(folder, role, pins.0.ok_or(KIT)?, codec_pin.ok_or(KIT)?).map_err(|_| KIT)?;
    let mut child = setup.command.spawn().map_err(|_| KIT)?;
    drop(setup);
    if !child.wait().is_ok_and(|status| status.success()) {
        return Err(
            "Stream I/O closed unexpectedly. Check both devices and confirm cleanup before testing again.",
        );
    }
    Ok(())
}

fn run_standalone() -> Step<()> {
    // Standalone developer build, pairing only.
    if let Some(role) = choose_role() {
        manage(role)?;
        if home_status(role) == "paired" {
            dialog(
                "Paired here. Check approval on the other device before testing.",
                MB_ICONINFORMATION | MB_OK,
            );
        }
    }
    Ok(())
}

pub fn start() {
    if let Err(message) = run() {
        dialog(message, MB_ICONWARNING | MB_OK);
    }
}
