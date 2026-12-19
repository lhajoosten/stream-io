//! Native host dialog. User32 owns keyboard navigation, layout in
//! dialog units and the message pump. Only the UI thread touches the HWND.
#[path = "window/displays.rs"]
mod displays;

use std::{cell::RefCell, panic::catch_unwind, ptr, time::Duration};
use stream_io_native_session::{
    LaptopPairing, ListenerExpired, Result, desktop,
    host::{HostSession, Outcome, Phase, Status},
};
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, WPARAM},
    System::{
        Console::{FreeConsole, GetConsoleProcessList},
        LibraryLoader::GetModuleHandleW,
    },
    UI::WindowsAndMessaging::*,
};

// User32 function gated behind the separate KeyboardAndMouse feature.
#[link(name = "user32")]
unsafe extern "system" {
    fn EnableWindow(hwnd: HWND, enable: i32) -> i32;
}

const WAIT: i32 = 100;
const STATUS: i32 = 101;
const PAIR: i32 = 102;
const SCREEN: i32 = 103;
const APPROVE: i32 = 104;
const SELECTION: i32 = 105;
const RECHECK: i32 = 106;
const NAME: i32 = 107;
const SHARING: i32 = 108;
const AUDIO: i32 = 109;
const INPUT: i32 = 110;
const TICK: usize = 1;
const MONITORS: usize = 2;

// Standard DLGTEMPLATE followed by DWORD-aligned DLGITEMTEMPLATEs. Keeping
// this small template here avoids a resource compiler and new build tools.
#[repr(align(4))]
struct Template([u16; 768]);

fn template() -> Template {
    let mut words = Vec::new();
    let style = WS_POPUP
        | WS_CAPTION
        | WS_SYSMENU
        | WS_MINIMIZEBOX
        | (DS_SETFONT | DS_MODALFRAME | DS_CENTER) as u32;
    // style, extended style, item count, x/y/cx/cy, no menu, default class
    words.extend([
        style as u16,
        (style >> 16) as u16,
        0,
        0,
        14,
        0,
        0,
        324,
        222,
        0,
        0,
    ]);
    words.extend("Stream I/O — Gaming PC".encode_utf16());
    words.extend([0, 10]);
    words.extend("Segoe UI".encode_utf16().chain([0]));
    let button = WS_TABSTOP;
    let mut item = |class: u16, id: i32, flags: u32, bounds: [u16; 4], text: &str| {
        if words.len() % 2 != 0 {
            words.push(0);
        }
        let style = WS_CHILD | WS_VISIBLE | flags;
        words.extend([style as u16, (style >> 16) as u16, 0, 0]);
        words.extend(bounds);
        words.extend([id as u16, 0xffff, class]);
        words.extend(text.encode_utf16().chain([0, 0])); // terminator, no creation data
    };
    // 0x82 = STATIC, 0x80 = BUTTON. Close gets initial focus and Enter.
    item(0x82, STATUS, 0, [12, 9, 300, 33], "");
    item(0x82, PAIR, 0, [12, 44, 300, 30], "");
    item(0x82, SHARING, 0, [12, 102, 110, 14], "Screen sharing: Off");
    item(0x82, AUDIO, 0, [126, 102, 72, 14], "Audio: Off");
    item(0x82, INPUT, 0, [202, 102, 110, 14], "Remote input: Off");
    item(
        0x80,
        IDCANCEL,
        button | BS_DEFPUSHBUTTON as u32,
        [240, 190, 72, 21],
        "&Close",
    );
    item(0x80, WAIT, button, [119, 190, 113, 21], "&Wait for laptop");
    item(0x80, RECHECK, button, [12, 190, 99, 21], "&Recheck");
    // 0x81 = EDIT. The nickname lives only in this window.
    item(0x82, -1, 0, [12, 78, 123, 14], "Laptop &name (this window)");
    item(
        0x81,
        NAME,
        WS_TABSTOP | WS_BORDER | ES_AUTOHSCROLL as u32,
        [137, 75, 175, 18],
        "",
    );
    // 0x85 = COMBOBOX. Non-editable. No automatic first choice.
    item(0x82, -1, 0, [12, 120, 300, 13], "&Display on this PC");
    item(
        0x85,
        SCREEN,
        WS_TABSTOP | WS_VSCROLL | CBS_DROPDOWNLIST as u32,
        [12, 136, 189, 98],
        "",
    );
    item(
        0x80,
        APPROVE,
        button,
        [208, 134, 104, 21],
        "&Approve display",
    );
    item(0x82, SELECTION, 0, [12, 160, 300, 26], "");
    let mut template = Template([0; 768]);
    template.0[..words.len()].copy_from_slice(&words);
    template
}

