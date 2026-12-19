//! The UI thread exclusively owns the modeless dialog. The scoped worker
//! owns the sockets. Status acknowledgments are separate from the single
//! explicit approval after the authenticated review is displayed.
use super::{Step, invitation::EXPIRED};
use crate::first_run::form;
use std::{
    cell::Cell,
    panic::catch_unwind,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{Receiver, RecvTimeoutError, SyncSender, sync_channel},
    },
    thread,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, WPARAM},
    UI::WindowsAndMessaging::*,
};

use zeroize::Zeroizing;

const FAILED: &str = "Could not finish the pairing window. Check both devices before trying again.";
const POLL: Duration = Duration::from_millis(20);

enum Update {
    Status(Zeroizing<String>, SyncSender<()>),
    Review(String),
}

pub(super) struct Controls {
    pub cancel: AtomicBool,
    approved: AtomicBool,
    deadline: Instant,
    updates: SyncSender<Update>,
}

impl Controls {
    // Acknowledge each phase before advancing. In particular a fast TCP
    // failure must not close the dialog with "Finding" still on screen.
    // Leaving drive drops the receiver and any pending acknowledgment.
    pub fn status(&self, text: String) -> Step<()> {
        let text = Zeroizing::new(text);
        if self.cancel.load(Ordering::Acquire) || Instant::now() >= self.deadline {
            return Err(EXPIRED);
        }
        let (shown, ack) = sync_channel(1);
        self.updates
            .try_send(Update::Status(text, shown))
            .map_err(|_| FAILED)?;
        while Instant::now() < self.deadline && !self.cancel.load(Ordering::Acquire) {
            match ack.recv_timeout(POLL) {
                Ok(()) => return Ok(()),
                Err(RecvTimeoutError::Disconnected) => return Err(FAILED),
                Err(RecvTimeoutError::Timeout) => continue,
            }
        }
        Err(EXPIRED)
    }

    pub fn approve(&self, review: &str) -> bool {
        if self
            .updates
            .try_send(Update::Review(review.into()))
            .is_err()
        {
            return false;
        }
        while Instant::now() < self.deadline && !self.cancel.load(Ordering::Acquire) {
            if self.approved.load(Ordering::Acquire) {
                return true;
            }
            thread::sleep(POLL);
        }
        false
    }
}

thread_local! {
    static DECISION: Cell<Option<bool>> = const { Cell::new(None) };
}

unsafe extern "system" fn dialog(hwnd: HWND, msg: u32, w: WPARAM, _: LPARAM) -> isize {
    // No Rust pointers cross the ABI. Record only on the UI thread, never
    // destroy in a callback. Closing always wins over a pending decision.
    catch_unwind(|| match (msg, w as i32) {
        (WM_INITDIALOG, _) => form::initialize(hwnd),
        (WM_COMMAND, IDOK) => 1,
        (WM_COMMAND, IDYES) => {
            if DECISION.get().is_none() {
                DECISION.set(Some(true));
            }
            1
        }
        (WM_CLOSE, _) | (WM_COMMAND, IDCANCEL) => {
            DECISION.set(Some(false));
            1
        }
        _ => 0,
    })
    .unwrap_or(0)
}

struct Window(HWND);
impl Drop for Window {
    fn drop(&mut self) {
        // SAFETY: this thread is the unique owner of the modeless dialog.
        unsafe { DestroyWindow(self.0) };
    }
}

impl Window {
    fn create(prompt: &str) -> Step<Self> {
        DECISION.set(None);
        let window = Self(form::progress(Some(dialog)).ok_or(FAILED)?);
        window.review(false);
        window.set(form::STATUS, prompt)?;
        Ok(window)
    }

    fn set(&self, control: i32, text: &str) -> Step<()> {
        let mut value = Zeroizing::new(Vec::with_capacity(text.len() + 16));
        for unit in text.encode_utf16() {
            if unit == u16::from(b'\n') {
                value.push(u16::from(b'\r'));
            }
            value.push(unit);
        }
        value.push(0);
        // SAFETY: synchronous copy of a live NUL-terminated buffer into a
        // static label owned by this thread's dialog.
        if unsafe { SetDlgItemTextW(self.0, control, value.as_ptr()) } == 0 {
            return Err(FAILED);
        }
        Ok(())
    }

    fn review(&self, visible: bool) {
        // SAFETY: local child controls of a live dialog. Keep the review text
        // focused while revealing or hiding Approve. Enter grants nothing.
        unsafe {
            let status = GetDlgItem(self.0, form::STATUS);
            SendMessageW(self.0, WM_NEXTDLGCTL, status as usize, 1);
            ShowWindow(
                GetDlgItem(self.0, IDYES),
                if visible { SW_SHOW } else { SW_HIDE },
            );
        }
    }

