//! One modal dialog on the main thread. Native buttons provide tab order,
//! access keys, focus indicators and labels. There is no raw input handler.
mod pad;
mod trial;
use super::Mode;
use super::fixture::{Action::*, Command, Command::*, Fixture};
use std::cell::RefCell;
use std::panic::catch_unwind;
use stream_io_native_session::Role;
use windows::{
    Win32::{
        Foundation::{HWND, LPARAM, WPARAM},
        System::LibraryLoader::GetModuleHandleW,
        UI::WindowsAndMessaging::*,
    },
    core::PCWSTR,
};

const STATUS: u16 = 10;
type Button = (u16, &'static str, Command);
const REFRESH: usize = 1;
const BUTTONS: &[Button] = &[
    (11, "&Pair new session", StartSession),
    (12, "&Disconnect", Disconnect),
    (13, "Re&voke", Revoke),
    (14, "Approve &locally", Approve),
    (IDCANCEL.0 as u16, "&Stop (Esc)", Stop),
    (16, "Move le&ft", Simulate(Left)),
    (17, "Move &right", Simulate(Right)),
    (18, "Press &A", Simulate(A(true))),
    (19, "Release A (&1)", Simulate(A(false))),
    (20, "Press &B", Simulate(B(true))),
    (21, "Release B (&2)", Simulate(B(false))),
];

// Standard DLGTEMPLATE followed by DLGITEMTEMPLATE records, using dialog
// units so controls scale with the font. Only compile-time strings and
// dimensions enter the template. Win32 reads little-endian pairs of WORDs.
fn template(role: Option<Role>) -> Vec<u32> {
    let (heading, buttons, height) = match role {
        Some(Role::Host) => (
            "Host trial. Only this test window can change.",
            trial::HOST,
            132,
        ),
        Some(Role::Laptop) => (
            "Laptop trial. Only the host test window can change.",
            trial::LAPTOP,
            177,
        ),
        None => (
            "Local simulation only. Buttons affect this window.",
            BUTTONS,
            236,
        ),
    };
    fn append_text(words: &mut Vec<u16>, value: &str) {
        words.extend(value.encode_utf16().chain([0]));
    }

    fn item(words: &mut Vec<u16>, id: u16, text: &str, rect: [u16; 4], button: bool) {
        let mut style = WS_CHILD | WS_VISIBLE;
        if button {
            style |= WS_TABSTOP;
        }
        if id == pad::ID {
            style |= WS_DISABLED;
        }
        // Each item starts on a DWORD boundary. No extended styles or
        // creation data. 0x80 and 0x82 name the system BUTTON and STATIC.
        if words.len() % 2 == 1 {
            words.push(0);
        }
        words.extend([style.0 as u16, (style.0 >> 16) as u16, 0, 0]);
        words.extend(rect);
        words.extend([id, 0xffff, if button { 0x80 } else { 0x82 }]);
        append_text(words, text);
        words.push(0);
    }

    let style = (WS_POPUP | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX).0
        | (DS_SETFONT | DS_MODALFRAME | DS_CENTER) as u32;
    let mut words = vec![
        style as u16,
        (style >> 16) as u16,
        0,
        0,
        (buttons.len() + 2 + usize::from(role == Some(Role::Laptop))) as u16,
        0,
        0,
        320,
        height,
        0,
        0, // No menu, default dialog class
    ];
    append_text(&mut words, "Stream I/O - Synthetic control");
    words.push(10);
    append_text(&mut words, "Segoe UI");
    item(&mut words, 8, heading, [10, 9, 300, 14], false);
    item(&mut words, STATUS, "", [10, 26, 300, 68], false);

    // Session row, approval row, then movement and the two button pairs.
    for (index, &(id, label, _)) in buttons.iter().enumerate() {
        let index = index as u16;
        let rect = if role == Some(Role::Laptop) {
            [10 + 153 * (index % 2), 98 + 27 * (index / 2), 147, 20]
        } else if index < 3 {
            [10 + 102 * index, 98, 96, 20]
        } else {
            let pair = index - 3;
            [10 + 153 * (pair % 2), 124 + 27 * (pair / 2), 147, 20]
        };
        item(&mut words, id, label, rect, true);
    }
    if role == Some(Role::Laptop) {
        item(&mut words, pad::ID, pad::LABEL, [10, 125, 300, 40], true);
    }
    words.push(0);
    words
        .as_chunks::<2>()
        .0
        .iter()
        .map(|p| u32::from(p[0]) | (u32::from(p[1]) << 16))
        .collect()
}

thread_local! {
    static MODEL: RefCell<Fixture> = RefCell::default();
    static PANEL: RefCell<Option<trial::Panel>> = const { RefCell::new(None) };
    static LAST: RefCell<String> = const { RefCell::new(String::new()) };
}

fn update(dialog: HWND, command: Option<Command>) -> windows::core::Result<()> {
    // Drop the borrow before the synchronous call into Win32 can reenter.
    let status =
        if let Some(text) = PANEL.with_borrow_mut(|p| p.as_mut().map(|p| p.update(command))) {
            if LAST.with_borrow(|last| last == &text) {
                return Ok(());
            }
            LAST.replace(text.clone());
            text
        } else {
            MODEL.with_borrow_mut(|model| {
                if let Some(command) = command {
                    model.apply(command);
                }
                model.status()
            })
        };
    let text: Vec<u16> = status.encode_utf16().chain([0]).collect();
    // SAFETY: Live dialog and child on this thread. SetDlgItemTextW copies
    // the terminated UTF-16 string before returning.
    unsafe { SetDlgItemTextW(dialog, i32::from(STATUS), PCWSTR(text.as_ptr()))? };
    if let Some(enabled) = PANEL.with_borrow(|p| p.as_ref().and_then(trial::Panel::pad_enabled)) {
        pad::enable(dialog, enabled)?;
    }
    Ok(())
}

fn active(dialog: HWND) -> bool {
    // SAFETY: Inspect our live dialog on its owner thread.
    unsafe {
        GetForegroundWindow() == dialog
            && !IsIconic(dialog).as_bool()
            && IsWindowVisible(dialog).as_bool()
    }
}

fn handle(dialog: HWND, message: u32, w: WPARAM, l: LPARAM) -> windows::core::Result<isize> {
    if let Some(result) = handle_initial(dialog, message, w)? {
        return Ok(result);
    }
    if let Some(result) = handle_focus(dialog, message, w)? {
        return Ok(result);
    }
    Ok(handle_other(dialog, message, w, l)?.unwrap_or(0))
}

fn handle_initial(dialog: HWND, message: u32, w: WPARAM) -> windows::core::Result<Option<isize>> {
    match message {
        WM_INITDIALOG => {
            initialize(dialog)?;
            return Ok(Some(1));
        }
        WM_TIMER if w.0 == REFRESH && PANEL.with_borrow(Option::is_some) => {
            let foreground = active(dialog);
            if foreground {
                pad::check_focus(dialog)?;
            }
            update(dialog, Some(Focus(foreground)))?;
            return Ok(Some(1));
        }
        _ => {}
    }
    Ok(None)
}

fn initialize(dialog: HWND) -> windows::core::Result<()> {
    if PANEL
        .with_borrow(|p| p.as_ref().and_then(trial::Panel::pad_enabled))
        .is_some()
    {
        pad::install(dialog)?;
    }
    if PANEL.with_borrow(Option::is_some) {
        // SAFETY: Use a window-owned timer on this thread, without
        // a callback. Destruction also releases it on error.
        if unsafe { SetTimer(Some(dialog), REFRESH, 50, None) } == 0 {
            return Err(windows::core::Error::from_thread());
        }
    }
    update(dialog, None)?;
    Ok(())
}

fn handle_focus(dialog: HWND, message: u32, w: WPARAM) -> windows::core::Result<Option<isize>> {
    let Some(command) = focus_command(message, w) else {
        return Ok(None);
    };
    update(dialog, Some(command))?;
    Ok(Some(0))
}

fn focus_command(message: u32, w: WPARAM) -> Option<Command> {
    match message {
        WM_ACTIVATE => Some(Focus(w.0 as u16 != WA_INACTIVE as u16 && w.0 >> 16 == 0)),
        WM_CANCELMODE | WM_ENTERMENULOOP | WM_ENTERSIZEMOVE => Some(Stop),
        WM_SHOWWINDOW | WM_ACTIVATEAPP if w.0 == 0 => Some(Focus(false)),
        WM_SIZE if w.0 == SIZE_MINIMIZED as usize => Some(Focus(false)),
        _ => None,
    }
}

fn handle_other(
    dialog: HWND,
    message: u32,
    w: WPARAM,
    l: LPARAM,
) -> windows::core::Result<Option<isize>> {
    match message {
        WM_COMMAND if w.0 >> 16 == BN_CLICKED as usize => {
            return handle_command(dialog, w, l).map(Some);
        }
        WM_CLOSE => {
            update(dialog, Some(Stop))?;
            // SAFETY: End only the modal dialog currently invoking us.
            unsafe { EndDialog(dialog, 1)? };
            return Ok(Some(1));
        }
        WM_DESTROY => {
            MODEL.with_borrow_mut(|model| model.apply(Stop));
            if PANEL
                .with_borrow_mut(|p| p.as_mut().map(|p| p.update(Some(Stop))))
                .is_some()
            {
                // SAFETY: Stop this dialog's own timer before destruction.
                let _ = unsafe { KillTimer(Some(dialog), REFRESH) };
            }
        }
        _ => {}
    }
    Ok(None)
}

fn handle_command(dialog: HWND, w: WPARAM, l: LPARAM) -> windows::core::Result<isize> {
    let id = w.0 as u16;
    if i32::from(id) == IDCANCEL.0 {
        update(dialog, Some(Stop))?;
        return Ok(1);
    }
    let buttons = PANEL.with_borrow(|panel| panel.as_ref().map_or(BUTTONS, trial::Panel::buttons));
    if let Some(&(_, _, command)) = buttons.iter().find(|b| b.0 == id) {
        // SAFETY: Inspect only our live dialog. Compare the sender
        // as an opaque value, never dereference message parameters.
        let button = unsafe { GetDlgItem(Some(dialog), i32::from(id))? };
        if button.0 as isize != l.0 {
            return Ok(0);
        }
        if !active(dialog) {
            update(dialog, Some(Focus(false)))?;
        } else {
            update(dialog, Some(command))?;
        }
        return Ok(1);
    }
    Ok(0)
}

// SAFETY: Win32 supplies the dialog HWND and calls this function on its
// owner thread with the DLGPROC ABI. Never unwind through the message loop.
unsafe extern "system" fn dialog_proc(dialog: HWND, msg: u32, w: WPARAM, l: LPARAM) -> isize {
    match catch_unwind(|| handle(dialog, msg, w, l)) {
        Ok(Ok(result)) => result,
        _ => {
            fail_closed(dialog);
            1
        }
    }
}

fn fail_closed(dialog: HWND) {
    // Stop before returning to the modal loop, even if the status update
    // failed. Do not unwind across either of the native callbacks.
    let stopped = catch_unwind(|| {
        PANEL.with_borrow(|panel| {
            if let Some(panel) = panel {
                panel.stop();
            }
        })
    });
    // SAFETY: End only the modal dialog currently invoking the handler.
    if stopped.is_err() || unsafe { EndDialog(dialog, -1) }.is_err() {
        std::process::abort();
    }
}

pub(super) fn run(mode: Mode) -> Result<(), &'static str> {
    let role = match mode {
        Mode::Synthetic => None,
        Mode::Trial(role, profile) => {
            PANEL.replace(Some(trial::Panel::new(role, profile)));
            Some(role)
        }
    };
    let layout = template(role);
    // SAFETY: Borrow the process module. The DWORD-aligned, fully initialized
    // template and callback outlive the modal call. The dialog manager owns
    // and destroys all its child controls before returning.
    let result = unsafe {
        let module = GetModuleHandleW(None).map_err(|_| "Cannot obtain fixture module.")?;
        DialogBoxIndirectParamW(
            Some(module.into()),
            layout.as_ptr().cast(),
            None,
            Some(dialog_proc),
            LPARAM(0),
        )
    };
    // Join only after the modal loop has ended, outside the FFI callback.
    drop(PANEL.take());
    LAST.take();
    if result == 1 {
        Ok(())
    } else {
        Err("Synthetic dialog failed.")
    }
}

