//! Dedicated gameplay review on the native transport thread. Keep Stop
//! operable while awaiting consent. No external window lookup or timer.
use std::{
    cell::Cell,
    panic::catch_unwind,
    ptr, thread,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, WPARAM},
    System::LibraryLoader::GetModuleHandleW,
    UI::WindowsAndMessaging::*,
};

thread_local! {
    static DECISION: Cell<Option<bool>> = const { Cell::new(None) };
}

// Standard Unicode DLGTEMPLATE in dialog units. The cancel button comes
// first in tab order and is the default. Only literal strings are embedded.
#[repr(align(4))]
struct Template([u16; 192]);

fn template() -> Template {
    let style =
        WS_POPUP | WS_CAPTION | WS_SYSMENU | (DS_SETFONT | DS_MODALFRAME | DS_CENTER) as u32;
    let mut words = vec![
        style as u16,
        (style >> 16) as u16,
        0,
        0,
        3,
        0,
        0,
        368,
        255,
        0,
        0,
    ];
    words.extend(
        "Stream I/O — Review display share"
            .encode_utf16()
            .chain([0, 10]),
    );
    words.extend("Segoe UI".encode_utf16().chain([0]));
    let mut item = |class: u16, id: i32, flags: u32, bounds: [u16; 4], text: &str| {
        if !words.len().is_multiple_of(2) {
            words.push(0);
        }
        let style = WS_CHILD | WS_VISIBLE | flags;
        words.extend([style as u16, (style >> 16) as u16, 0, 0]);
        words.extend(bounds);
        words.extend([id as u16, 0xffff, class]);
        words.extend(text.encode_utf16().chain([0, 0]));
    };
    item(0x82, 100, 0, [10, 9, 348, 205], "");
    item(
        0x80,
        IDCANCEL,
        WS_TABSTOP | BS_DEFPUSHBUTTON as u32,
        [195, 225, 70, 19],
        "Cancel",
    );
    item(0x80, IDOK, WS_TABSTOP, [272, 225, 86, 19], "&Approve once");
    let mut result = Template([0; 192]);
    result.0[..words.len()].copy_from_slice(&words);
    result
}

unsafe extern "system" fn dialog(_: HWND, msg: u32, w: WPARAM, _: LPARAM) -> isize {
    // No Rust pointers cross the ABI. Record the decision on this one UI
    // thread. Destruction belongs to the owner after dispatch returns.
    catch_unwind(|| match (msg, w) {
        (WM_INITDIALOG, _) => 1,
        (WM_COMMAND, id) if id == IDOK as usize => {
            DECISION.set(Some(true));
            1
        }
        (WM_CLOSE, _) | (WM_COMMAND, IDCANCEL_ID) => {
            DECISION.set(Some(false));
            1
        }
        _ => 0,
    })
    .unwrap_or(0)
}

const IDCANCEL_ID: usize = IDCANCEL as usize;
struct Window(HWND);
impl Drop for Window {
    fn drop(&mut self) {
        // SAFETY: this thread created and uniquely owns the modeless dialog.
        unsafe { DestroyWindow(self.0) };
    }
}

fn create(message: &str) -> Option<Window> {
    let template = template();
    let text: Vec<u16> = message
        .replace('\n', "\r\n")
        .encode_utf16()
        .chain([0])
        .collect();
    DECISION.set(None);
    // SAFETY: borrowed module handle. DWORD-aligned, complete template
    // remains live throughout synchronous creation. No parent or userdata.
    let hwnd = unsafe {
        CreateDialogIndirectParamW(
            GetModuleHandleW(ptr::null()),
            template.0.as_ptr().cast(),
            0,
            Some(dialog),
            0,
        )
    };
    if hwnd == 0 {
        return None;
    }
    let window = Window(hwnd);
    // SAFETY: the live dialog owns the static control. User32 copies the
    // NUL-terminated UTF-16 prompt synchronously before showing the window.
    if unsafe { SetDlgItemTextW(hwnd, 100, text.as_ptr()) } == 0 {
        return None;
    }
    Some(window)
}

pub(super) fn confirm(message: &str, stopped: &dyn Fn() -> bool, started: Instant) -> bool {
    let Some(window) = create(message) else {
        return false;
    };
    let hwnd = window.0;
    if stopped() {
        return false;
    }
    // SAFETY: this thread owns the live dialog through the polling loop.
    unsafe { ShowWindow(hwnd, SW_SHOW) };
    while !stopped() && started.elapsed() < Duration::from_secs(60) {
        if let Some(result) = DECISION.take() {
            return result;
        }
        // SAFETY: MSG is plain zero-initializable data, filled by User32.
        // Dispatch only our live window and its children, on this thread.
        let empty = unsafe {
            let mut msg: MSG = std::mem::zeroed();
            if PeekMessageW(&mut msg, hwnd, 0, 0, PM_REMOVE) == 0 {
                true
            } else {
                if msg.message == WM_QUIT {
                    PostQuitMessage(msg.wParam as i32);
                    return false;
                }
                if IsDialogMessageW(hwnd, &msg) == 0 {
                    TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
                false
            }
        };
        if empty {
            thread::sleep(Duration::from_millis(10));
        }
    }
    false
}

#[test]
fn hidden_review_defaults_to_cancel_and_closes_without_approval() {
    let window = create("Example review").unwrap();
    // SAFETY: only this thread's hidden test dialog. Pointer-free queries
    // and close message. WM_CLOSE records a decline, Drop owns teardown.
    unsafe {
        assert_eq!(IsWindowVisible(window.0), 0);
        assert_eq!(GetWindowTextLengthW(GetDlgItem(window.0, 100)), 14);
        assert_eq!(
            SendMessageW(window.0, DM_GETDEFID, 0, 0) as u16,
            IDCANCEL as u16
        );
        assert_eq!(DECISION.get(), None);
        SendMessageW(window.0, WM_CLOSE, 0, 0);
        assert_eq!(DECISION.get(), Some(false));
    }
}
