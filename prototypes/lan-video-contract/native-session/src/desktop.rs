//! Native owner prompts, separate from the WebView and its simulated hosts.
use super::{Change, LaptopPairing, Result, ReviewError, Role, SavedPc, guided_review};
use std::path::PathBuf;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    IDNO, IDYES, MB_DEFBUTTON2, MB_DEFBUTTON3, MB_ICONINFORMATION, MB_ICONWARNING, MB_OK,
    MB_TASKMODAL, MB_YESNO, MB_YESNOCANCEL, MessageBoxW,
};

pub fn directory() -> Result<PathBuf> {
    let base = PathBuf::from(std::env::var_os("LOCALAPPDATA").ok_or("missing app directory")?);
    use std::path::{Component, Prefix};
    // Reject UNC profiles before reading any local status on either device.
    if !base.is_absolute()
        || !matches!(base.components().next(),
        Some(Component::Prefix(root)) if matches!(root.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_)))
    {
        return Err("invalid app directory".into());
    }
    Ok(base.join("StreamIO").join("Pair"))
}

fn dialog(message: &str, style: u32) -> i32 {
    let title = windows_sys::w!("Stream I/O — Native session");
    let text: Vec<u16> = message.encode_utf16().chain([0]).collect();
    // SAFETY: user32 reads the two NUL-terminated UTF-16 strings synchronously
    // on this UI thread. Neither pointer escapes. No parent HWND, callback,
    // foreign allocation or Rust unwinding crosses the system ABI boundary.
    unsafe { MessageBoxW(0, text.as_ptr(), title, style | MB_TASKMODAL) }
}

pub fn confirm(question: &str) -> bool {
    dialog(question, MB_ICONWARNING | MB_YESNO | MB_DEFBUTTON2) == IDYES
}

fn proceed(message: &str) -> bool {
    dialog(message, MB_ICONINFORMATION | MB_YESNO | MB_DEFBUTTON2) == IDYES
}

fn review_here(role: Role) -> Option<(PathBuf, SavedPc)> {
    let prerequisites = role.prerequisites();
    let mut resume = None;
    let dir = directory().ok();
    let result = dir.as_ref().ok_or(ReviewError::Unreadable).and_then(|dir| {
        let introduction = |message: &str| {
            // The policy may still say active after an interrupted revocation.
            // Never present that as usable approval. Leave recovery reachable
            // even if the private key is missing or the certificate expired.
            let peer = SavedPc::for_role(dir, role);
            let progress = if peer.status() == LaptopPairing::Unreadable {
                "Incomplete or busy local pairing. Keep both apps offline. Continue only to retry a failed revocation. Choose No to close."
            } else if peer.status() == LaptopPairing::Approved {
                if peer.checked_here(dir) {
                    // Keep the existing Yes path to a separate confirmation.
                    // Resume only this snapshot. setup_choice rechecks it after the dialog.
                    let choice = dialog(
                        &format!(
                            "{prerequisites}\n\nApproval saved here. The other device is unchecked.\n\n\
                            Review revocation?\n\nYes · Review revocation\nNo · Keep approval and resume setup\nCancel · Return home"
                        ),
                        MB_ICONINFORMATION | MB_YESNOCANCEL | MB_DEFBUTTON3,
                    );
                    if choice == IDNO {
                        resume = Some(peer);
                    }
                    return choice == IDYES;
                }
                "Local credentials or approval could not be verified. Do not connect. Continue to review revocation? Choose No to close."
            } else {
                message
            };
            proceed(&format!("{prerequisites}\n\n{progress}"))
        };
        guided_review(dir, role, introduction, confirm)
    });
    match result {
        Ok(Change::Declined) => return Some((dir?, resume?)),
        Ok(Change::Approved) => {
            let dir = dir?;
            let peer = SavedPc::for_role(&dir, role);
            return Some((dir, peer));
        }
        Ok(change) => {
            if let Some(message) = change.guidance(role) {
                dialog(&message, MB_ICONINFORMATION | MB_OK);
            }
        }
        Err(error) => {
            dialog(
                &format!("{prerequisites}\n\n{}", error.guidance(role)),
                MB_ICONWARNING | MB_OK,
            );
        }
    }
    None
}