fn message(status: Status) -> &'static str {
    match status {
        Status::Running(phase) => running_message(phase),
        Status::Finished(outcome) => finished_message(outcome),
        Status::Idle => {
            "Idle. No connection requested.\r\nWait up to 60 seconds for one connection from the approved laptop."
        }
    }
}

fn running_message(phase: Phase) -> &'static str {
    match phase {
        Phase::Preparing => "Checking local approval…",
        Phase::Waiting => {
            "Waiting for the approved laptop…\r\nChoose Connect to paired gaming PC on the laptop."
        }
        Phase::Authenticating => "Authenticating the laptop…",
        Phase::Connected => {
            "Laptop connected via TLS 1.3. No sharing.\r\nThe laptop disconnects after two minutes. Stop here to interrupt the connection."
        }
        Phase::Stopping => "Stopping…\r\nKeep this window open until cleanup finishes.",
    }
}

fn finished_message(outcome: Outcome) -> &'static str {
    match outcome {
        Outcome::Unavailable => {
            "Cannot listen.\r\nCheck pairing, profile access and port availability before trying again."
        }
        Outcome::Expired => {
            "Wait expired. No connection.\r\nChoose Wait again for another 60 seconds."
        }
        Outcome::Rejected => {
            "Authentication or session approval failed.\r\nCheck pairing on both devices."
        }
        Outcome::Interrupted => {
            "Connection interrupted.\r\nCheck pairing and the private network before trying again."
        }
        Outcome::Stopped => {
            "Stopped on this PC.\r\nAn interrupted connection may appear as failed on the laptop."
        }
        Outcome::Disconnected => "Disconnected.\r\nThe session ended normally.",
        Outcome::CleanupFailed => {
            "Cleanup unconfirmed. Waiting again is blocked.\r\nClose this window and check the host before trying again."
        }
    }
}

fn pairing_message(
    status: LaptopPairing,
    explicit: bool,
    verified: bool,
    changed: bool,
) -> &'static str {
    match status {
        LaptopPairing::Missing => {
            "No laptop paired. Open First Run on both devices. Pair with a code, then Recheck."
        }
        LaptopPairing::Revoked => {
            "Revoked here. Open First Run on both devices to pair with a new code, then Recheck."
        }
        LaptopPairing::Unreadable => {
            "Pairing busy or incomplete. Keep both apps offline and check Stream I/O Pair here."
        }
        LaptopPairing::Approved if !explicit => {
            "Paired here. Use Recheck to verify local credentials. Laptop availability unknown."
        }
        LaptopPairing::Approved if verified && changed => {
            "Pairing updated. Review the laptop and any display choice before choosing Wait."
        }
        LaptopPairing::Approved if verified => {
            "Paired here. Local approval verified. Check the laptop’s approval before choosing Wait."
        }
        LaptopPairing::Approved => {
            "Approval saved but could not be verified. Check the local profile and choose Recheck."
        }
    }
}

#[derive(Default)]
struct Window {
    session: HostSession,
    shown: Option<Status>,
    pairing: Option<desktop::HostPairing>,
    displays: displays::Selection,
}

impl Window {
    fn set_text(hwnd: HWND, control: i32, text: &str) -> Result<()> {
        let text: Vec<_> = text.encode_utf16().chain([0]).collect();
        // SAFETY: this live dialog and its controls belong to the calling
        // UI thread. The terminated buffer is read synchronously.
        if unsafe { SetDlgItemTextW(hwnd, control, text.as_ptr()) } == 0 {
            return Err("cannot display local status".into());
        }
        Ok(())
    }

