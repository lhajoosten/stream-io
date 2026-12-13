use std::fs::File;
use std::io::{self, Read, Seek, Write};
use std::process::{Child, Command, ExitStatus, Output};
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
    Disk,
    Pipe(&'a [u8]),
    Stalled,
}

pub fn capture(mut command: Command, input: Input<'_>, timeout: Duration) -> io::Result<Output> {
    let mut stdout = tempfile::tempfile()?;
    let mut stderr = tempfile::tempfile()?;
    let mut pipe_writer = None;
    match input {
        Input::Disk => {
            command.stdin(disk_input(b"")?);
        }
        Input::Pipe(_) | Input::Stalled => {
            let (reader, writer) = io::pipe()?;
            command.stdin(reader);
            pipe_writer = Some(writer);
        }
    }
    let mut child = command
        .stdout(stdout.try_clone()?)
        .stderr(stderr.try_clone()?)
        .spawn()?;
    // The parent must release its duplicate read handle before writing or waiting.
    drop(command);
    let started = Instant::now();
    if let Input::Stalled = input {
        let writer = pipe_writer.as_mut().expect("stalled pipe has a writer");
        if let Err(error) = tolerate_closed_pipe(writer.write_all(b"S")) {
            let _ = child.kill();
            let _ = child.wait();
            return Err(error);
        }
    }
    let sender = if let Input::Pipe(data) = input {
        // The input can exceed the platform pipe buffer. Send bytes while the
        // main thread watches the child, then drop the writer to signal EOF.
        let mut writer = pipe_writer.take().expect("pipe input has a writer");
        let payload = data.to_owned();
        let (finished, sender) = mpsc::channel();
        if let Err(error) = thread::Builder::new().spawn(move || {
            let result = tolerate_closed_pipe(writer.write_all(&payload));
            drop(writer);
            let _ = finished.send(result);
        }) {
            let _ = child.kill();
            let _ = child.wait();
            return Err(error);
        }
        Some(sender)
    } else {
        None
    };
    // A stalled writer remains open until the direct child's timeout result.
    let status = wait(&mut child, timeout.saturating_sub(started.elapsed()))?;
    if let Some(sender) = sender {
        sender
            .recv_timeout(timeout.saturating_sub(started.elapsed()))
            .map_err(|error| match error {
                mpsc::RecvTimeoutError::Timeout => {
                    io::Error::new(io::ErrorKind::TimedOut, "stdin writer timed out")
                }
                mpsc::RecvTimeoutError::Disconnected => {
                    io::Error::other("stdin writer ended unexpectedly")
                }
            })??;
    }
    read_capture(status, &mut stdout, &mut stderr)
}

fn tolerate_closed_pipe(result: io::Result<()>) -> io::Result<()> {
    match result {
        Err(error) if error.kind() == io::ErrorKind::BrokenPipe => Ok(()),
        result => result,
    }
}

fn read_capture(status: ExitStatus, stdout: &mut File, stderr: &mut File) -> io::Result<Output> {
    stdout.rewind()?;
    stderr.rewind()?;
    let mut output = Output {
        status,
        stdout: Vec::new(),
        stderr: Vec::new(),
    };
    stdout.read_to_end(&mut output.stdout)?;
    stderr.read_to_end(&mut output.stderr)?;
    Ok(output)
}
