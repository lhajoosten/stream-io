use std::path::PathBuf;

use super::*;

const PIPE_LOAD: usize = 256 * 1024;

fn test_child(name: &str) -> Command {
    let executable: PathBuf = std::env::current_exe().unwrap();
    let mut command = Command::new(executable);
    command.args(["--exact", name, "--ignored", "--quiet", "--nocapture"]);
    command
}

#[test]
#[ignore = "spawn only as the child of capture_drains_real_pipes"]
fn write_to_both_pipes() {
    #[cfg(windows)]
    {
        use std::os::windows::io::{AsRawHandle, RawHandle};

        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn GetFileType(handle: RawHandle) -> u32;
        }

        // GetFileType inspects the process-owned standard handles without
        // retaining, mutating or closing them.
        let (stdout, stderr) = (io::stdout().as_raw_handle(), io::stderr().as_raw_handle());
        let types = unsafe { (GetFileType(stdout), GetFileType(stderr)) };
        assert_eq!(types, (3, 3), "expected Win32 FILE_TYPE_PIPE");
    }

    #[cfg(target_os = "linux")]
    {
        use std::os::unix::fs::FileTypeExt;
        for path in ["/proc/self/fd/1", "/proc/self/fd/2"] {
            assert!(std::fs::metadata(path).unwrap().file_type().is_fifo());
        }
    }

    // Write more than either output pipe can buffer, before consuming stdin.
    io::stdout().write_all(&vec![b'x'; PIPE_LOAD]).unwrap();
    io::stdout().flush().unwrap();
    io::stderr().write_all(&vec![b'y'; PIPE_LOAD]).unwrap();
    let mut payload = Vec::new();
    io::stdin().read_to_end(&mut payload).unwrap();
    assert_eq!(payload, vec![b'z'; PIPE_LOAD]);
    std::process::exit(0);
}

#[test]
fn capture_drains_real_pipes() {
    let command = test_child("tests::write_to_both_pipes");
    let payload = vec![b'z'; PIPE_LOAD];
    let output = capture(command, Input::Pipe(&payload), Duration::from_secs(5)).unwrap();
    assert!(
        output.status.success(),
        "child stderr: {}",
        String::from_utf8_lossy(&output.stderr[..output.stderr.len().min(256)]),
    );
    // The harness emits a short banner before the child writes its payload.
    assert!(output.stdout.ends_with(&vec![b'x'; PIPE_LOAD]));
    assert_eq!(output.stderr, vec![b'y'; PIPE_LOAD]);
}

#[test]
#[ignore = "spawn only as the child of capture_bounds_output"]
fn write_excess_output() {
    io::stdout()
        .write_all(&vec![b'x'; MAX_CAPTURE_BYTES as usize + 1])
        .unwrap_or_else(|error| assert_eq!(error.kind(), io::ErrorKind::BrokenPipe));
    std::process::exit(0);
}

#[test]
fn capture_bounds_output() {
    let command = test_child("tests::write_excess_output");
    let error = capture(command, Input::Disk, Duration::from_secs(5)).unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::InvalidData);
}
