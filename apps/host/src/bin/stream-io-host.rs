use std::{path::Path, time::Duration};
use stream_io_native_session::{ListenerExpired, Result, serve};

#[cfg(all(windows, not(feature = "loopback-fixture")))]
#[path = "stream-io-host/window.rs"]
mod window;

fn run() -> Result<()> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    match args.as_slice() {
        #[cfg(all(windows, not(feature = "loopback-fixture")))]
        [] => window::run(),
        #[cfg(feature = "loopback-fixture")]
        [dir, window, flag, bundle] if flag == "--synthetic-video" => {
            let seconds = window.to_str().ok_or("invalid window")?.parse()?;
            stream_io_native_session::synthetic_video::serve(
                Path::new(dir),
                Duration::from_secs(seconds),
                Path::new(bundle),
            )
        }
        [dir, window] => {
            let seconds = window.to_str().ok_or("invalid window")?.parse()?;
            serve(Path::new(dir), Duration::from_secs(seconds))
        }
        _ => Err("expected profile directory and listener window".into()),
    }
}

fn main() {
    if let Err(error) = run() {
        if error.downcast_ref::<ListenerExpired>().is_some() {
            eprintln!("listener expired");
        } else {
            eprintln!("pairing required, connection refused or session failed");
        }
        std::process::exit(1);
    }
}