#[test]
fn template_has_complete_aligned_controls_and_unique_access_keys() {
    for (role, buttons) in [
        (None, BUTTONS),
        (Some(Role::Host), trial::HOST),
        (Some(Role::Laptop), trial::LAPTOP),
    ] {
        check_layout(role, buttons);
    }
}

#[cfg(test)]
fn check_layout(role: Option<Role>, buttons: &[Button]) {
    // Decode the exact memory layout consumed by the dialog manager. This
    // test never calls a Win32 function or creates a window.
    let bytes: Vec<_> = template(role)
        .into_iter()
        .flat_map(u32::to_le_bytes)
        .collect();
    let words: Vec<_> = bytes
        .as_chunks::<2>()
        .0
        .iter()
        .copied()
        .map(u16::from_le_bytes)
        .collect();
    let mut keys = std::collections::BTreeSet::new();
    let mut ids = std::collections::BTreeSet::new();
    let text_end = |start: usize| start + words[start..].iter().position(|&w| w == 0).unwrap();
    let laptop = role == Some(Role::Laptop);
    assert_eq!(
        usize::from(words[4]),
        buttons.len() + 2 + usize::from(laptop)
    );
    assert_eq!(&words[9..11], &[0, 0]);
    let mut start = text_end(text_end(11) + 2) + 1; // title, point size, face
    for index in 0..usize::from(words[4]) {
        start = start.next_multiple_of(2);
        let item = &words[start..];
        assert!(item[4] + item[6] <= words[7]);
        assert!(item[5] + item[7] <= words[8]);
        assert!(ids.insert(item[8]));
        assert_eq!(item[9], 0xffff);
        let end = text_end(start + 11);
        if index < 2 {
            assert_eq!(item[10], 0x82);
        } else if laptop && index == buttons.len() + 2 {
            assert_eq!(item[8], pad::ID);
            assert_eq!(item[10], 0x80);
            assert_ne!(item[1] & (WS_DISABLED.0 >> 16) as u16, 0);
            assert_ne!(item[1] & (WS_TABSTOP.0 >> 16) as u16, 0);
        } else {
            let (id, label, _) = buttons[index - 2];
            assert_eq!(item[8], id);
            assert_eq!(item[10], 0x80);
            assert_ne!(item[1] & (WS_TABSTOP.0 >> 16) as u16, 0);
            assert_eq!(String::from_utf16(&words[start + 11..end]).unwrap(), label);
            assert!(
                keys.insert(
                    label
                        .split_once('&')
                        .unwrap()
                        .1
                        .chars()
                        .next()
                        .unwrap()
                        .to_ascii_lowercase()
                )
            );
        }
        assert_eq!(words[end + 1], 0);
        start = end + 2;
    }
    assert!(ids.contains(&STATUS));
    assert!(
        buttons
            .iter()
            .any(|&(id, _, command)| i32::from(id) == IDCANCEL.0 && command == Stop)
    );
    assert_eq!(start.next_multiple_of(2), words.len());
}

#[cfg(test)]
mod lifecycle;
