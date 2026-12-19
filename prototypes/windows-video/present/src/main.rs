use std::ffi::OsStr;
use std::fs::{self, File};
use std::io::{self, Read, Seek, Write};
use std::path::Path;
use std::process::{Command, ExitCode, Output, Stdio};
use std::thread;
use std::time::{Duration, Instant};

const WIDTH: usize = 1920;
const VISIBLE: usize = 1080;
const CODED: usize = 1088;
const BARS: [(u8, u8, u8); 4] = [
    (16, 128, 128),
    (235, 128, 128),
    (63, 102, 240),
    (32, 240, 118),
];

fn fixture() -> Vec<u8> {
    let luma_bytes = WIDTH * CODED;
    let mut buffer = vec![0; luma_bytes + luma_bytes / 2];
    let (luma, chroma) = buffer.split_at_mut(luma_bytes);
    let bar_width = WIDTH / BARS.len();
    for row in 0..CODED {
        write_row(luma, chroma, row, bar_width);
    }
    buffer
}

fn write_row(luma: &mut [u8], chroma: &mut [u8], row: usize, bar_width: usize) {
    for column in 0..BARS.len() {
        let (y, u, v) = bar_color(row, column);
        let x = WIDTH * row + bar_width * column;
        luma[x..x + bar_width].fill(y);
        if row % 2 == 0 {
            let x = WIDTH * (row / 2) + bar_width * column;
            for pair in chroma[x..x + bar_width].as_chunks_mut::<2>().0 {
                pair.copy_from_slice(&[u, v]);
            }
        }
    }
}

fn bar_color(row: usize, column: usize) -> (u8, u8, u8) {
    if row >= VISIBLE {
        (235, 16, 240)
    } else if row < VISIBLE / 2 {
        BARS[column]
    } else {
        BARS[BARS.len() - 1 - column]
    }
}

fn write_fixture(path: &Path) -> io::Result<()> {
    File::create_new(path)?.write_all(&fixture())
}

fn output(binary: &Path, args: &[&OsStr]) -> io::Result<Output> {
    let mut stdout = tempfile::tempfile()?;
    let mut stderr = tempfile::tempfile()?;
    let mut child = Command::new(binary)
        .args(args)
        .stdin(Stdio::null())
        .stdout(stdout.try_clone()?)
        .stderr(stderr.try_clone()?)
        .spawn()?;
    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                return collect_output(status, &mut stdout, &mut stderr);
            }
            Ok(None) if start.elapsed() < Duration::from_secs(8) => {
                thread::sleep(Duration::from_millis(10));
            }
            result => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(result.err().unwrap_or_else(|| {
                    io::Error::new(io::ErrorKind::TimedOut, "presenter command timed out")
                }));
            }
        }
    }
}

fn collect_output(
    status: std::process::ExitStatus,
    stdout: &mut File,
    stderr: &mut File,
) -> io::Result<Output> {
    let mut output = Output {
        status,
        stdout: Vec::new(),
        stderr: Vec::new(),
    };
    stdout.rewind()?;
    stderr.rewind()?;
    stdout.read_to_end(&mut output.stdout)?;
    stderr.read_to_end(&mut output.stderr)?;
    Ok(output)
}

fn contains(bytes: &[u8], marker: &str) -> bool {
    bytes
        .windows(marker.len())
        .any(|part| part == marker.as_bytes())
}

fn check(binary: &Path) -> io::Result<()> {
    let binary = binary.canonicalize()?;
    let directory = tempfile::Builder::new()
        .prefix("stream-io presenter ")
        .tempdir()?;
    let good = directory.path().join("synthetic frame.nv12");
    let payload = fixture();
    fs::write(&good, &payload)?;

    let run = |args: &[&OsStr], code, marker| -> io::Result<()> {
        let result = output(&binary, args)?;
        let mut combined = result.stdout.clone();
        combined.extend_from_slice(&result.stderr);
        if result.status.code() != Some(code) || !contains(&combined, marker) {
            return Err(io::Error::other(format!(
                "unexpected presenter {}: stdout={:?} stderr={:?}",
                result.status,
                String::from_utf8_lossy(&result.stdout),
                String::from_utf8_lossy(&result.stderr),
            )));
        }
        if contains(&result.stdout, "synthetic-gdi-blit") {
            return Err(io::Error::other("hosted CI must not show a window"));
        }
        Ok(())
    };

    let check = OsStr::new("--check-fixture");
    let show = OsStr::new("--show-fixture");
    let good = good.as_os_str();
    let invalid = "stage=invalid-synthetic-fixture";
    run(&[check, good], 0, "scope=headless-synthetic-conversion")?;
    run(&[check, directory.path().as_os_str()], 3, invalid)?;
    for duration in ["99", "5001", "01e3"] {
        run(&[show, good, OsStr::new(duration)], 2, "usage:")?;
    }
    run(&[good], 2, "usage:")?;
    let mut extra = payload.clone();
    extra.push(b'x');
    let mut wrong_byte = payload.clone();
    wrong_byte[100] = 0;
    let wrong = directory.path().join("wrong.nv12");
    for data in [&payload[..payload.len() - 1], &extra, &wrong_byte] {
        fs::write(&wrong, data)?;
        run(&[show, wrong.as_os_str(), OsStr::new("100")], 3, invalid)?;
    }
    println!("presenter: fixture and all no-window CLI gates passed");
    Ok(())
}

fn main() -> ExitCode {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let result = match args.as_slice() {
        [usage] if usage == "-h" || usage == "--help" => {
            println!("usage: stream-io-present-fixture FILE or --check-presenter EXECUTABLE");
            return ExitCode::SUCCESS;
        }
        [path] => write_fixture(Path::new(path)),
        [option, binary] if option == "--check-presenter" => check(Path::new(binary)),
        _ => {
            eprintln!("usage: stream-io-present-fixture FILE or --check-presenter EXECUTABLE");
            return ExitCode::FAILURE;
        }
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("presenter: {error}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_nv12_planes_and_padding() {
        let data = fixture();
        let uv = WIDTH * CODED;
        assert_eq!(data.len(), 3_133_440);
        assert_eq!(&data[479..482], &[16, 235, 235]);
        assert_eq!(&data[WIDTH * 540..][..2], &[32, 32]);
        assert_eq!(
            &data[WIDTH * VISIBLE..uv],
            &[235; WIDTH * (CODED - VISIBLE)]
        );
        assert_eq!(&data[uv + 478..uv + 482], &[128; 4]);
        assert_eq!(&data[uv + 960..uv + 964], &[102, 240, 102, 240]);
        assert_eq!(&data[uv + WIDTH * 270..][..4], &[240, 118, 240, 118]);
        assert!(
            data[uv + WIDTH * 540..]
                .as_chunks::<2>()
                .0
                .iter()
                .all(|pair| *pair == [16, 240])
        );
    }

    #[test]
    fn refuses_to_overwrite_a_fixture() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("existing fixture");
        fs::write(&path, b"preserve").unwrap();
        assert_eq!(
            write_fixture(&path).unwrap_err().kind(),
            io::ErrorKind::AlreadyExists
        );
        assert_eq!(fs::read(path).unwrap(), b"preserve");
    }
}
