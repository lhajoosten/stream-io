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
    if result.is_err() {
        eprintln!("session failed or listener expired");
        std::process::exit(1);
    }
}
