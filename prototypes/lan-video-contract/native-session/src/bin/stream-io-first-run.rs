#![cfg_attr(all(windows, not(test)), windows_subsystem = "windows")]

#[cfg(all(windows, not(feature = "loopback-fixture")))]
fn main() {
    if std::env::args_os().len() != 1 {
        std::process::exit(2);
    }
    stream_io_native_session::first_run::start();
}

#[cfg(any(not(windows), feature = "loopback-fixture"))]
fn main() {
    eprintln!("First run requires the Windows native build.");
    std::process::exit(2);
}
