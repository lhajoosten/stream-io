//! Exercise the real dialog and child handles during WM_INITDIALOG. EndDialog
//! runs before returning to User32 so there is no visible or interactive phase.
use super::*;
use std::cell::Cell;

thread_local! {
    static DESTROYED: Cell<bool> = const { Cell::new(false) };
}

fn status(dialog: HWND) -> String {
    let mut buffer = [0; 512];
    // SAFETY: Called synchronously during initialization on the owning
    // thread. Only read this fixture's own static status control.
    let len = unsafe {
        assert!(!IsWindowVisible(dialog).as_bool());
        GetDlgItemTextW(dialog, i32::from(STATUS), &mut buffer)
    };
    String::from_utf16(&buffer[..len as usize]).unwrap()
}

fn check_off(dialog: HWND) {
    let text = status(dialog);
    assert!(text.starts_with("Control OFF"));
    assert!(text.contains("Held buttons: none"));
}

fn exercise(dialog: HWND) {
    if let Some(buttons) = PANEL.with_borrow(|p| p.as_ref().map(trial::Panel::buttons)) {
        let before = status(dialog);
        assert!(before.starts_with("Control OFF"));
        if buttons == trial::LAPTOP {
            pad::check_initial_state(dialog);
        }
        // Test a hidden dialog's real Start sender without opening a socket.
        // SAFETY: This child lives for the duration of the callback.
        let id = buttons[0].0;
        let child = unsafe { GetDlgItem(Some(dialog), i32::from(id)) }.unwrap();
        handle(dialog, WM_ACTIVATE, WPARAM(WA_ACTIVE as usize), LPARAM(0)).unwrap();
        handle(
            dialog,
            WM_COMMAND,
            WPARAM(usize::from(id)),
            LPARAM(child.0 as isize),
        )
        .unwrap();
        handle(dialog, WM_TIMER, WPARAM(REFRESH), LPARAM(0)).unwrap();
        assert_eq!(status(dialog), before);
        handle(dialog, WM_CLOSE, WPARAM(0), LPARAM(0)).unwrap();
        return;
    }
    check_off(dialog);
    for &(id, _, _) in BUTTONS {
        // SAFETY: All controls are children of this live dialog.
        unsafe { GetDlgItem(Some(dialog), i32::from(id)) }.unwrap();
    }
    // Call the Rust handler directly. No messages are posted or sent to
    // simulate input. The foreground check stays intact for button commands.
    let notify = |msg, value| handle(dialog, msg, WPARAM(value as usize), LPARAM(0)).unwrap();
    let apply = |command| update(dialog, Some(command)).unwrap();
    apply(StartSession);
    check_off(dialog);
    let hold = || {
        notify(WM_ACTIVATE, WA_ACTIVE);
        check_off(dialog);
        apply(Approve);
        apply(Simulate(A(true)));
        apply(Simulate(B(true)));
        let text = status(dialog);
        assert!(text.starts_with("Control ON"));
        assert!(text.contains("Held buttons: A and B"));
    };

    hold();
    apply(Simulate(Right));
    assert!(status(dialog).contains("Position 1"));
    apply(Simulate(A(false)));
    assert!(status(dialog).contains("Held buttons: B"));
    notify(WM_COMMAND, IDCANCEL.0 as u32);
    check_off(dialog);

    hold();
    notify(WM_ACTIVATE, WA_INACTIVE);
    check_off(dialog);
    apply(Approve);
    check_off(dialog);

    hold();
    notify(WM_SIZE, SIZE_MINIMIZED);
    check_off(dialog);

    for msg in [
        WM_CANCELMODE,
        WM_ENTERMENULOOP,
        WM_ENTERSIZEMOVE,
        WM_SHOWWINDOW,
        WM_ACTIVATEAPP,
    ] {
        hold();
        notify(msg, 0);
        check_off(dialog);
    }

    hold();
    // An actual child handle still cannot authorize a nonforeground dialog.
    let &(id, _, _) = BUTTONS.iter().find(|b| b.2 == Approve).unwrap();
    // SAFETY: This child lives for the duration of the callback.
    let child = unsafe { GetDlgItem(Some(dialog), i32::from(id)) }.unwrap();
    handle(
        dialog,
        WM_COMMAND,
        WPARAM(usize::from(id)),
        LPARAM(child.0 as isize),
    )
    .unwrap();
    check_off(dialog);

    hold();
    assert_eq!(notify(WM_CLOSE, 0), 1);
}

// SAFETY: User32 invokes this DLGPROC on the creating thread. Delegate the
// native lifecycle to the production callback. Contain any test panic before
// crossing the ABI and terminate the modal call even on assertion failure.
unsafe extern "system" fn probe(dialog: HWND, msg: u32, w: WPARAM, l: LPARAM) -> isize {
    let result = catch_unwind(|| {
        // SAFETY: Forward the unmodified native callback arguments.
        let handled = unsafe { dialog_proc(dialog, msg, w, l) };
        match msg {
            WM_INITDIALOG => {
                exercise(dialog);
                return 0; // No automatic focus assignment.
            }
            WM_DESTROY => DESTROYED.set(true),
            _ => {}
        }
        handled
    });
    result.unwrap_or_else(|_| {
        // SAFETY: Close our own modal dialog before it can be displayed.
        if unsafe { EndDialog(dialog, -1) }.is_err() {
            std::process::abort();
        }
        0
    })
}

#[test]
fn hidden_dialog_renders_releases_closes_and_is_destroyed() {
    run_probe(None);
    let text = MODEL.with_borrow(Fixture::status);
    assert!(text.starts_with("Control OFF"));
    assert!(text.contains("Held buttons: none"));
}

#[test]
fn hidden_trial_dialogs_require_visible_owner_action() {
    for role in [Role::Host, Role::Laptop] {
        PANEL.replace(Some(trial::Panel::new(role, Default::default())));
        run_probe(Some(role));
        PANEL.take();
        LAST.take();
    }
}

fn run_probe(role: Option<Role>) {
    DESTROYED.set(false);
    let layout = template(role);
    assert_eq!(layout[0] & WS_VISIBLE.0, 0);
    // SAFETY: As in run(), the DWORD-aligned template and code outlive the
    // call. No owner or initialization data. The test callback closes the
    // dialog synchronously during initialization.
    let result = unsafe {
        let module = GetModuleHandleW(None).unwrap();
        DialogBoxIndirectParamW(
            Some(module.into()),
            layout.as_ptr().cast(),
            None,
            Some(probe),
            LPARAM(0),
        )
    };
    assert_eq!(result, 1);
    assert!(DESTROYED.get());
}
