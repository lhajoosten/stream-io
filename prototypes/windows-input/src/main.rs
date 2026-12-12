#[cfg(any(windows, test))]
mod fixture;
#[cfg(windows)]
mod window;

fn opted_in(mut args: impl Iterator<Item = std::ffi::OsString>) -> bool {
    args.next().as_deref() == Some(std::ffi::OsStr::new("--synthetic-window"))
        && args.next().is_none()
}

fn main() -> Result<(), &'static str> {
    if !opted_in(std::env::args_os().skip(1)) {
        return Err("Usage on Windows: stream-io-input-fixture --synthetic-window");
    }
    #[cfg(windows)]
    {
        if std::env::var_os("CI").is_some() {
            return Err("The synthetic window is for local use only.");
        }
        window::run()
    }
    #[cfg(not(windows))]
    Err("The synthetic control window requires Windows.")
}

#[test]
fn only_the_exact_explicit_option_enables_the_window() {
    let parse = |args: &[&str]| opted_in(args.iter().map(std::ffi::OsString::from));
    assert!(parse(&["--synthetic-window"]));
    assert!(!parse(&[]));
    assert!(!parse(&["--synthetic"]));
    assert!(!parse(&["--synthetic-window", "extra"]));
}
