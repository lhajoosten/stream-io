//! Only the dedicated laptop child receives these ordinary dialog messages.
//! The child never captures the pointer, installs a hook or forwards text.
use super::{PANEL, active, fail_closed, update};
use std::panic::catch_unwind;
use stream_io_native_session::control_trial::{Action, PadEvent};
use windows::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, WPARAM},
    System::SystemServices::MK_LBUTTON,
    UI::{
        Controls::WM_MOUSELEAVE,
        Input::KeyboardAndMouse::*,
        Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
        WindowsAndMessaging::*,
    },
};

pub(super) const ID: u16 = 22;
pub(super) const LABEL: &str = "Test pad (Left / Right, Space, left mouse)";

pub(super) fn install(dialog: HWND) -> windows::core::Result<()> {
    // SAFETY: Both HWNDs are live on this thread. The dialog owns the pad
    // and outlives its subclass. No references or pointers to Rust state
    // cross the ABI. The callback removes itself at WM_NCDESTROY.
    unsafe {
        let pad = GetDlgItem(Some(dialog), i32::from(ID))?;
        SetWindowSubclass(pad, Some(procedure), 1, dialog.0 as usize).ok()
    }
}

fn focused(dialog: HWND) -> windows::core::Result<bool> {
    // SAFETY: Both the dialog and its child are owned by this UI thread.
    unsafe { Ok(GetFocus() == GetDlgItem(Some(dialog), i32::from(ID))?) }
}

pub(super) fn check_focus(dialog: HWND) -> windows::core::Result<()> {
    // Back up WM_KILLFOCUS. Before first focus, Blur is a no-op.
    if PANEL.with_borrow(|p| p.as_ref().and_then(super::trial::Panel::pad_enabled)) == Some(true)
        && !focused(dialog)?
    {
        dispatch(PadEvent::Blur);
    }
    Ok(())
}

pub(super) fn enable(dialog: HWND, enabled: bool) -> windows::core::Result<()> {
    // SAFETY: No panel borrow across this potentially reentrant call to our
    // dialog's child. EnableWindow returns the previous disabled state.
    unsafe {
        let pad = GetDlgItem(Some(dialog), i32::from(ID))?;
        if enabled != IsWindowEnabled(pad).as_bool() {
            let _ = EnableWindow(pad, enabled);
        }
    }
    Ok(())
}

fn modified() -> bool {
    // SAFETY: Called only on a candidate down inside the focused pad. Query
    // the receiving thread's modifiers for this message, never async state.
    [VK_SHIFT, VK_CONTROL, VK_MENU, VK_LWIN, VK_RWIN]
        .iter()
        .any(|key| unsafe { GetKeyState(i32::from(key.0)) < 0 })
}

fn key_action(key: WPARAM, down: bool, repeat: bool, modified: bool) -> Option<Action> {
    if down && (repeat || modified) {
        return None;
    }
    match VIRTUAL_KEY(u16::try_from(key.0).ok()?) {
        VK_LEFT if down => Some(Action::Left),
        VK_RIGHT if down => Some(Action::Right),
        VK_SPACE => Some(Action::A(down)),
        _ => None,
    }
}

fn dispatch(event: PadEvent) {
    PANEL.with_borrow(|panel| {
        if let Some(panel) = panel {
            panel.pad_event(event);
        }
    });
}

fn deliver(dialog: HWND, event: PadEvent) -> windows::core::Result<()> {
    dispatch(event);
    update(dialog, None)
}

// Return true to suppress the button's normal activation and mouse capture.
// Tab, Esc and other local navigation remain with the dialog manager.
fn handle(dialog: HWND, pad: HWND, msg: u32, w: WPARAM, l: LPARAM) -> windows::core::Result<bool> {
    if handle_release(dialog, msg, w)? {
        return Ok(false);
    }
    if let Some(handled) = select_input_message(msg, w) {
        return Ok(handled);
    }
    if !ready_for_input(dialog, pad, msg)? {
        return Ok(true);
    }
    let Some(event) = input_event(pad, msg, w, l)? else {
        return Ok(true);
    };
    deliver(dialog, event)?;
    Ok(msg != WM_SETFOCUS)
}

fn ready_for_input(dialog: HWND, pad: HWND, msg: u32) -> windows::core::Result<bool> {
    use PadEvent::Blur;
    // SAFETY: Only inspect the live child in its owning thread's callback.
    if !active(dialog) || !unsafe { IsWindowEnabled(pad) }.as_bool() {
        deliver(dialog, Blur)?;
        return Ok(false);
    }
    // SAFETY: GetFocus is local to this thread's message queue. Focus on the
    // first click runs WM_SETFOCUS synchronously. Do not send that click.
    if unsafe { GetFocus() } != pad {
        if matches!(msg, WM_LBUTTONDOWN | WM_LBUTTONDBLCLK) {
            let _ = unsafe { SetFocus(Some(pad)) };
        } else {
            deliver(dialog, Blur)?;
        }
        return Ok(false);
    }
    Ok(true)
}

fn is_pad_key(w: WPARAM) -> bool {
    [VK_LEFT, VK_RIGHT, VK_SPACE]
        .iter()
        .any(|k| w.0 == usize::from(k.0))
}

