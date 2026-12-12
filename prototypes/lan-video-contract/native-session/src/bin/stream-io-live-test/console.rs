//! Shared only by the two single-use live console entry points.
use std::sync::atomic::{AtomicBool, Ordering};

static CANCEL: AtomicBool = AtomicBool::new(false);

#[cfg(all(windows, not(feature = "loopback-fixture")))]
pub(super) fn install() -> bool {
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

pub(super) fn cancelled() -> bool {
    CANCEL.load(Ordering::Acquire)
}

#[cfg(any(not(windows), feature = "loopback-fixture"))]
pub(super) fn install() -> bool {
    #[cfg(feature = "loopback-fixture")]
    std::thread::spawn(|| {
        use std::io::Read;
        if std::io::stdin().read_exact(&mut [0]).is_ok() {
            CANCEL.store(true, Ordering::Release);
        }
    });
    true
}

pub(super) fn pin(hash: &str) -> Option<[u8; 32]> {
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
    Some(expected_sha256)
}