    fn pump(&self) -> bool {
        // SAFETY: MSG is zero-initializable. Dispatch only this live dialog
        // and its children. The caller checks the deadline between messages.
        unsafe {
            let mut msg: MSG = std::mem::zeroed();
            if PeekMessageW(&mut msg, self.0, 0, 0, PM_REMOVE) == 0 {
                thread::sleep(POLL);
            } else if msg.message == WM_QUIT {
                PostQuitMessage(msg.wParam as i32);
                return false;
            } else if IsDialogMessageW(self.0, &msg) == 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        true
    }

    fn drive(
        &self,
        controls: &Controls,
        updates: Receiver<Update>,
        mut done: impl FnMut() -> bool,
    ) -> Step<bool> {
        let mut reviewing = false;
        let mut remaining = 0;
        loop {
            let decision = DECISION.take();
            if decision == Some(false) {
                return Ok(false);
            }
            if done() {
                return Ok(true);
            }
            let Some(left) = controls.deadline.checked_duration_since(Instant::now()) else {
                return Err(EXPIRED);
            };
            let seconds = left.as_secs() + u64::from(left.subsec_nanos() > 0);
            if seconds != remaining {
                remaining = seconds;
                self.set(
                    form::COUNTDOWN,
                    &format!("Time left here   {}:{:02}", seconds / 60, seconds % 60),
                )?;
            }
            if decision == Some(true) && reviewing {
                reviewing = false;
                self.review(false);
                self.set(form::STATUS, "Approved here. Waiting for the other device.\n\nCheck the result on both devices before starting a test.")?;
                controls.approved.store(true, Ordering::Release);
            }
            self.apply_update(&updates, &mut reviewing)?;
            if !self.pump() {
                return Ok(false);
            }
        }
    }
    fn apply_update(&self, updates: &Receiver<Update>, reviewing: &mut bool) -> Step<()> {
        match updates.try_recv() {
            Ok(Update::Status(text, shown)) => {
                self.set(form::STATUS, &text)?;
                shown.try_send(()).map_err(|_| FAILED)?;
            }
            Ok(Update::Review(text)) => {
                self.set(form::STATUS, &text)?;
                *reviewing = true;
                self.review(true);
            }
            Err(_) => (),
        }
        Ok(())
    }
}

pub(super) fn run<T: Send>(
    prompt: &str,
    deadline: Instant,
    work: impl FnOnce(&Controls) -> Step<T> + Send,
) -> Step<Option<T>> {
    if Instant::now() >= deadline {
        return Err(EXPIRED);
    }
    let window = Window::create(prompt)?;
    // SAFETY: this thread owns the live modeless dialog through worker join.
    unsafe { ShowWindow(window.0, SW_SHOW) };
    // The worker waits for each status or review before sending another.
    // No queued updates can outlive drive or block the worker during join.
    let (updates, receiver) = sync_channel(1);
    let controls = Controls {
        cancel: AtomicBool::new(false),
        approved: AtomicBool::new(false),
        deadline,
        updates,
    };
    thread::scope(|scope| {
        let worker = thread::Builder::new()
            .spawn_scoped(scope, || work(&controls))
            .map_err(|_| FAILED)?;
        let result = window.drive(&controls, receiver, || worker.is_finished());
        controls.cancel.store(true, Ordering::Release);
        let outcome = worker.join().map_err(|_| FAILED)?;
        // After approval an interruption may leave one local approval saved.
        // Always surface the protocol's actual outcome in that case.
        if controls.approved.load(Ordering::Acquire) || result? {
            outcome.map(Some)
        } else {
            Ok(None)
        }
    })
}

#[test]
fn hidden_progress_never_defaults_to_approve_and_closes_without_approval() {
    for _ in 0..3 {
        let window = Window::create("Synthetic waiting state").unwrap();
        // SAFETY: only this thread's hidden modeless dialog. Pointer-free
        // default-button query and close request. Drop owns destruction.
        unsafe {
            assert_eq!(IsWindowVisible(window.0), 0);
            window.review(true);
            assert_ne!(
                SendMessageW(window.0, DM_GETDEFID, 0, 0) as u16,
                IDYES as u16
            );
            SendMessageW(window.0, WM_COMMAND, IDOK as usize, 0);
            assert_eq!(DECISION.get(), None);
            SendMessageW(window.0, WM_CLOSE, 0, 0);
            assert_eq!(DECISION.get(), Some(false));
        }
    }
}

#[test]
fn hidden_dialog_acknowledges_status_without_approval() {
    let window = Window::create("Finding").unwrap();
    let (updates, receiver) = sync_channel(1);
    let controls = Controls {
        cancel: AtomicBool::new(false),
        approved: AtomicBool::new(false),
        deadline: Instant::now() + Duration::from_secs(3),
        updates,
    };
    thread::scope(|scope| {
        let worker = scope.spawn(|| {
            controls.status("Connecting".into())?;
            controls.status("Checking".into())
        });
        assert_eq!(
            window.drive(&controls, receiver, || worker.is_finished()),
            Ok(true)
        );
        assert_eq!(worker.join().unwrap(), Ok(()));
    });
    let mut label = [0; 32];
    // SAFETY: this UI thread owns the live control and entire output buffer.
    let len = unsafe {
        GetDlgItemTextW(
            window.0,
            form::STATUS,
            label.as_mut_ptr(),
            label.len() as i32,
        )
    };
    assert_eq!(String::from_utf16_lossy(&label[..len as usize]), "Checking");
    assert!(!controls.approved.load(Ordering::Acquire));
}

#[test]
fn hidden_dialog_rejects_early_approval_and_processes_cancel() {
    let window = Window::create("Synthetic waiting state").unwrap();
    let (updates, receiver) = sync_channel(1);
    let controls = Controls {
        cancel: AtomicBool::new(false),
        approved: AtomicBool::new(false),
        deadline: Instant::now() + Duration::from_secs(3),
        updates,
    };
    // SAFETY: synchronous, pointer-free commands on this UI thread's hidden
    // dialog only. The first is too early and must not approve the review.
    unsafe { SendMessageW(window.0, WM_COMMAND, IDYES as usize, 0) };
    controls
        .updates
        .try_send(Update::Review("Synthetic review".into()))
        .unwrap();
    let mut first = true;
    let result = window.drive(&controls, receiver, || {
        if first {
            first = false;
        } else {
            // SAFETY: same owner, no pointer arguments.
            unsafe { SendMessageW(window.0, WM_COMMAND, IDCANCEL as usize, 0) };
        }
        false
    });
    assert_eq!(result, Ok(false));
    assert!(!controls.approved.load(Ordering::Acquire));
}
