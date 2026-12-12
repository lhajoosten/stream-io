//! Keyboard-accessible local prompts. No browser, script or clipboard bridge.
use std::{cell::Cell, panic::catch_unwind, ptr};
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, WPARAM},
    System::LibraryLoader::GetModuleHandleW,
    UI::WindowsAndMessaging::*,
};
use zeroize::Zeroizing;

const FIRST: i32 = 100;
pub(super) const STATUS: i32 = 110;
pub(super) const COUNTDOWN: i32 = 111;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Layout {
    Prompt,
    Code,
    Progress,
}

thread_local! {
    static VALUES: Cell<Vec<String>> = const { Cell::new(Vec::new()) };
}

// Standard, DWORD-aligned Unicode DLGTEMPLATE. Text is from fixed local
// labels, parsed addresses and known program names, never a peer string.
#[repr(align(4))]
struct Template([u16; 1024]);

fn template(
    layout: Layout,
    text: &str,
    labels: &[&str],
    primary: &str,
    alternate: Option<&str>,
    cancel: &str,
) -> Option<Template> {
    let count = u16::try_from(labels.len()).ok().filter(|n| *n <= 3)?;
    let style =
        WS_POPUP | WS_CAPTION | WS_SYSMENU | (DS_SETFONT | DS_MODALFRAME | DS_CENTER) as u32;
    let progress = layout == Layout::Progress;
    let buttons = if progress { 160 } else { 76 + 38 * count };
    let mut words = vec![
        style as u16,
        (style >> 16) as u16,
        0,
        0,
        3 + count * 2 + u16::from(alternate.is_some()) + u16::from(progress),
        0,
        0,
        352,
        buttons + 32,
        0,
        0,
    ];
    words.extend("Stream I/O — First run".encode_utf16().chain([0, 10]));
    words.extend("Segoe UI".encode_utf16().chain([0]));
    let mut item = |class: u16, id: i32, flags: u32, bounds: [u16; 4], caption: &str| {
        if words.len() % 2 != 0 {
            words.push(0);
        }
        let style = WS_CHILD | WS_VISIBLE | flags;
        words.extend([style as u16, (style >> 16) as u16, 0, 0]);
        words.extend(bounds);
        words.extend([id as u16, 0xffff, class]);
        words.extend(caption.encode_utf16().chain([0, 0]));
    };
    if progress {
        item(0x82, STATUS, 0, [12, 10, 328, 124], "");
        item(0x82, COUNTDOWN, 0, [12, 138, 328, 16], "");
    } else {
        item(0x82, -1, 0, [12, 10, 328, 61], text);
    }
    for (i, label) in labels.iter().enumerate() {
        let y = 73 + i as u16 * 38;
        item(0x82, -1, 0, [12, y, 328, 13], label);
        item(
            0x81,
            FIRST + i as i32,
            WS_TABSTOP
                | WS_BORDER
                | ES_AUTOHSCROLL as u32
                | if layout == Layout::Code {
                    ES_PASSWORD as u32
                } else {
                    0
                },
            [12, y + 13, 328, 17],
            "",
        );
    }
    // Cancel gets initial focus on every choice, including the role screen.
    item(
        0x80,
        IDCANCEL,
        WS_TABSTOP | BS_DEFPUSHBUTTON as u32,
        [257, buttons, 83, 21],
        cancel,
    );
    item(0x80, IDYES, WS_TABSTOP, [12, buttons, 116, 21], primary);
    if let Some(other) = alternate {
        item(0x80, IDNO, WS_TABSTOP, [135, buttons, 115, 21], other);
    }
    let mut template = Template([0; 1024]);
    template.0.get_mut(..words.len())?.copy_from_slice(&words);
    Some(template)
}

fn read_fields(hwnd: HWND) -> Option<Vec<String>> {
    let mut fields = Vec::new();
    for id in FIRST..FIRST + 3 {
        // SAFETY: this live dialog and its controls belong to this UI thread.
        // The buffer has space for one excess unit and the NUL terminator.
        let mut text = Zeroizing::new([0u16; 66]);
        let n = unsafe {
            if GetDlgItem(hwnd, id) == 0 {
                break;
            }
            GetDlgItemTextW(hwnd, id, text.as_mut_ptr(), text.len() as i32)
        } as usize;
        if !(1..=64).contains(&n) {
            return None;
        }
        fields.push(String::from_utf16(&text[..n]).ok()?);
    }
    Some(fields)
}

