use super::{layout::*, *};
use crate::game::Audio;
use std::{
    cell::{Cell, RefCell},
    collections::BTreeMap,
    panic::catch_unwind,
    rc::Rc,
};
use stream_io_native_session::live::gameplay::{Handle, PadEvent};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Gdi::*,
    System::LibraryLoader::GetModuleHandleW,
    UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};

const TIMER: usize = 1;
pub(super) type Result<T = ()> = std::result::Result<T, &'static str>;

// The modal loop owns both handles. No references cross the ABI. Clone
// the Rc before calling Win32 so nested callbacks can borrow the slot.
thread_local! {
    static PANEL: RefCell<Option<Rc<Panel>>> = const { RefCell::new(None) };
}

pub(super) struct Panel {
    pub role: Role,
    pub handle: Handle,
    audio: Audio,
    closing: Cell<bool>,
    pinned: Cell<bool>,
    snapshot: Cell<Option<u64>>,
    choice: Cell<Option<Choice>>,
    text: RefCell<BTreeMap<i32, String>>,
}

pub(super) fn panel() -> Result<Rc<Panel>> {
    PANEL
        .with_borrow(Clone::clone)
        .ok_or("Session controls unavailable")
}

pub(super) fn child(dialog: HWND, id: i32) -> Result<HWND> {
    // SAFETY: Look up a template child of the live dialog on its own thread.
    let item = unsafe { GetDlgItem(dialog, id) };
    (item != 0).then_some(item).ok_or("Missing session control")
}

pub(super) fn active(dialog: HWND) -> bool {
    // SAFETY: Inspect only our local dialog. A visible background window
    // can still report status, but cannot grant permissions or send input.
    unsafe {
        GetForegroundWindow() == dialog && IsWindowVisible(dialog) != 0 && IsIconic(dialog) == 0
    }
}

fn enable(dialog: HWND, id: i32, on: bool) -> Result {
    let item = child(dialog, id)?;
    // SAFETY: This child lives on the calling thread. Preserve a visible
    // keyboard focus target if the current button just became ineligible.
    unsafe {
        if (IsWindowEnabled(item) != 0) != on {
            if !on && GetFocus() == item {
                // Never auto-focus the pad because a grant changed.
                let next = GetNextDlgTabItem(dialog, item, 0);
                let next = if next == 0 || next == child(dialog, PAD)? {
                    child(dialog, IDCANCEL)?
                } else {
                    next
                };
                SendMessageW(dialog, WM_NEXTDLGCTL, next as WPARAM, 1);
            }
            EnableWindow(item, on.into());
        }
    }
    Ok(())
}