pub fn manage(role: Role) {
    if let Some((dir, peer)) = review_here(role) {
        let _ = setup_choice(&dir, role, &peer);
    }
}

/// Return only the laptop's PC snapshot. Never expose a host approval as a PC.
pub fn pair_pc() -> Option<SavedPc> {
    review_here(Role::Laptop).map(|(_, pc)| pc)
}

#[derive(PartialEq, Eq)]
pub struct HostPairing(SavedPc);

impl HostPairing {
    pub fn read() -> Self {
        Self(directory().map_or_else(
            |_| SavedPc::unreadable(),
            |dir| SavedPc::for_role(&dir, Role::Host),
        ))
    }

    pub fn status(&self) -> LaptopPairing {
        self.0.status()
    }

    pub fn checked_here(&self, dir: &std::path::Path) -> bool {
        self.0.checked_here(dir)
    }
}

/// Choosing setup opens local instructions only. Neither choice dispatches
/// Wait or Connect. A modal dialog can outlive a policy or profile change.
fn setup_choice(dir: &std::path::Path, role: Role, peer: &SavedPc) -> Option<bool> {
    let device = match role {
        Role::Laptop => "gaming PC",
        Role::Host => "laptop",
    };
    let choose = || {
        proceed(&format!(
            "Paired here. Check approval on the {device} before testing. Its availability is not checked.\n\n\
        Show Test setup instructions for a connection without media?\n\n\
        Yes · Test setup     No · Return home\nNeither choice connects or shares anything."
        ))
    };
    let instructions = || {
        dialog(
            "1. On the gaming PC, open Stream I/O Host and choose Wait for laptop.\n\n\
             2. On the laptop, use Alt+N, then Connect to paired gaming PC within 60 seconds. If offered, choose Retry this PC once instead.\n\n\
             3. Choose Disconnect on the laptop or Stop on the PC. Screen, audio and input remain off.\n\n\
             The separate synthetic video test requires an owner-approved setup window.",
            MB_ICONINFORMATION | MB_OK,
        );
    };
    let choice = peer.setup_choice(dir, choose, instructions);
    if choice.is_none() {
        changed();
    }
    choice
}

pub fn test_setup(pc: &SavedPc, dir: &std::path::Path) -> Option<bool> {
    setup_choice(dir, Role::Laptop, pc)
}

mod rename;

pub fn disconnect_first() {
    dialog(
        "Disconnect first. Wait for the connection test to end in all laptop windows before changing the pairing.",
        MB_ICONINFORMATION | MB_OK,
    );
}

pub fn changed() {
    dialog(
        "Cannot verify this pairing. Close other tests, check both approvals and the current owner-only profiles, then recheck here. Do not delete pairing files.",
        MB_ICONWARNING | MB_OK,
    );
}

/// The owner belongs to the laptop UI thread running the modal loop.
pub fn rename_pc(owner: isize, pc: &super::SavedPc, dir: &std::path::Path) {
    if pc.rename(dir, |name| rename::prompt(owner, name)).is_err() {
        dialog(
            "Cannot save the local name. Check the current approval and owner-only folder. Refresh before trying again.",
            MB_ICONWARNING | MB_OK,
        );
    }
}

pub fn forget_pc(pc: &super::SavedPc, dir: &std::path::Path, still_idle: impl FnOnce() -> bool) {
    match pc.forget(dir, |question| confirm(question) && still_idle()) {
        Ok(false) => (),
        Ok(true) => {
            dialog(
                "PC forgotten here. To pair again, prepare a new PC key and certificate and review approval.",
                MB_ICONINFORMATION | MB_OK,
            );
        }
        Err(_) => {
            dialog(
                "Could not confirm revocation. Disconnect all laptop windows first. Keep both apps offline, check local approval and owner-only storage, then retry revocation if needed. Do not delete pairing files.",
                MB_ICONWARNING | MB_OK,
            );
        }
    }
}
