//! One approved laptop setup attempt. No shell, media buffering or UI bridge.
use std::{
    ffi::OsString,
    io::{self, Write},
    path::PathBuf,
    process::{Command, ExitCode},
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};

#[path = "stream-io-setup-launcher/diagnostics.rs"]
mod diagnostics;
#[path = "stream-io-setup-launcher/report.rs"]
mod report;
#[path = "stream-io-setup-launcher/supervisor.rs"]
mod supervisor;
#[cfg(test)]
#[path = "stream-io-setup-launcher/tests.rs"]
mod tests;

const WATCHDOG: Duration = Duration::from_secs(120);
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

#[cfg(windows)]
fn local(path: &std::path::Path) -> bool {
    use std::{
        os::windows::fs::MetadataExt,
        path::{Component, Prefix},
    };
    use windows_sys::Win32::Storage::FileSystem::{FILE_ATTRIBUTE_REPARSE_POINT, GetDriveTypeW};

    let Some(Component::Prefix(prefix)) = path.components().next() else {
        return false;
    };
    let Prefix::Disk(letter) = prefix.kind() else {
        return false;
    };
    let root = [letter as u16, b':' as u16, b'\\' as u16, 0];
    const DRIVE_FIXED: u32 = 3;
    // SAFETY: root is a NUL-terminated UTF-16 drive root. This synchronous
    // query neither retains nor mutates the pointer.
    if unsafe { GetDriveTypeW(root.as_ptr()) } != DRIVE_FIXED {
        return false;
    }
    // Walk outward from the root. Reject links and junctions before crossing
    // them, as well as parent traversal, device paths and alternate streams.
    let mut current = PathBuf::new();
    for component in path.components() {
        current.push(component);
        match component {
            Component::Prefix(_) | Component::RootDir => continue,
            Component::Normal(name) if !name.as_encoded_bytes().contains(&b':') => (),
            _ => return false,
        }
        if !current
            .symlink_metadata()
            .is_ok_and(|m| m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT == 0)
        {
            return false;
        }
    }
    true
}

fn checked(path: PathBuf, expected: Option<&str>) -> Option<PathBuf> {
    if !path.is_absolute() {
        return None;
    }
    #[cfg(windows)]
    if !local(&path) {
        return None;
    }
    let resolved = path.canonicalize().ok()?;
    #[cfg(windows)]
    {
        use std::path::{Component, Prefix};
        let Some(Component::Prefix(prefix)) = resolved.components().next() else {
            return None;
        };
        if !matches!(prefix.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_)) {
            return None;
        }
    }
    match expected {
        Some(name) => {
            for p in [&path, &resolved] {
                if !p.file_name()?.eq_ignore_ascii_case(name) {
                    return None;
                }
            }
            resolved.is_file().then_some(resolved)
        }
        None => resolved.is_dir().then_some(resolved),
    }
}

struct Trial {
    receiver: Command,
    decoder: Command,
    windowed: bool,
}

impl Trial {
    fn parse(mut args: impl Iterator<Item = OsString>) -> Option<Self> {
        let (mut laptop, mut decoder, mut fixture, mut index) = (None, None, None, None);
        let mut windowed = false;
        while let Some(flag) = args.next() {
            match flag.to_str()? {
                "--laptop" if laptop.is_none() => laptop = Some(args.next()?),
                "--decoder" if decoder.is_none() => decoder = Some(args.next()?),
                "--fixture-dir" if fixture.is_none() => fixture = Some(args.next()?),
                "--adapter-index" if index.is_none() => index = Some(args.next()?),
                "--windowed" if !windowed => windowed = true,
                _ => return None,
            }
        }
        let index = index?;
        let digits = index.to_str()?;
        if digits.len() > 10 || !digits.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        let adapter = digits.parse::<u32>().ok()?;
        let mut receiver = Command::new(checked(laptop?.into(), Some("stream-io-setup-test.exe"))?);
        let mut decoder = Command::new(checked(decoder?.into(), Some("video-decode.exe"))?);
        let fixture = PathBuf::from(fixture?);
        for name in ["synthetic-60.csv", "synthetic-60.h264"] {
            checked(fixture.join(name), Some(name))?;
        }
        // Only the existing owner command can prompt, open the paired
        // connection and verify the pins. Never pass a fixture profile.
        receiver.arg("laptop").arg(checked(fixture, None)?);
        decoder
            .arg(if windowed {
                "--show-received-window60"
            } else {
                "--show-received60"
            })
            .arg(adapter.to_string());
        Some(Self {
            receiver,
            decoder,
            windowed,
        })
    }
}

fn main() -> ExitCode {
    if !cfg!(all(windows, not(feature = "loopback-fixture"))) {
        eprintln!("Use the setup-test build only on the approved Windows laptop.");
        return ExitCode::from(2);
    }
    let Some(trial) = Trial::parse(std::env::args_os().skip(1)) else {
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
    let report = supervisor::run(trial, WATCHDOG, || CANCEL.load(Ordering::Relaxed));
    if io::stdout().write_all(report.text().as_bytes()).is_err() {
        return ExitCode::FAILURE;
    }
    ExitCode::from(report.reason.code())
}
