use std::env;
use std::io;
use std::path::Path;
use std::process;

use stream_io_decoder_tools::build::{NativeBuild, run_command};

const USAGE: &str = "Usage: stream-io-decoder-build <new output directory> [decode-1440|decode-1440-120|decode-1600-120|decode-1800-120]";

fn main() {
    let args: Vec<_> = env::args_os().skip(1).collect();
    if args.len() == 1 && args[0] == "--help" {
        println!("{USAGE}");
        return;
    }
    if !(1..=2).contains(&args.len()) || args[0].is_empty() {
        eprintln!("{USAGE}");
        process::exit(2);
    }
    if !cfg!(all(windows, target_arch = "x86_64")) {
        eprintln!("Use an x64 Windows builder.");
        process::exit(2);
    }

    let source = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("Windows video source");
    let environment = env::vars_os().collect();
    let result = NativeBuild::decoder(
        source,
        Path::new(&args[0]),
        args.get(1).map(|arg| arg.as_os_str()),
        &environment,
    )
    .and_then(|build| build.run(&mut run_command));
    process::exit(match result {
        Ok(code) => code,
        Err(error) => {
            eprintln!("Decoder build: {error}");
            if matches!(
                error.kind(),
                io::ErrorKind::InvalidInput | io::ErrorKind::AlreadyExists
            ) {
                2
            } else {
                1
            }
        }
    });
}
