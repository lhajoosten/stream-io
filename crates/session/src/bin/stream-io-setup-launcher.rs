//! Console entry point for the shared setup supervisor.
use std::{
    io::{self, Write},
    process::ExitCode,
    sync::atomic::{AtomicBool, Ordering},
};
use stream_io_native_session::launcher::Trial;

static CANCEL: AtomicBool = AtomicBool::new(false);

#[cfg(windows)]
fn install_handler() -> bool {
    use windows_sys::Win32::System::Console::{
        CTRL_BREAK_EVENT, CTRL_C_EVENT, SetConsoleCtrlHandler,
    };

    extern "system" fn interrupt(event: u32) -> i32 {
        if matches!(event, CTRL_C_EVENT | CTRL_BREAK_EVENT) {
            CANCEL.store(true, Ordering::Relaxed);
            return 1;
        }
        0
    }

    // SAFETY: the handler and flag live until process exit. The system ABI
    // callback only does a non-panicking atomic store from the console thread.
    unsafe { SetConsoleCtrlHandler(Some(interrupt), 1) != 0 }
}

fn main() -> ExitCode {
    if !cfg!(all(windows, not(feature = "loopback-fixture"))) {
        eprintln!("Use the setup-test build only on the approved Windows laptop.");
        return ExitCode::from(2);
    }
    let Some(trial) = Trial::from_owner_args() else {
        eprintln!(
            "Check --laptop, --decoder, --fixture-dir, --adapter-index and optional --windowed. Use absolute local paths."
        );
        return ExitCode::from(2);
    };
    #[cfg(windows)]
    if !install_handler() {
        eprintln!("Cannot monitor console cancellation. Stop here.");
        return ExitCode::FAILURE;
    }
    let report = trial.run(|| CANCEL.load(Ordering::Relaxed));
    if io::stdout().write_all(report.text().as_bytes()).is_err() {
        return ExitCode::FAILURE;
    }
    ExitCode::from(report.reason.code())
}
