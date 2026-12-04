use std::{path::Path, time::Duration};
fn main() {
    let args: Vec<_> = std::env::args().collect();
    if args.len() != 3 {
        eprintln!("usage: stream-io-host <profile-directory> <listener-seconds: 1..300>");
        std::process::exit(2);
    }
    let result = (|| {
        let seconds: u64 = args[2].parse()?;
        let profile = stream_io_native_session::Profile::load(Path::new(&args[1]))?;
        stream_io_native_session::serve(&profile, Duration::from_secs(seconds))
    })();
    if let Err(error) = result {
        if error
            .downcast_ref::<stream_io_native_session::ListenerExpired>()
            .is_some()
        {
            eprintln!("listener expired");
        } else {
            eprintln!("connection refused or session failed");
        }
        std::process::exit(1);
    }
}