unsafe extern "system" fn dialog(hwnd: HWND, msg: u32, w: WPARAM, _: LPARAM) -> isize {
    let result = catch_unwind(|| match (msg, w as i32) {
        (WM_INITDIALOG, _) => {
            for id in FIRST..FIRST + 3 {
                // SAFETY: synchronous, pointer-free EM_LIMITTEXT on local
                // controls. Keep the 65th unit so truncation is rejected.
                unsafe { SendDlgItemMessageW(hwnd, id, 0x00c5, 65, 0) };
            }
            1
        }
        (WM_COMMAND, id @ (IDYES | IDNO | IDCANCEL)) => {
            if id == IDYES {
                let Some(values) = read_fields(hwnd) else {
                    crate::desktop::dialog(
                        "Fill every field. Use at most 64 characters per field.",
                        MB_ICONWARNING | MB_OK,
                    );
                    return 1;
                };
                VALUES.set(values);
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

fn show(template: Option<Template>) -> Option<(i32, Vec<String>)> {
    VALUES.take();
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
    let fields = VALUES.take();
    if action == -1 {
        crate::desktop::dialog(
            "Could not open the first run window.",
            MB_ICONWARNING | MB_OK,
        );
    }
    matches!(action, IDYES | IDNO).then_some((action, fields))
}

pub(super) fn choose(text: &str, primary: &str, alternate: &str, cancel: &str) -> Option<bool> {
    let (choice, _) = show(template(
        Layout::Prompt,
        text,
        &[],
        primary,
        Some(alternate),
        cancel,
    ))?;
    Some(choice == IDYES)
}

pub(super) fn input<const N: usize>(
    text: &str,
    labels: [&str; N],
    action: &str,
) -> Option<[String; N]> {
    let (choice, fields) = show(template(
        Layout::Prompt,
        text,
        &labels,
        action,
        None,
        "Cancel",
    ))?;
    (choice == IDYES).then_some(fields)?.try_into().ok()
}

pub(super) fn consent(text: &str, action: &str) -> bool {
    matches!(
        show(template(Layout::Prompt, text, &[], action, None, "Cancel")),
        Some((IDYES, _))
    )
}

pub(super) fn code(instructions: &str) -> Option<Zeroizing<String>> {
    let (choice, mut fields) = show(template(
        Layout::Code,
        instructions,
        &["&One-time code · 6 digits"],
        "&Find PC",
        None,
        "Cancel",
    ))?;
    let pin = Zeroizing::new(fields.pop()?);
    (choice == IDYES).then_some(pin)
}

pub(super) fn progress(callback: DLGPROC) -> Option<HWND> {
    let template = template(
        Layout::Progress,
        "",
        &[],
        "&Approve pairing",
        None,
        "Cancel",
    )?;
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

#[test]
fn hidden_code_form_masks_the_field_and_preserves_leading_zeros() {
    let template = template(
        Layout::Code,
        "Local review",
        &["One-time code"],
        "Find PC",
        None,
        "Cancel",
    )
    .unwrap();
    // SAFETY: production template, hidden modeless instance on this UI
    // thread. This test never submits the form or invokes EndDialog.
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
    assert!(read_fields(hwnd).is_none());
    let set = |id, value: &str| {
        let text: Vec<_> = value.encode_utf16().chain([0]).collect();
        // SAFETY: synchronous copy from a live NUL-terminated buffer.
        unsafe { SetDlgItemTextW(hwnd, id, text.as_ptr()) };
    };
    // SAFETY: style query on this thread's child control.
    let style = unsafe { GetWindowLongW(GetDlgItem(hwnd, FIRST), GWL_STYLE) };
    assert_ne!(style & ES_PASSWORD, 0);
    set(FIRST, "000012");
    assert_eq!(read_fields(hwnd).unwrap(), ["000012"]);
    set(FIRST, &"2".repeat(65));
    assert!(read_fields(hwnd).is_none());
    // SAFETY: single owner of the modeless window on this thread.
    assert_ne!(unsafe { DestroyWindow(hwnd) }, 0);
}
