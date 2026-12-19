//! Keyboard-accessible local prompts. No browser, script or clipboard bridge.
use std::{cell::Cell, panic::catch_unwind, ptr};
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, WPARAM},
    System::LibraryLoader::GetModuleHandleW,
    UI::WindowsAndMessaging::*,
};
use zeroize::Zeroizing;

const CODE: i32 = 100;
const LABEL: i32 = 101;
pub(super) const STATUS: i32 = 110;
pub(super) const COUNTDOWN: i32 = 111;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Layout {
    Navigate,
    Consent,
    Code,
    Progress,
    Revoke,
    Trial,
}

thread_local! {
    static PIN: Cell<Option<Zeroizing<String>>> = const { Cell::new(None) };
}

// Standard, DWORD-aligned Unicode DLGTEMPLATE. Text is from fixed local
// labels, parsed addresses and known program names, never a peer string.
#[repr(align(4))]
struct Template([u16; 1024]);

fn template(
    layout: Layout,
    text: &str,
    primary: &str,
    alternate: Option<&str>,
    cancel: &str,
) -> Option<Template> {
    let style =
        WS_POPUP | WS_CAPTION | WS_SYSMENU | (DS_SETFONT | DS_MODALFRAME | DS_CENTER) as u32;
    let buttons = match layout {
        Layout::Navigate | Layout::Consent => 76,
        Layout::Code => 114,
        Layout::Progress => 160,
        Layout::Trial => 184,
        Layout::Revoke => 240,
    };
    let mut words = vec![
        style as u16,
        (style >> 16) as u16,
        0,
        0,
        0, // control count, filled below
        0,
        0,
        352,
        buttons + 32,
        0,
        0,
    ];
    let title = if layout == Layout::Trial {
        "Stream I/O — Motion test"
    } else {
        "Stream I/O — Pairing"
    };
    words.extend(title.encode_utf16().chain([0, 10]));
    words.extend("Segoe UI".encode_utf16().chain([0]));
    let mut item = |class: u16, id: i32, flags: u32, bounds: [u16; 4], caption: &str| {
        words[4] += 1;
        if words.len() % 2 != 0 {
            words.push(0);
        }
        let style = WS_CHILD | WS_VISIBLE | flags;
        words.extend([style as u16, (style >> 16) as u16, 0, 0]);
        words.extend(bounds);
        words.extend([id as u16, 0xffff, class]);
        words.extend(caption.encode_utf16().chain([0, 0]));
    };

    // Default Enter advances navigation and submits valid edits. For an
    // invitation, pairing, revocation or trial, start on the review text.
    // No default button or IDOK control can authorize a decision.
    let advance = matches!(layout, Layout::Navigate | Layout::Code);
    let status_height = match layout {
        Layout::Progress => 124,
        Layout::Code => buttons - 52,
        _ => buttons - 15,
    };
    item(
        0x82,
        STATUS,
        if advance { 0 } else { WS_TABSTOP },
        [12, 10, 328, status_height],
        text,
    );
    add_fields(&mut item, layout, buttons);
    add_buttons(
        &mut item,
        buttons,
        advance,
        ButtonLabels {
            primary,
            alternate,
            cancel,
        },
    );
    let mut template = Template([0; 1024]);
    template.0.get_mut(..words.len())?.copy_from_slice(&words);
    Some(template)
}

fn add_fields(item: &mut impl FnMut(u16, i32, u32, [u16; 4], &str), layout: Layout, buttons: u16) {
    if layout == Layout::Progress {
        item(0x82, COUNTDOWN, 0, [12, 138, 328, 16], "");
    }
    if layout == Layout::Code {
        item(
            0x82,
            LABEL,
            0,
            [12, buttons - 39, 328, 13],
            "&One-time code · 6 digits",
        );
        item(
            0x81,
            CODE,
            WS_TABSTOP | WS_BORDER | ES_AUTOHSCROLL as u32 | ES_PASSWORD as u32,
            [12, buttons - 26, 328, 17],
            "",
        );
    }
}

struct ButtonLabels<'a> {
    primary: &'a str,
    alternate: Option<&'a str>,
    cancel: &'a str,
}

fn add_buttons(
    item: &mut impl FnMut(u16, i32, u32, [u16; 4], &str),
    buttons: u16,
    advance: bool,
    labels: ButtonLabels<'_>,
) {
    let ButtonLabels {
        primary,
        alternate,
        cancel,
    } = labels;
    // Keep Cancel on the left. Order controls independently of geometry
    // so the primary action is first on navigation and last on review.
    let right = [236, buttons, 104, 21];
    if advance {
        item(
            0x80,
            IDYES,
            WS_TABSTOP | BS_DEFPUSHBUTTON as u32,
            right,
            primary,
        );
    }
    let left = [12, buttons, 104, 21];
    if !advance {
        item(0x80, IDCANCEL, WS_TABSTOP, left, cancel);
    }
    if let Some(other) = alternate {
        item(0x80, IDNO, WS_TABSTOP, [124, buttons, 104, 21], other);
    }
    if advance {
        item(0x80, IDCANCEL, WS_TABSTOP, left, cancel);
    } else {
        item(0x80, IDYES, WS_TABSTOP, right, primary);
    }
}

