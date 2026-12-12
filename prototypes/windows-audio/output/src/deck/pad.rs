//! A foreground, focusable child for the owned test game. No capture,
//! raw input, global key state, window discovery or input injection.
use super::{layout::PAD, window::*, *};
use std::panic::catch_unwind;
use stream_io_native_session::live::gameplay::PadEvent;
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Gdi::*,
    System::SystemInformation::GetTickCount,
    UI::{
        Controls::WM_MOUSELEAVE,
        Input::KeyboardAndMouse::*,
        Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
        WindowsAndMessaging::*,
    },
};

pub(super) fn install(dialog: HWND) -> Result {
    let pad = child(dialog, PAD)?;
    // SAFETY: The parent outlives the subclass on its own child. Only an
    // opaque parent HWND is passed, never a pointer to a Rust object.
    if unsafe { SetWindowSubclass(pad, Some(procedure), 1, dialog as usize) } == 0 {
        return Err("Cannot initialize the test target");
    }
    Ok(())
}

fn bounds(pad: HWND) -> Result<(RECT, Picture)> {
    let mut rect = RECT {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    // SAFETY: Get the client rectangle of our live child on this thread.
    if unsafe { GetClientRect(pad, &mut rect) } == 0 {
        return Err("Cannot measure test target");
    }
    let image = Picture::fit(rect.right, rect.bottom).ok_or("Test target too small")?;
    Ok((rect, image))
}

fn fill(dc: HDC, area: RECT, color: SYS_COLOR_INDEX) -> bool {
    // SAFETY: Only used between BeginPaint and EndPaint on our pad. System
    // color brushes are borrowed, and the rectangle lives through the call.
    unsafe { FillRect(dc, &area, GetSysColorBrush(color)) != 0 }
}

fn paint(pad: HWND, owner: &Panel) -> Result {
    let status = owner.handle.status();
    let (client, image) = bounds(pad)?;
    let Picture {
        x,
        y,
        width,
        height,
    } = image;
    let face = RECT {
        left: x,
        top: y,
        right: x + width,
        bottom: y + height,
    };
    let square = |x, y, r| RECT {
        left: x - r,
        top: y - r,
        right: x + r + 1,
        bottom: y + r + 1,
    };
    // SAFETY: This child owns the complete client area. User32 initializes
    // all PAINTSTRUCT fields. Balance each BeginPaint before returning.
    let drawn = unsafe {
        let mut ps: PAINTSTRUCT = std::mem::zeroed();
        let dc = BeginPaint(pad, &mut ps);
        if dc == 0 {
            return Err("Cannot paint test target");
        }
        let mut ok = fill(dc, client, COLOR_BTNFACE)
            && fill(
                dc,
                face,
                if status.input {
                    COLOR_WINDOW
                } else {
                    COLOR_3DSHADOW
                },
            );
        if status.input {
            if owner.role == Role::Host {
                let col = i32::from(status.position) + 4;
                let marker = square(x + (2 * col + 1) * width / 18, y + height / 2, width / 24);
                ok &= fill(
                    dc,
                    marker,
                    if status.a {
                        COLOR_HIGHLIGHT
                    } else {
                        COLOR_WINDOWTEXT
                    },
                );
            }
            if let Some((px, py)) = status.pointer {
                let px = x + i32::from(px) * (width - 1) / 1919;
                let py = y + i32::from(py) * (height - 1) / 1079;
                ok &= fill(
                    dc,
                    square(px, py, if status.b { 6 } else { 3 }),
                    COLOR_HIGHLIGHT,
                );
            }
            if GetFocus() == pad {
                ok &= DrawFocusRect(dc, &face) != 0;
            }
        }
        EndPaint(pad, &ps);
        ok
    };
    drawn.then_some(()).ok_or("Cannot draw test target")
}

fn modified() -> bool {
    // SAFETY: Query only this UI queue's modifier state on candidate
    // presses in the focused pad. Never query asynchronous key state.
    [VK_SHIFT, VK_CONTROL, VK_MENU, VK_LWIN, VK_RWIN]
        .into_iter()
        .any(|key| unsafe { GetKeyState(i32::from(key)) < 0 })
}

fn track_exit(pad: HWND) -> Result {
    let mut request = TRACKMOUSEEVENT {
        cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
        dwFlags: TME_LEAVE,
        hwndTrack: pad,
        dwHoverTime: 0,
    };
    // SAFETY: The initialized request and this thread's child are valid
    // for the entire call. Observe only departure from this one child.
    if unsafe { TrackMouseEvent(&mut request) } == 0 {
        return Err("Cannot track test pad exit");
    }
    Ok(())
}

fn handle(dialog: HWND, pad: HWND, msg: u32, w: WPARAM, l: LPARAM) -> Result<Option<LRESULT>> {
    use PadEvent::*;
    let owner = panel()?;
    if msg == WM_PAINT {
        paint(pad, &owner)?;
        return Ok(Some(0));
    }
    if owner.role != Role::Laptop {
        return Ok(None);
    }
    let link = &owner.handle;
    match msg {
        WM_KILLFOCUS | WM_CANCELMODE | WM_CAPTURECHANGED | WM_SYSKEYDOWN => {
            link.pad_event(Blur);
            return Ok(None);
        }
        WM_MOUSELEAVE => {
            link.pad_event(PointerLeft);
            return Ok(None);
        }
        WM_CHAR if w == usize::from(VK_SPACE) => return Ok(Some(0)),
        WM_MOUSEACTIVATE if !active(dialog) => return Ok(Some(MA_ACTIVATEANDEAT as isize)),
        WM_SETFOCUS | WM_MOUSEMOVE | WM_LBUTTONDOWN | WM_LBUTTONDBLCLK | WM_LBUTTONUP => {}
        WM_KEYDOWN | WM_KEYUP
            if [VK_LEFT, VK_RIGHT, VK_SPACE]
                .iter()
                .any(|v| w == usize::from(*v)) => {}
        _ => return Ok(None),
    }

    // SAFETY: Inspect only the enabled and focused state of the child
    // currently invoking us. The timestamp is for this thread's message.
    let (enabled, focused, age) = unsafe {
        (
            IsWindowEnabled(pad) != 0,
            GetFocus() == pad,
            GetTickCount().wrapping_sub(GetMessageTime() as u32),
        )
    };
    let status = link.status();
    if owner.compact.get() || !enabled || !active(dialog) || !status.input || age >= 250 {
        if status.pad_focused {
            link.pad_event(Blur);
        }
        return Ok(Some(0));
    }
    if msg == WM_SETFOCUS {
        if focused {
            link.pad_event(Focus);
        }
        return Ok(None);
    }
    if matches!(msg, WM_KEYDOWN | WM_KEYUP) {
        let down = msg == WM_KEYDOWN;
        if focused
            && status.pad_focused
            && let Some(action) = key(w, down, l & (1 << 30) != 0, down && modified())
        {
            link.pad_event(Input(action));
        }
        return Ok(Some(0));
    }

    // Win32 supplies signed client coordinates in the two low WORDs.
    let (_, image) = bounds(pad)?;
    let point = image.point(l as i16 as i32, (l >> 16) as i16 as i32);
    let button = match msg {
        WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => Some(true),
        WM_LBUTTONUP => Some(false),
        _ => None,
    };
    match pointer(
        status,
        focused,
        point,
        button,
        button == Some(true) && modified(),
        w & 1 != 0,
    ) {
        PointerAction::Ignore => {}
        PointerAction::Release => {
            link.pad_event(PointerLeft);
        }
        // A click to acquire (or reacquire after leaving) never presses B.
        PointerAction::Focus if focused => {
            link.pad_event(Focus);
        }
        PointerAction::Focus => {
            // SAFETY: Focus only our child. WM_SETFOCUS runs inline.
            unsafe {
                SetFocus(pad);
            }
        }
        PointerAction::Send(x, y, action) => {
            track_exit(pad)?;
            link.pad_event(Pointer(x, y));
            if let Some(action) = action {
                link.pad_event(Input(action));
            }
        }
    }
    Ok(Some(0))
}

// SAFETY: Comctl32 calls this SUBCLASSPROC on the creating thread and
// retains only the static callback and the parent HWND. Remove the
// subclass at destruction and never unwind through the foreign callback.
unsafe extern "system" fn procedure(
    pad: HWND,
    msg: u32,
    w: WPARAM,
    l: LPARAM,
    id: usize,
    parent: usize,
) -> LRESULT {
    let dialog = parent as HWND;
    if msg == WM_NCDESTROY {
        // SAFETY: The callback and ID name this child's current subclass.
        unsafe {
            RemoveWindowSubclass(pad, Some(procedure), id);
        }
    }
    match catch_unwind(|| handle(dialog, pad, msg, w, l)) {
        Ok(Ok(Some(value))) => value,
        Ok(Ok(None)) => {
            // SAFETY: Continue with the original arguments unchanged.
            let value = unsafe { DefSubclassProc(pad, msg, w, l) };
            if msg == WM_GETDLGCODE {
                value | DLGC_WANTARROWS as isize
            } else {
                value
            }
        }
        _ => {
            fail_closed(dialog);
            0
        }
    }
}
