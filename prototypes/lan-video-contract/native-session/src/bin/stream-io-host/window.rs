//! Native, single-use dialog. User32 owns keyboard navigation, layout in
//! dialog units and the message pump. Only the UI thread touches the HWND.
use std::{cell::RefCell, panic::catch_unwind, ptr, time::Duration};
use stream_io_native_session::{
    ListenerExpired, Result, desktop,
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

const WAIT: i32 = 100;
const STATUS: i32 = 101;
const TICK: usize = 1;

// Standard DLGTEMPLATE followed by DWORD-aligned DLGITEMTEMPLATEs. Keeping
// this small template here avoids a resource compiler and new build tools.
#[repr(align(4))]
struct Template([u16; 512]);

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
        4,
        0,
        0,
        278,
        115,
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
    item(0x82, STATUS, 0, [12, 12, 254, 43], "");
    item(
        0x82,
        -1,
        0,
        [12, 59, 254, 16],
        "Screen sharing, audio and input are off.",
    );
    item(
        0x80,
        IDCANCEL,
        button | BS_DEFPUSHBUTTON as u32,
        [195, 82, 71, 21],
        "&Close",
    );
    item(0x80, WAIT, button, [74, 82, 114, 21], "&Wait for laptop");
    let mut template = Template([0; 512]);
    template.0[..words.len()].copy_from_slice(&words);
    template
}

fn message(status: Status) -> &'static str {
    match status {
        Status::Idle => {
            "Idle. No connection requested.\r\nWait up to 60 seconds for one connection from the approved laptop."
        }
        Status::Running(Phase::Preparing) => "Checking local approval…",
        Status::Running(Phase::Waiting) => {
            "Waiting for the approved laptop…\r\nChoose Connect to paired gaming PC on the laptop."
        }
        Status::Running(Phase::Authenticating) => "Authenticating the laptop…",
        Status::Running(Phase::Connected) => {
            "Connected via TLS 1.3.\r\nThe laptop disconnects after two minutes. Stop here to interrupt the connection."
        }
        Status::Running(Phase::Stopping) => {
            "Stopping…\r\nKeep this window open until cleanup finishes."
        }
        Status::Finished(Outcome::Unavailable) => {
            "Cannot listen.\r\nCheck local pairing, profile access and port availability before opening a new window."
        }
        Status::Finished(Outcome::Expired) => {
            "Wait expired. No connection.\r\nOpen a new window to try again."
        }
        Status::Finished(Outcome::Rejected) => {
            "Authentication or session approval failed.\r\nCheck pairing on both devices."
        }
        Status::Finished(Outcome::Interrupted) => {
            "Connection interrupted.\r\nCheck pairing and the private network before trying again."
        }
        Status::Finished(Outcome::Stopped) => {
            "Stopped on this PC.\r\nAn interrupted connection may appear as failed on the laptop."
        }
        Status::Finished(Outcome::Disconnected) => "Disconnected.\r\nThe session ended normally.",
    }
}

#[derive(Default)]
struct Window {
    session: HostSession,
    shown: Option<Status>,
}

impl Window {
    fn show(&mut self, hwnd: HWND, status: Status) -> Result<()> {
        if self.shown == Some(status) {
            return Ok(());
        }
        let action = if matches!(status, Status::Running(_)) {
            "&Stop"
        } else {
            "&Close"
        };
        let text: Vec<_> = message(status).encode_utf16().chain([0]).collect();
        let action: Vec<_> = action.encode_utf16().chain([0]).collect();
        // SAFETY: hwnd is the live dialog supplied by User32 on this thread.
        // Control IDs come from template(). Both buffers are NUL-terminated
        // UTF-16 and remain live through these synchronous calls.
        unsafe {
            if SetDlgItemTextW(hwnd, STATUS, text.as_ptr()) == 0
                || SetDlgItemTextW(hwnd, IDCANCEL, action.as_ptr()) == 0
            {
                return Err("cannot display host status".into());
            }
            if self.shown == Some(Status::Idle) {
                SendMessageW(hwnd, WM_NEXTDLGCTL, GetDlgItem(hwnd, IDCANCEL) as usize, 1);
                ShowWindow(GetDlgItem(hwnd, WAIT), SW_HIDE);
            }
        }
        self.shown = Some(status);
        Ok(())
    }

    fn handle(&mut self, hwnd: HWND, msg: u32, w: WPARAM) -> Result<isize> {
        match (msg, w) {
            (WM_INITDIALOG, _) => {
                self.show(hwnd, Status::Idle)?;
            }
            (WM_TIMER, TICK) if matches!(self.shown, Some(Status::Running(_))) => {
                let status = self.session.poll();
                self.show(hwnd, status)?;
                if matches!(status, Status::Finished(_)) {
                    // SAFETY: this UI thread owns both hwnd and its timer.
                    unsafe { KillTimer(hwnd, TICK) };
                }
            }
            (WM_COMMAND, id) if id == WAIT as usize && self.shown == Some(Status::Idle) => {
                let dir = desktop::directory();
                // SAFETY: User32 posts WM_TIMER to this live dialog, with no
                // callback or pointers. The timer belongs to the window.
                match dir {
                    Ok(dir) if unsafe { SetTimer(hwnd, TICK, 50, None) } != 0 => {
                        self.show(hwnd, Status::Running(Phase::Preparing))?;
                        self.session.start(dir, Duration::from_secs(60));
                    }
                    _ => self.show(hwnd, Status::Finished(Outcome::Unavailable))?,
                }
            }
            (WM_DESTROY, _) => {
                // SAFETY: release a timer on abnormal dialog teardown too.
                unsafe { KillTimer(hwnd, TICK) };
                return Ok(0);
            }
            (WM_COMMAND, id) if id == IDCANCEL as usize => self.cancel(hwnd)?,
            (WM_CLOSE, _) => self.cancel(hwnd)?,
            _ => return Ok(0),
        }
        Ok(1)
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
    for phase in [Phase::Waiting, Phase::Authenticating, Phase::Connected] {
        show(Status::Running(phase));
        assert_eq!(read(STATUS), message(Status::Running(phase)));
        assert_eq!(read(IDCANCEL), "&Stop");
    }
    // SAFETY: synchronous, pointer-free command to the same live dialog.
    unsafe { SendMessageW(hwnd, WM_COMMAND, IDCANCEL as usize, 0) };
    assert_eq!(read(STATUS), message(Status::Running(Phase::Stopping)));
    show(Status::Finished(Outcome::Stopped));
    assert_eq!(read(IDCANCEL), "&Close");
    // SAFETY: unique modeless dialog, destroyed on its creating thread.
    assert_ne!(unsafe { DestroyWindow(hwnd) }, 0);
    WINDOW.take();
}
