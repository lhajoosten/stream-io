use std::{
    io,
    process::ExitCode,
    sync::atomic::{AtomicBool, Ordering},
};
use stream_io_native_session::{
    Role,
    live::{Failure, Request, Stage},
};

#[path = "stream-io-live-test/diagnostics.rs"]
mod diagnostics;

static CANCEL: AtomicBool = AtomicBool::new(false);

#[cfg(all(windows, not(feature = "loopback-fixture")))]
fn install_handler() -> bool {
    use windows_sys::Win32::System::Console::{
        CTRL_BREAK_EVENT, CTRL_C_EVENT, SetConsoleCtrlHandler,
    };
    extern "system" fn interrupt(event: u32) -> i32 {
        if matches!(event, CTRL_C_EVENT | CTRL_BREAK_EVENT) {
            CANCEL.store(true, Ordering::Release);
            return 1;
        }
        0
    }
    // SAFETY: the handler and flag live until exit. The callback has the
    // system ABI and only performs a non-panicking atomic store.
    unsafe { SetConsoleCtrlHandler(Some(interrupt), 1) != 0 }
}

fn request() -> Option<Request> {
    let mut args = std::env::args_os().skip(1);
    let role = match args.next()?.to_str()? {
        "host" => Role::Host,
        "laptop" => Role::Laptop,
        _ => return None,
    };
    let adapter = args.next()?;
    let digits = adapter.to_str()?;
    if digits.len() > 10 || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let adapter = digits.parse().ok()?;
    let preset = match args.next()?.to_str()? {
        "Saved" if role == Role::Laptop => None,
        name => Some(name.parse().ok()?),
    };
    let executable = args.next()?.into();
    let hash = args.next()?;
    let hash = hash.to_str()?;
    if hash.len() != 64 || !hash.is_ascii() {
        return None;
    }
    let mut expected_sha256 = [0; 32];
    for (byte, pair) in expected_sha256
        .iter_mut()
        .zip(hash.as_bytes().as_chunks::<2>().0.iter())
    {
        if !pair.iter().all(u8::is_ascii_hexdigit) {
            return None;
        }
        *byte = u8::from_str_radix(std::str::from_utf8(pair).ok()?, 16).ok()?;
    }
    #[cfg(feature = "loopback-fixture")]
    let fixture = {
        if args.next()? != "--approve-once" {
            return None;
        }
        args.next()?.into()
    };
    let save_working = match args.next() {
        None => false,
        Some(flag) if role == Role::Laptop && flag == "--save-working" && args.next().is_none() => {
            true
        }
        _ => return None,
    };
    Some(Request {
        role,
        adapter,
        preset,
        executable,
        expected_sha256,
        save_working,
        #[cfg(feature = "loopback-fixture")]
        fixture,
    })
}

fn main() -> ExitCode {
    let Some(request) = request() else {
        eprintln!("Expected host|laptop ADAPTER PRESET ABSOLUTE_EXE SHA256 [--save-working]");
        return ExitCode::from(2);
    };
    #[cfg(all(windows, not(feature = "loopback-fixture")))]
    if !install_handler() {
        return ExitCode::FAILURE;
    }
    #[cfg(feature = "loopback-fixture")]
    std::thread::spawn(|| {
        use std::io::Read;
        if io::stdin().read_exact(&mut [0]).is_ok() {
            CANCEL.store(true, Ordering::Release);
        }
    });
    let role = request.role;
    match request.run(|| CANCEL.load(Ordering::Acquire)) {
        Ok(report) => match diagnostics::write_report(&mut io::stdout().lock(), role, &report) {
            Ok(()) => ExitCode::SUCCESS,
            Err(_) => ExitCode::FAILURE,
        },
        Err(reason) => {
            let advice = match reason {
                Failure::Cleanup => {
                    "Cleanup unconfirmed. Keep both sides stopped and verify release."
                }
                Failure::ViewerClosed => {
                    "Disconnected in the local viewer. Both approvals are required to restart."
                }
                Failure::Cancelled => "Stopped. A new attempt needs both approvals.",
                Failure::At(Stage::Save) => "Test completed but the preset could not be saved.",
                Failure::At(Stage::Approval) => "Check the paired PC, consent and saved choice.",
                _ => {
                    "Check pairing, matching requests, approved builds and adapter support. Try Saved if available."
                }
            };
            match reason {
                Failure::At(stage) => eprintln!("Live test ended at {stage:?}. {advice}"),
                Failure::Timeout(stage) => eprintln!("Live test timed out at {stage:?}. {advice}"),
                _ => eprintln!("Live test {reason:?}. {advice}"),
            }
            if reason == Failure::ViewerClosed {
                ExitCode::from(5)
            } else {
                ExitCode::FAILURE
            }
        }
    }
}