    fn refresh_list(
        &mut self,
        hwnd: HWND,
        monitors: Vec<displays::Monitor>,
        invalidate: bool,
    ) -> Result<bool> {
        if !self.displays.refresh(monitors, invalidate) {
            return Ok(false);
        }
        // SAFETY: synchronous calls on the dialog thread. The non-owner-drawn
        // drop-down copies each NUL-terminated UTF-16 label during CB_ADDSTRING.
        unsafe {
            SendDlgItemMessageW(hwnd, SCREEN, CB_RESETCONTENT, 0, 0);
            for (index, display) in self.displays.monitors().iter().enumerate() {
                let text: Vec<_> = display.label.encode_utf16().chain([0]).collect();
                if SendDlgItemMessageW(hwnd, SCREEN, CB_ADDSTRING, 0, text.as_ptr() as isize)
                    != index as isize
                {
                    return Err("cannot display monitor".into());
                }
            }
        }
        let status = if self.can_select() {
            self.displays.status()
        } else {
            "Display changed. Approval cleared. Choose again after the test."
        };
        Self::set_text(hwnd, SELECTION, status)?;
        Ok(true)
    }

    // Never call while a worker is alive. An extra policy read can contend
    // with its fail-closed authorization checks. Hotplug polls only User32.
    fn refresh(&mut self, hwnd: HWND, explicit: bool) -> Result<bool> {
        let pairing = desktop::HostPairing::read();
        let changed = self.pairing.as_ref() != Some(&pairing);
        let verified = explicit && desktop::directory().is_ok_and(|dir| pairing.checked_here(&dir));
        let text = pairing_message(pairing.status(), explicit, verified, changed);
        Self::set_text(hwnd, PAIR, text)?;
        let editable = pairing.status() == LaptopPairing::Approved && (!explicit || verified);
        Self::review_name(hwnd, editable, changed)?;
        self.pairing = editable.then_some(pairing);
        let reset = self.refresh_list(
            hwnd,
            displays::enumerate(),
            changed || (explicit && !verified),
        )?;
        Ok(verified && !reset)
    }

    fn review_name(hwnd: HWND, editable: bool, changed: bool) -> Result<()> {
        if changed || !editable {
            Self::set_text(hwnd, NAME, if editable { "Laptop" } else { "" })?;
        }
        // SAFETY: this live edit control belongs to the calling UI thread.
        unsafe { EnableWindow(GetDlgItem(hwnd, NAME), editable.into()) };
        Ok(())
    }

    fn choose(&mut self, hwnd: HWND, approve: bool) -> Result<()> {
        if approve && !self.refresh(hwnd, true)? {
            return Ok(());
        }
        if !approve && self.refresh_list(hwnd, displays::enumerate(), false)? {
            return Ok(());
        }
        // SAFETY: the live non-editable combo is on this UI thread. No
        // pointer arguments. CB_ERR is outside the checked index range.
        let index = unsafe { SendDlgItemMessageW(hwnd, SCREEN, CB_GETCURSEL, 0, 0) } as usize;
        if approve {
            self.displays.approve(index);
        } else {
            self.displays.choose(index);
        }
        Self::set_text(hwnd, SELECTION, self.displays.status())
    }

    fn show(&mut self, hwnd: HWND, status: Status) -> Result<()> {
        if self.shown == Some(status) {
            return Ok(());
        }
        let action = if matches!(status, Status::Running(_)) {
            "&Stop"
        } else {
            "&Close"
        };
        Self::set_text(hwnd, STATUS, message(status))?;
        Self::set_text(hwnd, IDCANCEL, action)?;
        self.shown = Some(status);
        self.update_status_details(hwnd, status)?;
        self.update_controls(hwnd, status)?;
        Ok(())
    }

    fn update_status_details(&mut self, hwnd: HWND, status: Status) -> Result<()> {
        if matches!(
            status,
            Status::Running(Phase::Stopping) | Status::Finished(_)
        ) {
            self.refresh_list(hwnd, Vec::new(), true)?;
            Self::set_text(
                hwnd,
                PAIR,
                "Local pairing unchecked until cleanup completes.",
            )?;
            Self::set_text(hwnd, SELECTION, "Display approval cleared.")?;
        }
        if matches!(status, Status::Running(Phase::Preparing)) {
            Self::set_text(
                hwnd,
                PAIR,
                "Paired laptop · Connection test only. Display controls are locked.",
            )?;
            Self::set_text(hwnd, SELECTION, &self.displays.locked_status())?;
        }
        Ok(())
    }