fn read_code(hwnd: HWND) -> Option<Zeroizing<String>> {
    // SAFETY: this live dialog and its controls belong to this UI thread.
    // One excess unit ensures an overlong paste is never a valid prefix.
    let mut text = Zeroizing::new([0u16; 8]);
    let n = unsafe { GetDlgItemTextW(hwnd, CODE, text.as_mut_ptr(), text.len() as i32) } as usize;
    let value = Zeroizing::new(String::from_utf16(&text[..n]).ok()?);
    (value.len() == 6 && value.bytes().all(|b| b.is_ascii_digit())).then_some(value)
}

pub(super) fn initialize(hwnd: HWND) -> isize {
    // SAFETY: this thread owns the live dialog. LoadIconW returns a shared
    // icon from the Tauri executable (tauri-winres ID 32512), if included.
    // The module and shared icon outlive the window. No destroy is required.
    unsafe {
        let module = GetModuleHandleW(ptr::null());
        if module != 0 {
            let icon = LoadIconW(module, IDI_APPLICATION);
            if icon != 0 {
                SendMessageW(hwnd, WM_SETICON, ICON_BIG as usize, icon);
            }
        }
    }
    1
}

unsafe extern "system" fn dialog(hwnd: HWND, msg: u32, w: WPARAM, _: LPARAM) -> isize {
    let result = catch_unwind(|| match (msg, w as i32) {
        (WM_INITDIALOG, _) => {
            // SAFETY: pointer-free EM_LIMITTEXT on the optional local code
            // field. Keep a seventh unit so truncation cannot pass validation.
            unsafe { SendDlgItemMessageW(hwnd, CODE, 0x00c5, 7, 0) };
            initialize(hwnd)
        }
        (WM_COMMAND, IDOK) => 1,
        (WM_COMMAND, id @ (IDYES | IDNO | IDCANCEL)) => {
            if id == IDYES {
                // SAFETY: UI thread owns the live dialog and controls.
                let edit = unsafe { GetDlgItem(hwnd, CODE) };
                if edit != 0 {
                    let hint = windows_sys::w!(
                        "&One-time code · Enter all six digits, including leading zeros."
                    );
                    let Some(value) = read_code(hwnd) else {
                        // SAFETY: static, NUL-terminated hint. Return focus to
                        // this dialog's edit control without another modal.
                        unsafe {
                            SetDlgItemTextW(hwnd, LABEL, hint);
                            SendMessageW(hwnd, WM_NEXTDLGCTL, edit as usize, 1);
                        }
                        return 1;
                    };
                    PIN.set(Some(value));
                }
            }
            // SAFETY: synchronous close of the modal window on its UI thread.
            unsafe { EndDialog(hwnd, id as isize) };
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

fn show(template: Option<Template>) -> Option<(i32, Option<Zeroizing<String>>)> {
    PIN.take();
    let template = template?;
    // SAFETY: borrowed module handle, no parent or Rust pointers. The aligned
    // template and callback stay live through this synchronous modal call.
    let action = unsafe {
        DialogBoxIndirectParamW(
            GetModuleHandleW(ptr::null()),
            template.0.as_ptr().cast(),
            0,
            Some(dialog),
            0,
        )
    } as i32;
    let field = PIN.take();
    if action == -1 {
        crate::desktop::dialog(
            "Could not open the local review window.",
            MB_ICONWARNING | MB_OK,
        );
    }
    matches!(action, IDYES | IDNO).then_some((action, field))
}

pub(super) fn choose(text: &str, primary: &str, alternate: &str, cancel: &str) -> Option<bool> {
    let (choice, _) = show(template(
        Layout::Navigate,
        text,
        primary,
        Some(alternate),
        cancel,
    ))?;
    Some(choice == IDYES)
}

pub(super) fn consent(text: &str, action: &str, alternate: Option<&str>) -> Option<bool> {
    let (choice, _) = show(template(
        Layout::Consent,
        text,
        action,
        alternate,
        "&Cancel",
    ))?;
    Some(choice == IDYES)
}

pub(super) fn revoke(text: &str) -> bool {
    matches!(
        show(template(
            Layout::Revoke,
            text,
            "&Revoke pairing",
            None,
            "&Keep pairing"
        )),
        Some((IDYES, _))
    )
}

pub(crate) fn approve_trial(text: &str, action: &str) -> bool {
    matches!(
        show(template(Layout::Trial, text, action, None, "&Cancel")),
        Some((IDYES, _))
    )
}

pub(super) fn code(instructions: &str) -> Option<Zeroizing<String>> {
    match show(template(
        Layout::Code,
        instructions,
        "&Find PC",
        None,
        "&Cancel",
    ))? {
        (IDYES, pin) => pin,
        _ => None,
    }
}

pub(super) fn progress(callback: DLGPROC) -> Option<HWND> {
    let template = template(Layout::Progress, "", "&Approve pairing", None, "&Cancel")?;
    // SAFETY: aligned template lives through synchronous creation. The
    // callback is static. Caller owns the modeless dialog on this thread.
    let hwnd = unsafe {
        CreateDialogIndirectParamW(
            GetModuleHandleW(ptr::null()),
            template.0.as_ptr().cast(),
            0,
            callback,
            0,
        )
    };
    (hwnd != 0).then_some(hwnd)
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows_sys::Win32::Foundation::RECT;

    struct Hidden(HWND);

    impl Hidden {
        fn new(layout: Layout, other: Option<&str>) -> Self {
            let template =
                template(layout, "Synthetic review", "&Action", other, "&Cancel").unwrap();
            // SAFETY: production template, hidden modeless instance on this
            // thread. Tests never submit a valid form or call EndDialog.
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
            Self(hwnd)
        }

        fn style(&self, id: i32) -> u32 {
            // SAFETY: style query on this thread's child control.
            let child = unsafe { GetDlgItem(self.0, id) };
            assert_ne!(child, 0);
            // SAFETY: live child handle owned by this thread.
            unsafe { GetWindowLongW(child, GWL_STYLE) as u32 }
        }

        fn rect(&self, id: i32) -> RECT {
            // SAFETY: the live child and entire output belong to this thread.
            unsafe {
                let mut rect = std::mem::zeroed();
                assert_ne!(GetWindowRect(GetDlgItem(self.0, id), &mut rect), 0);
                rect
            }
        }
    }

    impl Drop for Hidden {
        fn drop(&mut self) {
            // SAFETY: single owner of the modeless window on this thread.
            unsafe { DestroyWindow(self.0) };
        }
    }

    #[test]
    fn primary_on_right_is_default_only_for_navigation_and_code() {
        for layout in [
            Layout::Navigate,
            Layout::Code,
            Layout::Consent,
            Layout::Revoke,
            Layout::Trial,
        ] {
            let alternate =
                matches!(layout, Layout::Navigate | Layout::Consent).then_some("&Other");
            let window = Hidden::new(layout, alternate);
            let cancel = window.rect(IDCANCEL);
            let primary = window.rect(IDYES);
            assert!(cancel.right < primary.left);
            if alternate.is_some() {
                let middle = window.rect(IDNO);
                assert!(cancel.right < middle.left && middle.right < primary.left);
            }
            // SAFETY: pointer-free default-button query on our hidden window.
            let default = unsafe { SendMessageW(window.0, DM_GETDEFID, 0, 0) as u16 };
            assert_ne!(default, IDCANCEL as u16);
            assert_ne!(window.style(IDYES) & WS_TABSTOP, 0);
            if matches!(layout, Layout::Navigate | Layout::Code) {
                assert_eq!(default, IDYES as u16);
                assert_eq!(window.style(STATUS) & WS_TABSTOP, 0);
            } else {
                assert_ne!(default, IDYES as u16);
                assert_eq!(window.style(IDYES) & BS_DEFPUSHBUTTON as u32, 0);
                assert_ne!(window.style(STATUS) & WS_TABSTOP, 0);
            }
        }
    }

    #[test]
    fn hidden_code_form_masks_the_field_and_preserves_leading_zeros() {
        let window = Hidden::new(Layout::Code, None);
        let hwnd = window.0;
        assert_ne!(window.style(CODE) & ES_PASSWORD as u32, 0);
        assert!(read_code(hwnd).is_none());
        let set = |value: &str| {
            let text: Vec<_> = value.encode_utf16().chain([0]).collect();
            // SAFETY: synchronous copy from a live NUL-terminated buffer.
            unsafe { SetDlgItemTextW(hwnd, CODE, text.as_ptr()) };
        };
        for invalid in ["12345", "1234567", "12345x", "１２３４５６"] {
            set(invalid);
            assert!(read_code(hwnd).is_none());
        }
        set("000012");
        assert_eq!(&**read_code(hwnd).unwrap(), "000012");
    }
}
