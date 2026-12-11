//! Native owner prompts, separate from the WebView and its simulated hosts.
use super::{Change, Result, Role, review};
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
    let result = directory().and_then(|dir| review(&dir, role, confirm));
    let message = match result {
        Ok(Change::Declined) => return,
        Ok(Change::Approved) => "Pairing approved. Connect separately to start a no-media session.",
        Ok(Change::Revoked) => "Pairing revoked. New connections are blocked.",
        Err(_) => {
            dialog(
                "Pairing change failed. Stop both apps and do not reconnect. Check the owner-only profile and retry any failed revocation.",
                MB_ICONWARNING | MB_OK,
            );
            return;
        }
    };
    dialog(message, MB_ICONINFORMATION | MB_OK);
}