fn handle_release(dialog: HWND, msg: u32, w: WPARAM) -> windows::core::Result<bool> {
    use PadEvent::*;
    match msg {
        WM_KILLFOCUS | WM_CANCELMODE | WM_CAPTURECHANGED | WM_SYSKEYDOWN => {
            deliver(dialog, Blur)?;
        }
        WM_MOUSELEAVE => deliver(dialog, PointerLeft)?,
        // A release outside the pad can also be apparent on re-entry,
        // before a queued leave notification reaches this child.
        WM_MOUSEMOVE if w.0 & MK_LBUTTON.0 as usize == 0 => dispatch(PointerLeft),
        _ => return Ok(false),
    }
    Ok(true)
}

fn select_input_message(msg: u32, w: WPARAM) -> Option<bool> {
    match msg {
        WM_CHAR if w.0 == usize::from(VK_SPACE.0) => Some(true),
        WM_SETFOCUS | WM_LBUTTONDOWN | WM_LBUTTONDBLCLK | WM_LBUTTONUP => None,
        WM_KEYDOWN | WM_KEYUP if is_pad_key(w) => None,
        _ => Some(false),
    }
}

fn input_event(
    pad: HWND,
    msg: u32,
    w: WPARAM,
    l: LPARAM,
) -> windows::core::Result<Option<PadEvent>> {
    use PadEvent::*;
    let event = match msg {
        WM_SETFOCUS => Focus,
        WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
            if modified() {
                return Ok(None);
            }
            let mut leave = TRACKMOUSEEVENT {
                cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: TME_LEAVE,
                hwndTrack: pad,
                dwHoverTime: 0,
            };
            // SAFETY: Track only departure from this live child. The stack
            // structure is initialized and valid throughout the call.
            unsafe { TrackMouseEvent(&mut leave)? };
            Input(Action::B(true))
        }
        WM_LBUTTONUP => Input(Action::B(false)),
        _ => {
            let down = msg == WM_KEYDOWN;
            let repeat = l.0 & (1 << 30) != 0;
            let Some(action) = key_action(w, down, repeat, down && modified()) else {
                return Ok(None);
            };
            Input(action)
        }
    };
    Ok(Some(event))
}

// SAFETY: Installed by install() on our own child only. Comctl32 calls this
// SUBCLASSPROC on the dialog thread. Forward original parameters unchanged
// to the next procedure. A Rust panic cannot unwind through the ABI.
unsafe extern "system" fn procedure(
    pad: HWND,
    msg: u32,
    w: WPARAM,
    l: LPARAM,
    id: usize,
    owner: usize,
) -> LRESULT {
    let dialog = HWND(owner as *mut _);
    if msg == WM_NCDESTROY {
        // SAFETY: Remove only this child's current subclass before teardown.
        let _ = unsafe { RemoveWindowSubclass(pad, Some(procedure), id) };
    }
    match catch_unwind(|| handle(dialog, pad, msg, w, l)) {
        Ok(Ok(true)) => LRESULT(0),
        Ok(Ok(false)) => {
            // SAFETY: Continue the original subclass call on the same thread.
            let result = unsafe { DefSubclassProc(pad, msg, w, l) };
            if msg == WM_GETDLGCODE {
                LRESULT(result.0 | DLGC_WANTARROWS as isize)
            } else {
                result
            }
        }
        _ => {
            fail_closed(dialog);
            LRESULT(0)
        }
    }
}

#[cfg(test)]
pub(super) fn check_initial_state(dialog: HWND) {
    use windows::Win32::UI::Shell::GetWindowSubclass;
    let mut owner = 0;
    // SAFETY: During the hidden probe this child and dialog are both live,
    // the callback is static and owner is writable for the entire call.
    let pad = unsafe {
        let pad = GetDlgItem(Some(dialog), i32::from(ID)).unwrap();
        assert!(!IsWindowEnabled(pad).as_bool());
        assert!(GetWindowSubclass(pad, Some(procedure), 1, Some(&mut owner)).as_bool());
        pad
    };
    assert_eq!(owner, dialog.0 as usize);
    assert!(!focused(dialog).unwrap());
    // Direct call, without posting any keyboard or mouse messages.
    assert!(handle(dialog, pad, WM_LBUTTONDOWN, WPARAM(0), LPARAM(0)).unwrap());
    assert!(!focused(dialog).unwrap());
}

#[test]
fn only_plain_non_repeated_pad_keys_start_an_action() {
    for (key, action) in [
        (VK_LEFT, Action::Left),
        (VK_RIGHT, Action::Right),
        (VK_SPACE, Action::A(true)),
    ] {
        let key = WPARAM(usize::from(key.0));
        assert_eq!(key_action(key, true, false, false), Some(action));
        assert_eq!(key_action(key, true, true, false), None);
        assert_eq!(key_action(key, true, false, true), None);
    }
    // A modifier pressed after Space must not swallow the release.
    assert_eq!(
        key_action(WPARAM(usize::from(VK_SPACE.0)), false, true, true),
        Some(Action::A(false))
    );
    for key in [VK_TAB, VK_ESCAPE, VK_RETURN, VK_A, VK_LWIN] {
        assert_eq!(
            key_action(WPARAM(usize::from(key.0)), true, false, false),
            None
        );
    }
}
