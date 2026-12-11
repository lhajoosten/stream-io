use std::{path::Path, time::Duration};
use stream_io_native_session::{ListenerExpired, Result, serve};

fn run() -> Result<()> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    match args.as_slice() {
        #[cfg(all(windows, not(feature = "loopback-fixture")))]
        [] => {
            use stream_io_native_session::desktop;
            if desktop::confirm(
                "Wait up to 60 seconds for the approved laptop? One connection only. No media or input.",
            ) {
                serve(&desktop::directory()?, Duration::from_secs(60))?;
            }
            Ok(())
        }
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