fn place(dialog: HWND, pinned: bool) -> Result {
    // SAFETY: Only inspect the live window's nearest work area. No HWND
    // from another process is used as the owner or as an input target.
    unsafe {
        let monitor = MonitorFromWindow(dialog, MONITOR_DEFAULTTONEAREST);
        let mut info: MONITORINFO = std::mem::zeroed();
        info.cbSize = size_of::<MONITORINFO>() as u32;
        let mut rect: RECT = std::mem::zeroed();
        if monitor == 0
            || GetMonitorInfoW(monitor, &mut info) == 0
            || GetWindowRect(dialog, &mut rect) == 0
        {
            return Err("Cannot locate session controls");
        }
        let work = info.rcWork;
        let x = work.right - (rect.right - rect.left);
        let y = work.bottom - (rect.bottom - rect.top);
        let order = if pinned { HWND_TOPMOST } else { HWND_NOTOPMOST };
        if x < work.left
            || y < work.top
            || SetWindowPos(dialog, order, x, y, 0, 0, SWP_NOSIZE | SWP_NOACTIVATE) == 0
        {
            return Err("Session controls do not fit");
        }
    }
    Ok(())
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

// The combo may abbreviate a long name. Require a second, fully visible
// preview in the actual dialog font before enabling the approval button.
fn preview(dialog: HWND, name: &str) -> Result<Option<String>> {
    let label = child(dialog, PREVIEW)?;
    // SAFETY: The DC and font belong to this live static. Restore the
    // previous font and release the DC before returning. DrawText reads
    // the local buffer and measures only, without modifying name or UI.
    unsafe {
        let mut rect: RECT = std::mem::zeroed();
        if GetClientRect(label, &mut rect) == 0 {
            return Err("Cannot size output preview");
        }
        let font = SendMessageW(label, WM_GETFONT, 0, 0);
        let dc = GetDC(label);
        if dc == 0 {
            return Err("Cannot measure output preview");
        }
        let original = SelectObject(dc, font);
        let mut needed = rect;
        let mut text = wide(name);
        let height = DrawTextW(
            dc,
            text.as_mut_ptr(),
            -1,
            &mut needed,
            DT_CALCRECT | DT_WORDBREAK | DT_NOPREFIX,
        );
        SelectObject(dc, original);
        ReleaseDC(label, dc);
        Ok(
            (original != 0 && height > 0 && needed.right <= rect.right && height <= rect.bottom)
                .then(|| name.to_owned()),
        )
    }
}

impl Panel {
    fn stop(&self) {
        self.handle.stop();
        self.audio.stop();
    }

    fn label(&self, dialog: HWND, id: i32, text: String) -> Result {
        if self.text.borrow().get(&id) == Some(&text) {
            return Ok(());
        }
        // SAFETY: User32 copies the terminated text into our own live
        // control synchronously. No RefCell borrow spans this call.
        if unsafe { SetDlgItemTextW(dialog, id, wide(&text).as_ptr()) } == 0 {
            return Err("Cannot update session controls");
        }
        self.text.borrow_mut().insert(id, text);
        Ok(())
    }

    fn outputs(&self, dialog: HWND, audio: &AudioStatus) -> Result {
        let snapshot = (audio.state == AudioState::Choosing).then_some(audio.snapshot);
        if self.snapshot.get() == snapshot {
            return Ok(());
        }
        self.choice.set(None);
        self.snapshot.set(None);
        let list = child(dialog, OUTPUTS)?;
        // SAFETY: Synchronous calls to our non-sorted drop-down. Each
        // string lives until CB_ADDSTRING returns. Verify the row numbers
        // exactly match the snapshot, including unselectable entries.
        unsafe {
            SendMessageW(list, CB_RESETCONTENT, 0, 0);
            if snapshot.is_some() {
                for (i, name) in audio.devices.iter().enumerate() {
                    let item = if name.is_empty() {
                        "(unavailable)"
                    } else {
                        name
                    };
                    if SendMessageW(list, CB_ADDSTRING, 0, wide(item).as_ptr() as LPARAM)
                        != i as isize
                    {
                        return Err("Cannot list outputs");
                    }
                }
            }
        }
        self.snapshot.set(snapshot);
        self.label(dialog, PREVIEW, String::new())?;
        enable(dialog, OUTPUTS, snapshot.is_some())
    }

    fn choose(&self, dialog: HWND, audio: &AudioStatus) -> Result {
        self.choice.set(None);
        let Some(snapshot) = self.snapshot.get() else {
            return Ok(());
        };
        let list = child(dialog, OUTPUTS)?;
        // SAFETY: Read only the current row on our own drop-down.
        let index = unsafe { SendMessageW(list, CB_GETCURSEL, 0, 0) } as usize;
        let choice = Choice { snapshot, index };
        let text = if let Some(name) = selected(audio, Some(choice)) {
            if let Some(text) = preview(dialog, name)? {
                self.choice.set(Some(choice));
                text
            } else {
                "Output name does not fit. Choose a different output.".into()
            }
        } else {
            "Unavailable or ambiguous output. Choose another.".into()
        };
        self.label(dialog, PREVIEW, text)?;
        // SAFETY: Complete the preview paint before enabling confirmation.
        if unsafe { UpdateWindow(child(dialog, PREVIEW)?) } == 0 {
            self.choice.set(None);
        }
        Ok(())
    }

    fn command(&self, dialog: HWND, cmd: Command) -> Result {
        let audio = self.audio.status();
        let choice = self.choice.get();
        if !allowed(cmd, self.role, self.handle.status(), &audio, choice) {
            return Ok(());
        }
        match cmd {
            Command::List => self.audio.refresh(),
            Command::Confirm => {
                let list = child(dialog, OUTPUTS)?;
                // SAFETY: A cancelled drop-down can restore a different
                // selection. Confirm only the closed list's previewed row.
                if let Some(choice) = choice
                    && unsafe {
                        SendMessageW(list, CB_GETDROPPEDSTATE, 0, 0) == 0
                            && SendMessageW(list, CB_GETCURSEL, 0, 0) == choice.index as isize
                    }
                {
                    self.audio.select(choice.snapshot, choice.index);
                }
            }
            Command::StopAudio => self.audio.stop(),
            Command::Mute => self.audio.mute(true),
            Command::Unmute => self.audio.mute(false),
            Command::Lower => self.audio.set_level(audio.level - 1),
            Command::Raise => self.audio.set_level(audio.level + 1),
            Command::Allow | Command::Revoke => {
                self.handle.set_input(cmd == Command::Allow);
            }
        }
        Ok(())
    }

    fn refresh(&self, dialog: HWND) -> Result {
        let pad = child(dialog, PAD)?;
        // SAFETY: Focus is local to this dialog's thread. Back up
        // WM_KILLFOCUS even during a native menu or move loop.
        if self.handle.status().pad_focused && (!active(dialog) || unsafe { GetFocus() } != pad) {
            self.handle.pad_event(PadEvent::Blur);
        }
        let status = self.handle.poll();
        if status.phase == Phase::Ended {
            return close(dialog, self);
        }
        // Do not cover the separate display-approval prompt. After the
        // first frame, stay reachable above borderless fullscreen video.
        if status.phase == Phase::Live && !self.pinned.replace(true) {
            place(dialog, true)?;
        }
        let audio = self.audio.status();
        self.label(dialog, PROFILE, profile(status))?;
        self.label(dialog, DIAGNOSTICS, diagnostics(status))?;
        self.label(dialog, AUDIO, audio_status(status, &audio))?;
        self.label(dialog, COUNTERS, counters(&audio))?;
        self.label(dialog, TARGET, target(self.role, status))?;
        if self.role == Role::Laptop {
            self.label(dialog, VOLUME, volume(&audio))?;
            self.label(dialog, TIMING, timing(&audio))?;
            enable(dialog, PAD, status.input)?;
        }
        self.outputs(dialog, &audio)?;
        for (cmd, ..) in buttons(self.role) {
            enable(
                dialog,
                cmd as i32,
                allowed(cmd, self.role, status, &audio, self.choice.get()),
            )?;
        }
        // SAFETY: Repaint only the live pad, which owns its background.
        if unsafe { InvalidateRect(pad, std::ptr::null(), 0) } == 0 {
            return Err("Cannot refresh test target");
        }
        Ok(())
    }
}

fn close(dialog: HWND, owner: &Panel) -> Result {
    // EndDialog can synchronously hide children and close the drop-down.
    // Ignore the resulting notifications until WM_DESTROY.
    owner.closing.set(true);
    owner.stop();
    // SAFETY: End this modal dialog only, on its owning thread.
    if unsafe { EndDialog(dialog, 1) } == 0 {
        return Err("Cannot close session controls");
    }
    Ok(())
}

fn dispatch(dialog: HWND, msg: u32, w: WPARAM, l: LPARAM) -> Result<isize> {
    let owner = panel()?;
    if owner.closing.get() && msg != WM_DESTROY {
        return Ok(0);
    }
    match msg {
        WM_INITDIALOG => {
            place(dialog, false)?;
            pad::install(dialog)?;
            // SAFETY: Timer is owned by the current dialog and removed
            // during destruction. No foreign timer callback is registered.
            if unsafe { SetTimer(dialog, TIMER, 50, None) } == 0 {
                return Err("Cannot start status timer");
            }
            owner.refresh(dialog)?;
            return Ok(1);
        }
        WM_TIMER if w == TIMER => owner.refresh(dialog)?,
        WM_DISPLAYCHANGE | WM_SETTINGCHANGE => place(dialog, owner.pinned.get())?,
        WM_CLOSE => {
            close(dialog, &owner)?;
            return Ok(1);
        }
        WM_COMMAND => {
            let id = (w & 0xffff) as i32;
            let code = (w >> 16) as u32;
            if id == IDCANCEL && code == BN_CLICKED {
                close(dialog, &owner)?;
                return Ok(1);
            }
            owner.handle.pad_event(PadEvent::Blur);
            if !active(dialog) {
                return Ok(0);
            }
            if id == OUTPUTS
                && matches!(code, CBN_SELCHANGE | CBN_CLOSEUP)
                && l == child(dialog, id)?
            {
                owner.choose(dialog, &owner.audio.status())?;
            } else if code == BN_CLICKED
                && let Some((cmd, ..)) = buttons(owner.role).find(|(cmd, ..)| *cmd as i32 == id)
            {
                // SAFETY: Match the actual child. Never dereference a
                // message-supplied pointer or trust a command ID alone.
                if l == child(dialog, id)? && unsafe { IsWindowEnabled(l) } != 0 {
                    owner.command(dialog, cmd)?;
                }
            } else {
                return Ok(0);
            }
            owner.refresh(dialog)?;
            return Ok(1);
        }
        WM_ACTIVATE if w as u16 == WA_INACTIVE as u16 => {
            owner.handle.pad_event(PadEvent::Blur);
        }
        WM_SHOWWINDOW | WM_ACTIVATEAPP if w == 0 => {
            owner.handle.pad_event(PadEvent::Blur);
        }
        WM_CANCELMODE | WM_ENTERMENULOOP | WM_ENTERSIZEMOVE | WM_NCLBUTTONDOWN | WM_LBUTTONDOWN => {
            owner.handle.pad_event(PadEvent::Blur);
        }
        WM_DESTROY => {
            owner.closing.set(true);
            owner.stop();
            // SAFETY: Cancel just our dialog's refresh timer.
            unsafe {
                KillTimer(dialog, TIMER);
            }
        }
        _ => {}
    }
    Ok(0)
}

pub(super) fn fail_closed(dialog: HWND) {
    // SAFETY: Called only on our dialog thread during a dialog or pad
    // callback. Never unwind through Win32, even on a cleanup failure.
    if catch_unwind(|| {
        if let Ok(owner) = panel() {
            owner.closing.set(true);
            owner.stop();
        }
    })
    .is_err()
        || unsafe { EndDialog(dialog, -1) } == 0
    {
        std::process::abort();
    }
}

// SAFETY: User32 invokes this DLGPROC on the creating thread throughout
// the modal call. The Rc slot outlives destruction, including nested calls.
unsafe extern "system" fn procedure(dialog: HWND, msg: u32, w: WPARAM, l: LPARAM) -> isize {
    match catch_unwind(|| dispatch(dialog, msg, w, l)) {
        Ok(Ok(value)) => value,
        _ => {
            fail_closed(dialog);
            1
        }
    }
}

pub(crate) fn run(role: Role, handle: Handle, audio: &Audio) -> Result {
    modal(role, handle, audio, Some(procedure))
}

fn modal(role: Role, handle: Handle, audio: &Audio, callback: DLGPROC) -> Result {
    let owner = Rc::new(Panel {
        role,
        handle,
        audio: audio.clone(),
        closing: Cell::new(false),
        pinned: Cell::new(false),
        snapshot: Cell::new(None),
        choice: Cell::new(None),
        text: RefCell::default(),
    });
    let layout = template(role);
    PANEL.replace(Some(owner.clone()));
    // SAFETY: The DWORD-aligned initialized template and callback outlive
    // the modal call. User32 owns and destroys the dialog and all children
    // before returning. The borrowed executable module is never unloaded.
    let result = unsafe {
        let module = GetModuleHandleW(std::ptr::null());
        if module == 0 {
            -1
        } else {
            DialogBoxIndirectParamW(module, layout.as_ptr().cast(), 0, callback, 0)
        }
    };
    PANEL.take();
    owner.stop();
    if result == 1 {
        Ok(())
    } else {
        Err("Session controls unavailable")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use stream_io_native_session::live::gameplay::Session;

    fn exercise(dialog: HWND) {
        let owner = panel().unwrap();
        let initial = owner.handle.status();
        let mut line = [0; 128];
        // SAFETY: Real child controls, inspected synchronously during
        // initialization, before the dialog has ever been visible.
        unsafe {
            assert_eq!(IsWindowVisible(dialog), 0);
            let len = GetDlgItemTextW(dialog, AUDIO, line.as_mut_ptr(), line.len() as i32);
            assert!(
                String::from_utf16(&line[..len as usize])
                    .unwrap()
                    .starts_with("Audio off")
            );
            assert_ne!(IsWindowEnabled(child(dialog, IDCANCEL).unwrap()), 0);
            for id in [PAD, OUTPUTS] {
                assert_eq!(IsWindowEnabled(child(dialog, id).unwrap()), 0);
            }
            for (cmd, ..) in buttons(owner.role) {
                let item = child(dialog, cmd as i32).unwrap();
                assert_eq!(IsWindowEnabled(item), 0);
                // Call the Rust handler directly. No simulated input,
                // network connection, endpoint enumeration or grants.
                dispatch(dialog, WM_COMMAND, cmd as usize, item).unwrap();
            }
            let mut audio = owner.audio.status();
            audio.state = AudioState::Choosing;
            audio.snapshot = 1;
            audio.devices = vec!["Synthetic & output".into(), "".into()];
            owner.outputs(dialog, &audio).unwrap();
            let list = child(dialog, OUTPUTS).unwrap();
            assert_eq!(SendMessageW(list, CB_GETCOUNT, 0, 0), 2);
            assert_eq!(SendMessageW(list, CB_GETCURSEL, 0, 0), -1);
            assert_eq!(
                preview(dialog, &audio.devices[0]).unwrap().as_ref(),
                audio.devices.first()
            );
        }
        dispatch(dialog, WM_TIMER, TIMER, 0).unwrap();
        assert_eq!(owner.handle.status(), initial);
        assert_eq!(owner.audio.status().state, AudioState::Off);
        dispatch(dialog, WM_CLOSE, 0, 0).unwrap();
    }

    // SAFETY: Delegate all lifecycle messages to the production callback.
    // End the dialog during initialization, including on assertion failure.
    unsafe extern "system" fn probe(dialog: HWND, msg: u32, w: WPARAM, l: LPARAM) -> isize {
        // SAFETY: Unmodified arguments received from User32 on this thread.
        let result = unsafe { procedure(dialog, msg, w, l) };
        if msg == WM_INITDIALOG {
            if catch_unwind(|| exercise(dialog)).is_err() {
                fail_closed(dialog);
            }
            return 0;
        }
        result
    }

    #[test]
    fn hidden_controls_start_off_and_stop_the_session_on_close() {
        for role in [Role::Host, Role::Laptop] {
            let (_session, handle) = Session::new(role);
            let audio = Audio::new(role, handle.clone());
            assert_eq!(template(role)[0] & WS_VISIBLE, 0);
            modal(role, handle.clone(), &audio, Some(probe)).unwrap();
            assert_eq!(handle.status().phase, Phase::Ended);
            assert!(panel().is_err());
        }
    }
}
