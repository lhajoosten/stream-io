//! Dedicated display review on the native transport thread. Keep Stop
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

// Unicode DLGTEMPLATE in font-relative dialog units. As in the pairing
// wizard, initial Enter in the app must neither approve nor cancel. The
// separate gameplay controls keep their documented Cancel default.
#[repr(align(4))]
struct Template([u16; 192]);

fn template(gameplay: bool) -> Template {
    let buttons = if gameplay { 225 } else { 168 };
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
        buttons + 30,
        0,
        0,
    ];
    let font_size = if gameplay { 10 } else { 9 };
    words.extend(
        "Stream I/O — Review display share"
            .encode_utf16()
            .chain([0, font_size]),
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
    if gameplay {
        item(0x82, 100, 0, [10, 9, 348, 205], "");
    } else {
        // Scrollable if text wraps more than expected under DPI scaling.
        item(
            0x81,
            100,
            WS_TABSTOP | WS_VSCROLL | (ES_MULTILINE | ES_READONLY) as u32,
            [10, 9, 348, buttons - 17],
            "",
        );
    }
    let cancel_style = if gameplay { BS_DEFPUSHBUTTON as u32 } else { 0 };
    item(
        0x80,
        IDCANCEL,
        WS_TABSTOP | cancel_style,
        [10, buttons, 86, 19],
        "Cancel",
    );
    item(
        0x80,
        IDYES,
        WS_TABSTOP,
        [272, buttons, 86, 19],
        "&Approve once",
    );
    let mut result = Template([0; 192]);
    result.0[..words.len()].copy_from_slice(&words);
    result
}

unsafe extern "system" fn dialog(_: HWND, msg: u32, w: WPARAM, _: LPARAM) -> isize {
    // No Rust pointers cross the ABI. Record the decision on this one UI
    // thread. Destruction belongs to the owner after dispatch returns.
    catch_unwind(|| match (msg, w) {
        (WM_INITDIALOG, _) => 1,
        (WM_COMMAND, id) if id == IDOK as usize => 1,
        (WM_COMMAND, id) if id == IDYES as usize => {
            // A close or Cancel already received wins a racing approval.
            if DECISION.get().is_none() {
                DECISION.set(Some(true));
            }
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

fn create(message: &str, gameplay: bool) -> Option<Window> {
    let template = template(gameplay);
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
    // SAFETY: the live dialog owns the text control. User32 copies the
    // NUL-terminated UTF-16 prompt synchronously before showing the window.
    if unsafe { SetDlgItemTextW(hwnd, 100, text.as_ptr()) } == 0 {
        return None;
    }
    Some(window)
}

pub(super) fn confirm(
    message: &str,
    stopped: &dyn Fn() -> bool,
    started: Instant,
    gameplay: bool,
) -> Option<bool> {
    let window = create(message, gameplay)?;
    let hwnd = window.0;
    if stopped() {
        return None;
    }
    // SAFETY: this thread owns the live dialog through the polling loop.
    unsafe {
        ShowWindow(hwnd, SW_SHOW);
        if !gameplay {
            // Clear automatic select-all on initial focus. EM_SETSEL takes
            // two character indices and borrows no memory.
            const EM_SETSEL: u32 = 0x00b1;
            SendDlgItemMessageW(hwnd, 100, EM_SETSEL, 0, 0);
        }
    }
    wait_for_decision(&window, stopped, started)
}

fn wait_for_decision(
    window: &Window,
    stopped: &dyn Fn() -> bool,
    started: Instant,
) -> Option<bool> {
    let hwnd = window.0;
    while !stopped() && started.elapsed() < Duration::from_secs(60) {
        if let Some(result) = DECISION.take() {
            return Some(result);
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
                    return None;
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
    None
}

#[test]
fn hidden_gameplay_review_defaults_to_cancel_and_closes_without_approval() {
    let window = create("Example review", true).unwrap();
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
        SendMessageW(window.0, WM_COMMAND, IDYES as usize, 0);
        assert_eq!(DECISION.get(), Some(false));
    }
}

#[test]
fn hidden_window_review_has_no_initial_action() {
    let window = create("Example review", false).unwrap();
    // SAFETY: all controls belong to this thread's hidden modeless dialog.
    // These messages query focus order and simulate pointer-free decisions.
    unsafe {
        let hwnd = window.0;
        assert_eq!(IsWindowVisible(hwnd), 0);
        let text = GetDlgItem(hwnd, 100);
        assert_eq!(GetWindowTextLengthW(text), 14);
        assert_eq!(GetNextDlgTabItem(hwnd, 0, 0), text);
        assert_eq!(GetNextDlgTabItem(hwnd, text, 0), GetDlgItem(hwnd, IDCANCEL));
        assert_eq!(GetDlgItem(hwnd, IDOK), 0);
        // User32 may advertise an implicit IDOK even though there is
        // no such control. Neither actual decision can be the default.
        let default = SendMessageW(hwnd, DM_GETDEFID, 0, 0) as u16;
        assert!(default == 0 || default == IDOK as u16);
        let mut enter: MSG = std::mem::zeroed();
        enter.hwnd = text;
        enter.message = WM_KEYDOWN;
        enter.wParam = 0x0d; // VK_RETURN
        IsDialogMessageW(hwnd, &enter);
        assert_eq!(DECISION.get(), None);
        SendMessageW(hwnd, WM_COMMAND, IDOK as usize, 0);
        assert_eq!(DECISION.get(), None);
        SendMessageW(hwnd, WM_COMMAND, IDYES as usize, 0);
        assert_eq!(DECISION.get(), Some(true));
        SendMessageW(hwnd, WM_COMMAND, IDCANCEL as usize, 0);
        assert_eq!(DECISION.get(), Some(false));
    }
}

#[test]
fn hidden_review_polls_stop_and_rejects_late_approval() {
    let window = create("Example review", false).unwrap();
    let polls = Cell::new(0);
    let stopped = || {
        polls.set(polls.get() + 1);
        polls.get() >= 2
    };
    assert_eq!(wait_for_decision(&window, &stopped, Instant::now()), None);
    assert_eq!(polls.get(), 2);

    DECISION.set(Some(true));
    assert_eq!(wait_for_decision(&window, &|| true, Instant::now()), None);
    let expired = Instant::now() - Duration::from_secs(60);
    assert_eq!(wait_for_decision(&window, &|| false, expired), None);
    assert_eq!(
        wait_for_decision(&window, &|| false, Instant::now()),
        Some(true)
    );
}