    fn update_controls(&mut self, hwnd: HWND, status: Status) -> Result<()> {
        if matches!(
            status,
            Status::Running(Phase::Preparing) | Status::Finished(_)
        ) {
            if status.can_wait() {
                Self::set_text(hwnd, WAIT, "&Wait again")?;
                if !cfg!(test) {
                    self.refresh(hwnd, true)?;
                    Self::set_text(hwnd, SELECTION, self.displays.status())?;
                }
            }
            // SAFETY: live controls on the owning thread, synchronous
            // message with a borrowed button handle and no pointer payload.
            unsafe {
                SendMessageW(hwnd, WM_NEXTDLGCTL, GetDlgItem(hwnd, IDCANCEL) as usize, 1);
                ShowWindow(
                    GetDlgItem(hwnd, WAIT),
                    if status.can_wait() { SW_SHOW } else { SW_HIDE },
                );
                for id in [SCREEN, APPROVE, RECHECK] {
                    EnableWindow(GetDlgItem(hwnd, id), status.can_wait().into());
                }
                if !status.can_wait() {
                    EnableWindow(GetDlgItem(hwnd, NAME), 0);
                }
            }
        }
        Ok(())
    }

    fn handle(&mut self, hwnd: HWND, msg: u32, w: WPARAM) -> Result<isize> {
        match msg {
            WM_INITDIALOG => self.initialize(hwnd)?,
            WM_TIMER => return self.timer(hwnd, w),
            WM_DISPLAYCHANGE | WM_DEVICECHANGE if self.should_monitor(msg, w) => {
                self.refresh_list(hwnd, displays::enumerate(), msg == WM_DISPLAYCHANGE)?;
            }
            WM_COMMAND => return self.command(hwnd, w),
            WM_CLOSE => self.cancel(hwnd)?,
            WM_DESTROY => {
                // SAFETY: release timers on abnormal dialog teardown too.
                unsafe {
                    KillTimer(hwnd, TICK);
                    KillTimer(hwnd, MONITORS);
                }
                return Ok(0);
            }
            _ => return Ok(0),
        }
        Ok(1)
    }

    fn timer(&mut self, hwnd: HWND, id: WPARAM) -> Result<isize> {
        if id == TICK && matches!(self.shown, Some(Status::Running(_))) {
            self.poll_session(hwnd)?;
        } else if self.should_monitor(WM_TIMER, id) {
            self.refresh_list(hwnd, displays::enumerate(), false)?;
        } else {
            return Ok(0);
        }
        Ok(1)
    }

    fn poll_session(&mut self, hwnd: HWND) -> Result<()> {
        let status = self.session.poll();
        self.show(hwnd, status)?;
        if matches!(status, Status::Finished(_)) {
            // SAFETY: this UI thread owns both hwnd and its timer.
            unsafe { KillTimer(hwnd, TICK) };
        }
        Ok(())
    }

    fn initialize(&mut self, hwnd: HWND) -> Result<()> {
        self.show(hwnd, Status::Idle)?;
        // SAFETY: EM_LIMITTEXT on the UI thread's edit control. Allow one
        // extra UTF-16 unit to detect overlong input.
        unsafe { SendDlgItemMessageW(hwnd, NAME, 0x00c5, 25, 0) };
        if !cfg!(test) {
            self.refresh(hwnd, false)?;
            // SAFETY: timer belongs to the live UI dialog. No callback.
            if unsafe { SetTimer(hwnd, MONITORS, 2000, None) } == 0 {
                return Err("cannot monitor display changes".into());
            }
        }
        Ok(())
    }

    fn should_monitor(&self, msg: u32, w: WPARAM) -> bool {
        (msg != WM_TIMER || w == MONITORS)
            && !cfg!(test)
            && !matches!(
                self.shown,
                Some(Status::Running(Phase::Stopping) | Status::Finished(Outcome::CleanupFailed))
            )
    }

    fn command(&mut self, hwnd: HWND, id: WPARAM) -> Result<isize> {
        if id == IDCANCEL as usize {
            self.cancel(hwnd)?;
        } else if self.can_select() {
            if id == RECHECK as usize {
                self.refresh(hwnd, true)?;
            } else if id == (SCREEN as usize | ((CBN_SELCHANGE as usize) << 16)) {
                self.choose(hwnd, false)?;
            } else if id == APPROVE as usize {
                self.choose(hwnd, true)?;
            } else if id == WAIT as usize {
                self.start_wait(hwnd)?;
            } else {
                return Ok(0);
            }
        } else {
            return Ok(0);
        }
        Ok(1)
    }

