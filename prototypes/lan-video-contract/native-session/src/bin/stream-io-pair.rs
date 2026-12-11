#![cfg_attr(all(windows, not(test)), windows_subsystem = "windows")]

#[cfg(all(windows, not(feature = "loopback-fixture")))]
fn main() {
    use stream_io_native_session::{Role, desktop};
    desktop::manage(Role::Host);
}

#[cfg(any(not(windows), feature = "loopback-fixture"))]
fn main() {
    eprintln!("Owner dialogs require the Windows native build.");
    std::process::exit(2);
}
