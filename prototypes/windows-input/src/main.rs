#[cfg(any(windows, test))]
mod fixture;
#[cfg(windows)]
mod window;

use std::{ffi::OsString, path::PathBuf};
use stream_io_native_session::Role;

#[derive(PartialEq, Eq)]
enum Mode {
    Synthetic,
    Trial(Role, PathBuf),
}

fn parse(mut args: impl Iterator<Item = OsString>) -> Option<Mode> {
    let first = args.next()?;
    let mode = match first.to_str()? {
        "--synthetic-window" => Mode::Synthetic,
        "--trial-host" | "--trial-laptop" => {
            let profile = args
                .next()
                .filter(|v| !v.is_empty() && !v.as_encoded_bytes().starts_with(b"-"))?;
            let role = if first == "--trial-host" {
                Role::Host
            } else {
                Role::Laptop
            };
            Mode::Trial(role, profile.into())
        }
        _ => return None,
    };
    args.next().is_none().then_some(mode)
}

fn main() -> Result<(), &'static str> {
    let mode = parse(std::env::args_os().skip(1)).ok_or(
        "Usage on Windows: stream-io-input-fixture --synthetic-window | --trial-host PROFILE | --trial-laptop PROFILE"
    )?;
    #[cfg(windows)]
    {
        if std::env::var_os("CI").is_some() {
            return Err("The synthetic window is for local use only.");
        }
        window::run(mode)
    }
    #[cfg(not(windows))]
    {
        let _ = mode;
        Err("The synthetic control window requires Windows.")
    }
}

#[test]
fn only_the_exact_explicit_options_enable_each_window() {
    let mode = |args: &[&str]| parse(args.iter().map(OsString::from));
    assert!(mode(&["--synthetic-window"]) == Some(Mode::Synthetic));
    assert!(mode(&["--trial-host", "folder"]) == Some(Mode::Trial(Role::Host, "folder".into())));
    assert!(
        mode(&["--trial-laptop", "folder"]) == Some(Mode::Trial(Role::Laptop, "folder".into()))
    );
    for args in [
        &[][..],
        &["--synthetic"],
        &["--synthetic-window", "extra"],
        &["--trial-host"],
        &["--trial-host", ""],
        &["--trial-host", "--trial-laptop"],
        &["--trial-laptop", "folder", "extra"],
    ] {
        assert!(mode(args).is_none());
    }
}
