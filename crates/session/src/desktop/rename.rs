//! A single native EDIT control. No WebView command or clipboard automation.
use std::{cell::Cell, panic::catch_unwind, ptr};
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, WPARAM},
    System::LibraryLoader::GetModuleHandleW,
    UI::WindowsAndMessaging::*,
};

const NAME: i32 = 100;
thread_local! {
    static EDITED: Cell<Option<String>> = const { Cell::new(None) };
}

// Standard DLGTEMPLATE with four DWORD-aligned items in dialog units.
// The initial value comes only from the bounded, validated local record.
#[repr(align(4))]
struct Template([u16; 384]);

fn template(current: &str) -> Template {
    let style =
        WS_POPUP | WS_CAPTION | WS_SYSMENU | (DS_SETFONT | DS_MODALFRAME | DS_CENTER) as u32;
    let mut words = vec![
        style as u16,
        (style >> 16) as u16,
        0,
        0,
        4,
        0,
        0,
        260,
        100,
        0,
        0,
    ];
    words.extend("Stream I/O — Rename this PC".encode_utf16().chain([0, 10]));
    words.extend("Segoe UI".encode_utf16().chain([0]));
    let mut item = |class: u16, id: i32, flags: u32, bounds: [u16; 4], text: &str| {
        if words.len() % 2 != 0 {
            words.push(0);
        }
        let style = WS_CHILD | WS_VISIBLE | flags;
        words.extend([style as u16, (style >> 16) as u16, 0, 0]);
        words.extend(bounds);
        words.extend([id as u16, 0xffff, class]);
        words.extend(text.encode_utf16().chain([0, 0]));
    };
    item(
        0x82,
        -1,
        0,
        [10, 9, 240, 26],
        "&Name on this laptop only (1–24 characters)\r\nUse A–Z, a–z, numbers, spaces or hyphens.",
    );
    item(
        0x81,
        NAME,
        WS_TABSTOP | WS_BORDER | ES_AUTOHSCROLL as u32,
        [10, 38, 240, 17],
        current,
    );
    item(
        0x80,
        IDOK,
        WS_TABSTOP | BS_DEFPUSHBUTTON as u32,
        [105, 69, 69, 21],
        "&Save",
    );
    item(0x80, IDCANCEL, WS_TABSTOP, [181, 69, 69, 21], "Cancel");
    let mut template = Template([0; 384]);
    template.0[..words.len()].copy_from_slice(&words);
    template
}

fn read_name(hwnd: HWND) -> Option<String> {
    // One extra code unit detects overflow even if the control truncates.
    let mut text = [0; 26];
    // SAFETY: the live dialog owns this edit control. The supplied capacity
    // includes the UTF-16 terminator. User32 writes only during the call.
    let n = unsafe { GetDlgItemTextW(hwnd, NAME, text.as_mut_ptr(), text.len() as i32) };
    String::from_utf16(&text[..n as usize])
        .ok()
        .filter(|s| crate::policy::valid_name(s))
}

unsafe extern "system" fn dialog(hwnd: HWND, msg: u32, w: WPARAM, _: LPARAM) -> isize {
    let result = catch_unwind(|| match (msg, w) {
        (WM_INITDIALOG, _) => {
            // SAFETY: synchronous, pointer-free EM_LIMITTEXT on the edit
            // control of this UI thread. Allow one extra unit for rejection.
            unsafe { SendDlgItemMessageW(hwnd, NAME, 0x00c5, 25, 0) };
            1
        }
        (WM_COMMAND, id) if id == IDOK as usize => {
            if let Some(name) = read_name(hwnd) {
                EDITED.set(Some(name));
                // SAFETY: end only this thread's modal dialog. User32
                // returns to prompt after this callback has returned.
                unsafe { EndDialog(hwnd, IDOK as isize) };
            } else {
                super::dialog(
                    "Use 1–24 characters with at least one letter or number. Only A–Z, a–z, digits, hyphens and internal spaces are allowed.",
                    MB_ICONWARNING | MB_OK,
                );
            }
            1
        }
        (WM_COMMAND, id) if id == IDCANCEL as usize => {
            // SAFETY: same UI thread and modal dialog as above.
            unsafe { EndDialog(hwnd, IDCANCEL as isize) };
            1
        }
        _ => 0,
    });
    result.unwrap_or_else(|_| {
        // SAFETY: contain panics at the ABI boundary and fail closed.
        unsafe { EndDialog(hwnd, -1) };
        1
    })
}

pub(super) fn prompt(owner: HWND, current: &str) -> Option<String> {
    let template = template(current);
    EDITED.set(None);
    // SAFETY: borrowed module and owner handles, DWORD-aligned Unicode
    // template live for this synchronous modal call. The procedure runs
    // on this thread without receiving a Rust pointer.
    let result = unsafe {
        DialogBoxIndirectParamW(
            GetModuleHandleW(ptr::null()),
            template.0.as_ptr().cast(),
            owner,
            Some(dialog),
            0,
        )
    };
    let edited = EDITED.take();
    if result == IDOK as isize {
        edited
    } else {
        if result == -1 {
            super::dialog("Cannot open the local name editor.", MB_ICONWARNING | MB_OK);
        }
        None
    }
}

#[test]
fn hidden_editor_loads_local_text_and_rejects_truncation() {
    let template = template("Office PC");
    // SAFETY: the production template has no WS_VISIBLE. This UI thread
    // creates and destroys a modeless instance without sending EndDialog.
    let hwnd = unsafe {
        CreateDialogIndirectParamW(
            GetModuleHandleW(ptr::null()),
            template.0.as_ptr().cast(),
            0,
            Some(dialog),
            0,
        )
    };
    assert_ne!(hwnd, 0);
    assert_eq!(read_name(hwnd).as_deref(), Some("Office PC"));
    // SAFETY: live dialog, NUL-terminated static text read synchronously.
    unsafe { SetDlgItemTextW(hwnd, NAME, windows_sys::w!("1234567890123456789012345")) };
    assert_eq!(read_name(hwnd), None);
    // SAFETY: unique modeless window on this UI thread.
    assert_ne!(unsafe { DestroyWindow(hwnd) }, 0);
}