    fn start_wait(&mut self, hwnd: HWND) -> Result<()> {
        if !self.refresh(hwnd, true)? {
            return Ok(());
        }
        if !valid_name(hwnd) {
            Self::set_text(
                hwnd,
                PAIR,
                "Use 1–24 characters with a letter or number. A–Z, a–z, digits, spaces and hyphens only.",
            )?;
            return Ok(());
        }
        // SAFETY: User32 posts WM_TIMER to this live dialog, with no
        // callback or pointers. The timer belongs to the window.
        match desktop::directory() {
            Ok(dir) if unsafe { SetTimer(hwnd, TICK, 50, None) } != 0 => {
                self.show(hwnd, Status::Running(Phase::Preparing))?;
                let reviewed = self.pairing.as_ref().ok_or("missing pairing")?;
                self.session.wait(dir, Duration::from_secs(60), reviewed);
            }
            _ => self.show(hwnd, Status::Finished(Outcome::Unavailable))?,
        }
        Ok(())
    }

    fn can_select(&self) -> bool {
        self.shown.is_some_and(Status::can_wait)
    }

    fn cancel(&mut self, hwnd: HWND) -> Result<()> {
        match self.shown {
            Some(Status::Running(_)) => {
                self.session.stop();
                self.show(hwnd, Status::Running(Phase::Stopping))?;
            }
            _ => {
                // SAFETY: on the dialog thread. EndDialog returns control to
                // run() only after this callback returns.
                unsafe { EndDialog(hwnd, 1) };
            }
        }
        Ok(())
    }
}

fn valid_name(hwnd: HWND) -> bool {
    let mut text = [0; 26];
    // SAFETY: this thread owns the live edit control. Capacity includes
    // the NUL terminator and the buffer is used only during the call.
    let n = unsafe { GetDlgItemTextW(hwnd, NAME, text.as_mut_ptr(), text.len() as i32) };
    String::from_utf16(&text[..n as usize])
        .is_ok_and(|name| stream_io_native_session::host::valid_nickname(&name))
}

thread_local! {
    static WINDOW: RefCell<Window> = RefCell::default();
}

unsafe extern "system" fn dialog(hwnd: HWND, msg: u32, w: WPARAM, _: LPARAM) -> isize {
    let result = catch_unwind(|| {
        WINDOW.with(|window| match window.try_borrow_mut() {
            Ok(mut window) => window.handle(hwnd, msg, w),
            // Synchronous control updates may reenter the dialog procedure.
            Err(_) => Ok(0),
        })
    });
    match result {
        Ok(Ok(handled)) => handled,
        _ => {
            // SAFETY: fail closed on this UI thread. No unwind crosses the
            // Win32 ABI. run() drops the session even on abnormal return.
            unsafe { EndDialog(hwnd, -1) };
            1
        }
    }
}

pub(super) fn run() -> Result<()> {
    let template = template();
    let mut pid = 0;
    // SAFETY: a single writable PID slot. Detach only a standalone console
    // created for this invocation. Explicit CLI modes never reach this path.
    unsafe {
        if GetConsoleProcessList(&mut pid, 1) == 1 {
            FreeConsole();
        }
    }
    // SAFETY: current module handle is borrowed, null owner. The standard
    // DWORD-aligned Unicode template remains live for the modal call. User32
    // invokes dialog synchronously on this thread without a Rust data pointer.
    let result = unsafe {
        DialogBoxIndirectParamW(
            GetModuleHandleW(ptr::null()),
            template.0.as_ptr().cast(),
            0,
            Some(dialog),
            0,
        )
    };
    let window = WINDOW.take();
    if result != 1 {
        return Err("host window failed".into());
    }
    match window.shown {
        Some(Status::Idle | Status::Finished(Outcome::Disconnected | Outcome::Stopped)) => Ok(()),
        Some(Status::Finished(Outcome::Expired)) => Err(Box::new(ListenerExpired)),
        _ => Err("host session failed".into()),
    }
}

