//! Native owner prompts, separate from the WebView and its simulated hosts.
use super::{Result, ReviewError, Role, guided_review};
use std::path::PathBuf;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    IDYES, MB_DEFBUTTON2, MB_ICONINFORMATION, MB_ICONWARNING, MB_OK, MB_TASKMODAL, MB_YESNO,
    MessageBoxW,
};

pub fn directory() -> Result<PathBuf> {
    let base = PathBuf::from(std::env::var_os("LOCALAPPDATA").ok_or("missing app directory")?);
    if !base.is_absolute() {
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

pub fn manage(role: Role) {
    let proceed =
        |message: &str| dialog(message, MB_ICONINFORMATION | MB_YESNO | MB_DEFBUTTON2) == IDYES;
    let result = directory()
        .map_err(|_| ReviewError::Unreadable)
        .and_then(|dir| guided_review(&dir, role, proceed, confirm));
    match result {
        Ok(change) => {
            if let Some(message) = change.guidance(role) {
                dialog(&message, MB_ICONINFORMATION | MB_OK);
            }
        }
        Err(error) => {
            dialog(&error.guidance(role), MB_ICONWARNING | MB_OK);
        }
    }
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
        "The saved pairing changed or is busy. Check the refreshed menu and disconnect any other laptop window before trying again.",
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
