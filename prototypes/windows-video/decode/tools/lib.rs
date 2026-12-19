pub mod build;

use std::fs::File;
use std::io::{self, Read, Seek, Write};
use std::process::{Child, Command, ExitStatus, Output, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

pub fn disk_input(payload: &[u8]) -> io::Result<File> {
    let mut input = tempfile::tempfile()?;
    input.write_all(payload)?;
    input.rewind()?;
    Ok(input)
}

pub fn wait(child: &mut Child, timeout: Duration) -> io::Result<ExitStatus> {
    let started = Instant::now();
    let result = loop {
        match child.try_wait() {
            Ok(Some(status)) => return Ok(status),
            Ok(None) => {}
            Err(error) => break Err(error),
        }
        let remaining = timeout.saturating_sub(started.elapsed());
        if remaining.is_zero() {
            break Err(io::Error::new(
                io::ErrorKind::TimedOut,
                "direct child timed out",
            ));
        }
        thread::sleep(remaining.min(Duration::from_millis(10)));
    };
    let _ = child.kill();
    let _ = child.wait();
    result
}

#[derive(Clone, Copy)]
pub enum Input<'a> {
    Null,
    Disk,
    Pipe(&'a [u8]),
    Stalled,
}

pub fn capture(mut command: Command, input: Input<'_>, timeout: Duration) -> io::Result<Output> {
    let mut pipe_writer = configure_capture_input(&mut command, input)?;
    // The native live decoder requires FILE_TYPE_PIPE for stdout.
    let mut child = command
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    // Release the parent's duplicate stdin read handle before writing.
    drop(command);
    let started = Instant::now();
    let remaining = || timeout.saturating_sub(started.elapsed());
    let workers = start_capture_workers(&mut child, input, &mut pipe_writer);
    let (stdout, stderr, stdin) = match workers {
        Ok(workers) => workers,
        Err(error) => {
            let _ = child.kill();
            let _ = child.wait();
            return Err(error);
        }
    };
    // A stalled writer remains open until the direct child's timeout result.
    let status = wait(&mut child, remaining())?;
    if let Some(stdin) = stdin {
        finish_io(stdin, remaining(), "stdin")?;
    }
    Ok(Output {
        status,
        stdout: finish_io(stdout, remaining(), "stdout")?,
        stderr: finish_io(stderr, remaining(), "stderr")?,
    })
}

fn configure_capture_input(
    command: &mut Command,
    input: Input<'_>,
) -> io::Result<Option<std::io::PipeWriter>> {
    let mut pipe_writer = None;
    match input {
        Input::Null => {
            command.stdin(Stdio::null());
        }
        Input::Disk => {
            command.stdin(disk_input(b"")?);
        }
        Input::Pipe(_) | Input::Stalled => {
            let (reader, writer) = io::pipe()?;
            command.stdin(reader);
            pipe_writer = Some(writer);
        }
    }
    Ok(pipe_writer)
}

type CaptureWorkers = (
    mpsc::Receiver<io::Result<Vec<u8>>>,
    mpsc::Receiver<io::Result<Vec<u8>>>,
    Option<mpsc::Receiver<io::Result<()>>>,
);

fn start_capture_workers(
    child: &mut Child,
    input: Input<'_>,
    pipe_writer: &mut Option<std::io::PipeWriter>,
) -> io::Result<CaptureWorkers> {
    let stdout = child.stdout.take().expect("piped stdout");
    let stderr = child.stderr.take().expect("piped stderr");
    let stdout = io_worker(move || drain(stdout))?;
    let stderr = io_worker(move || drain(stderr))?;
    let stdin = match input {
        Input::Null | Input::Disk => None,
        Input::Stalled => {
            let writer = pipe_writer.as_mut().expect("stalled pipe has a writer");
            tolerate_closed_pipe(writer.write_all(b"S"))?;
            None
        }
        Input::Pipe(data) => {
            let mut writer = pipe_writer.take().expect("pipe input has a writer");
            let payload = data.to_owned();
            Some(io_worker(move || {
                tolerate_closed_pipe(writer.write_all(&payload))
            })?)
        }
    };
    Ok((stdout, stderr, stdin))
}

fn io_worker<T: Send + 'static>(
    operation: impl FnOnce() -> io::Result<T> + Send + 'static,
) -> io::Result<mpsc::Receiver<io::Result<T>>> {
    let (sender, receiver) = mpsc::channel();
    thread::Builder::new().spawn(move || {
        let _ = sender.send(operation());
    })?;
    Ok(receiver)
}

fn finish_io<T>(
    receiver: mpsc::Receiver<io::Result<T>>,
    remaining: Duration,
    stream: &str,
) -> io::Result<T> {
    receiver
        .recv_timeout(remaining)
        .map_err(|error| match error {
            mpsc::RecvTimeoutError::Timeout => {
                io::Error::new(io::ErrorKind::TimedOut, format!("{stream} I/O timed out"))
            }
            mpsc::RecvTimeoutError::Disconnected => {
                io::Error::other(format!("{stream} I/O ended unexpectedly"))
            }
        })?
}

const MAX_CAPTURE_BYTES: u64 = 1024 * 1024;

fn drain(stream: impl Read) -> io::Result<Vec<u8>> {
    // Each expected receipt is only a few kilobytes. Bound unexpected output.
    let mut output = Vec::new();
    stream
        .take(MAX_CAPTURE_BYTES + 1)
        .read_to_end(&mut output)?;
    if output.len() as u64 > MAX_CAPTURE_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "child output exceeded capture limit",
        ));
    }
    Ok(output)
}

fn tolerate_closed_pipe(result: io::Result<()>) -> io::Result<()> {
    match result {
        Err(error) if error.kind() == io::ErrorKind::BrokenPipe => Ok(()),
        result => result,
    }
}

#[cfg(test)]
mod tests;
