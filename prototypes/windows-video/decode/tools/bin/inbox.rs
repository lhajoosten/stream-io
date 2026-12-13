use std::env;
use std::io;
use std::path::Path;
use std::process::{Command, ExitCode};
use std::time::Duration;

use stream_io_decoder_tools::build::{NativeBuild, run_command};
use stream_io_decoder_tools::{Input, capture};

const EXPECTED: &str =
    "PASS clip=pattern-mf-software-four encoded=4 decoded=4 ordered_pts=4 counter_probes=28";
const USAGE: &str = "Usage: stream-io-inbox-h264-check <new output directory>";

fn graphics_import(imports: &str) -> bool {
    imports.lines().any(|line| {
        let dll = line.trim().to_ascii_lowercase();
        dll == "dxgi.dll"
            || dll
                .strip_prefix("d3d")
                .and_then(|dll| dll.strip_suffix(".dll"))
                .is_some_and(|digits| {
                    !digits.is_empty() && digits.bytes().all(|byte| byte.is_ascii_digit())
                })
    })
}

fn verify_receipt(code: i32, stdout: &[u8], stderr: &[u8]) -> Result<(), String> {
    match code {
        77 => {
            Err("UNAVAILABLE: exact synchronous inbox codec not registered or loadable".to_owned())
        }
        0 if String::from_utf8_lossy(stdout).trim() == EXPECTED && stderr.is_empty() => Ok(()),
        0 => Err("FAIL: unexpected software-probe receipt".to_owned()),
        code => Err(format!("FAIL: probe exited {code}")),
    }
}

fn check(output: &Path) -> Result<(), Box<dyn std::error::Error>> {
    let source = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("Windows video source");
    let build = NativeBuild::inbox(source, output, &env::vars_os().collect())?;
    let executable = build.executable();
    if build.run(&mut run_command)? != 0 {
        return Err("FAIL: could not build or inspect the inbox probe".into());
    }
    let imports = std::fs::read(executable.with_file_name("imports.txt"))?;
    if graphics_import(&String::from_utf8_lossy(&imports)) {
        return Err("FAIL: unexpected D3D/DXGI direct import".into());
    }
    let mut command = Command::new(&executable);
    command.current_dir(executable.parent().expect("inbox build directory"));
    let result = capture(command, Input::Null, Duration::from_secs(15)).map_err(|error| {
        if error.kind() == io::ErrorKind::TimedOut {
            io::Error::new(
                error.kind(),
                "FAIL: owned probe exceeded 15 seconds and was stopped",
            )
        } else {
            error
        }
    })?;
    if !result.stderr.is_empty() {
        eprint!("{}", String::from_utf8_lossy(&result.stderr));
    }
    verify_receipt(
        result.status.code().unwrap_or(1),
        &result.stdout,
        &result.stderr,
    )?;
    println!("{EXPECTED}");
    Ok(())
}

fn main() -> ExitCode {
    let args: Vec<_> = env::args_os().skip(1).collect();
    if args.len() == 1 && args[0] == "--help" {
        println!("{USAGE}");
        return ExitCode::SUCCESS;
    }
    if args.len() != 1 || args[0].is_empty() {
        eprintln!("{USAGE}");
        return ExitCode::from(2);
    }
    if !cfg!(all(windows, target_arch = "x86_64")) {
        eprintln!("Use an x64 Windows builder.");
        return ExitCode::from(2);
    }
    match check(Path::new(&args[0])) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_software_receipt_and_imports() {
        assert!(verify_receipt(0, format!("{EXPECTED}\r\n").as_bytes(), b"").is_ok());
        assert!(verify_receipt(0, EXPECTED.as_bytes(), b"warning\n").is_err());
        assert!(verify_receipt(0, b"wrong", b"").is_err());
        assert!(
            verify_receipt(77, EXPECTED.as_bytes(), b"")
                .unwrap_err()
                .starts_with("UNAVAILABLE")
        );
        assert!(verify_receipt(1, EXPECTED.as_bytes(), b"").is_err());
        assert!(graphics_import("    D3D11.dll\r\n"));
        assert!(graphics_import("    dxgi.dll\r\n"));
        assert!(!graphics_import("    mfplat.dll\r\n    other-d3d11.dll\n"));
    }
}