#[test]
fn hidden_dialog_keeps_stop_available_until_cleanup() {
    // No dispatch of Wait, profile access or connection. Use a hidden
    // modeless instance of the production template and the real User32
    // controls. Supply simulated worker phases on this UI thread.
    let template = template();
    // SAFETY: same template and synchronous dialog procedure as run().
    // No WS_VISIBLE on the dialog. Destroy it on this thread before returning.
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
    let read = |id| {
        let mut text = [0; 256];
        // SAFETY: hwnd is live, with room for this many UTF-16 code units.
        let len = unsafe { GetDlgItemTextW(hwnd, id, text.as_mut_ptr(), text.len() as i32) };
        String::from_utf16(&text[..len as usize]).unwrap()
    };
    let show = |status| WINDOW.with_borrow_mut(|window| window.show(hwnd, status).unwrap());
    assert_eq!(read(STATUS), message(Status::Idle));
    assert_eq!(read(WAIT), "&Wait for laptop");
    assert_eq!(read(IDCANCEL), "&Close");
    assert_eq!(read(RECHECK), "&Recheck");
    assert_eq!(read(APPROVE), "&Approve display");
    Window::review_name(hwnd, true, true).unwrap();
    assert_eq!(read(NAME), "Laptop");
    for invalid in [
        "",
        "----",
        " Games",
        "bad&name",
        "1234567890123456789012345",
    ] {
        Window::set_text(hwnd, NAME, invalid).unwrap();
        assert!(!valid_name(hwnd));
    }
    Window::set_text(hwnd, NAME, "Travel Laptop").unwrap();
    assert!(valid_name(hwnd));
    Window::review_name(hwnd, true, false).unwrap();
    assert_eq!(read(NAME), "Travel Laptop");
    WINDOW.with_borrow_mut(|window| {
        assert!(window.can_select());
        window
            .refresh_list(hwnd, displays::tests::screens(&["a", "b"]), false)
            .unwrap();
        // SAFETY: synchronous, pointer-free queries on the live combo box.
        unsafe {
            assert_eq!(SendDlgItemMessageW(hwnd, SCREEN, CB_GETCOUNT, 0, 0), 2);
            assert_eq!(SendDlgItemMessageW(hwnd, SCREEN, CB_GETCURSEL, 0, 0), -1);
            assert_eq!(SendDlgItemMessageW(hwnd, SCREEN, CB_SETCURSEL, 1, 0), 1);
        }
        window.displays.choose(1);
        window.displays.approve(1);
        window
            .refresh_list(hwnd, displays::tests::screens(&["a", "new"]), false)
            .unwrap();
        assert!(read(SELECTION).contains("cleared"));
        // SAFETY: same dialog and combo box remain live.
        assert_eq!(
            unsafe { SendDlgItemMessageW(hwnd, SCREEN, CB_GETCURSEL, 0, 0) },
            -1
        );
        window.displays.choose(0);
        window.displays.approve(0);
    });
    for phase in [
        Phase::Preparing,
        Phase::Waiting,
        Phase::Authenticating,
        Phase::Connected,
    ] {
        show(Status::Running(phase));
        assert_eq!(read(STATUS), message(Status::Running(phase)));
        assert_eq!(read(IDCANCEL), "&Stop");
        assert_eq!(read(NAME), "Travel Laptop");
        assert!(read(SELECTION).contains("Display 0"));
        assert_eq!(read(SHARING), "Screen sharing: Off");
        assert_eq!(read(AUDIO), "Audio: Off");
        assert_eq!(read(INPUT), "Remote input: Off");
        assert!(!WINDOW.with_borrow(|window| window.can_select()));
    }
    // SAFETY: synchronous, pointer-free command to the same live dialog.
    unsafe { SendMessageW(hwnd, WM_COMMAND, IDCANCEL as usize, 0) };
    assert_eq!(read(STATUS), message(Status::Running(Phase::Stopping)));
    show(Status::Finished(Outcome::Stopped));
    assert_eq!(read(IDCANCEL), "&Close");
    assert_eq!(read(WAIT), "&Wait again");
    assert!(WINDOW.with_borrow(|window| window.can_select()));
    Window::review_name(hwnd, true, true).unwrap();
    assert_eq!(read(NAME), "Laptop");
    Window::review_name(hwnd, false, false).unwrap();
    assert_eq!(read(NAME), "");
    show(Status::Running(Phase::Preparing));
    assert_eq!(read(IDCANCEL), "&Stop");
    assert!(read(SELECTION).contains("No display approved"));
    show(Status::Finished(Outcome::CleanupFailed));
    assert!(!WINDOW.with_borrow(|window| window.can_select()));
    assert_eq!(read(IDCANCEL), "&Close");
    // SAFETY: unique modeless dialog, destroyed on its creating thread.
    assert_ne!(unsafe { DestroyWindow(hwnd) }, 0);
    WINDOW.take();
}
