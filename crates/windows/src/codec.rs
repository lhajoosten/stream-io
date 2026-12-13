//! File sharing and Windows process flags for local codec executables.
use std::{fs::File, io, path::Path};

#[cfg(windows)]
use std::os::windows::{fs::OpenOptionsExt, process::CommandExt};
#[cfg(windows)]
use std::process::Command;
#[cfg(windows)]
use windows_sys::Win32::{
    Storage::FileSystem::FILE_SHARE_READ,
    System::Threading::{CREATE_NEW_PROCESS_GROUP, CREATE_NO_WINDOW},
};

/// Open read-only, denying writes and deletion on Windows until the file closes.
pub fn open_read_only(path: &Path) -> io::Result<File> {
    let mut options = File::options();
    options.read(true);
    #[cfg(windows)]
    options.share_mode(FILE_SHARE_READ);
    options.open(path)
}

/// Configure an independent process group, optionally suppressing its console.
#[cfg(windows)]
pub fn set_process_group(command: &mut Command, no_window: bool) {
    let mut flags = CREATE_NEW_PROCESS_GROUP;
    if no_window {
        flags |= CREATE_NO_WINDOW;
    }
    command.creation_flags(flags);
}

/// Suppress the console for a short codec query.
#[cfg(windows)]
pub fn hide_console(command: &mut Command) {
    command.creation_flags(CREATE_NO_WINDOW);
}
