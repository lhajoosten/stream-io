use std::io::{self, Read};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::thread;
use std::time::{Duration, Instant};

const GIT_TIMEOUT: Duration = Duration::from_secs(30);
const MAX_GIT_OUTPUT_BYTES: usize = 4 * 1_048_576;

pub fn output(args: &[&str]) -> Result<Vec<u8>, String> {
    let (status, bytes) = run(args)?;
    if !status.success() {
        return Err(format!("git {} failed with {status}.", args[0]));
    }
    Ok(bytes)
}

pub fn is_ancestor(old: &str, new: &str) -> Result<bool, String> {
    let (status, _) = run(&["merge-base", "--is-ancestor", old, new])?;
    Ok(status.success())
}

fn run(args: &[&str]) -> Result<(ExitStatus, Vec<u8>), String> {
    Command::new("git")
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .and_then(|child| bounded_output(child, GIT_TIMEOUT))
        .map_err(|error| format!("Cannot run git {}: {error}", args[0]))
}

fn bounded_output(mut child: Child, timeout: Duration) -> io::Result<(ExitStatus, Vec<u8>)> {
    let result = read_and_wait(&mut child, Instant::now() + timeout);
    if result.is_err() {
        // Reap the child on I/O failure, deadline expiry or output overflow.
        let _ = child.kill();
        let _ = child.wait();
    }
    result
}

fn read_and_wait(child: &mut Child, deadline: Instant) -> io::Result<(ExitStatus, Vec<u8>)> {
    let stdout = child.stdout.take().expect("Git stdout is piped");
    let (send, receive) = mpsc::sync_channel(1);
    // Drain the pipe while Git runs. The receiver can time out even if a
    // descendant keeps the pipe open after Git exits.
    thread::Builder::new().spawn(move || {
        let mut bytes = Vec::new();
        let result = stdout
            .take(MAX_GIT_OUTPUT_BYTES as u64 + 1)
            .read_to_end(&mut bytes)
            .map(|_| bytes);
        let _ = send.send(result);
    })?;
    let bytes = receive
        .recv_timeout(deadline.saturating_duration_since(Instant::now()))
        .map_err(|error| match error {
            RecvTimeoutError::Timeout => timed_out(),
            RecvTimeoutError::Disconnected => io::Error::other("Git stdout reader disconnected"),
        })??;
    if bytes.len() > MAX_GIT_OUTPUT_BYTES {
        return Err(io::Error::other("Git stdout exceeded 4 MiB"));
    }

    while let Some(remaining) = deadline.checked_duration_since(Instant::now()) {
        if let Some(status) = child.try_wait()? {
            return Ok((status, bytes));
        }
        thread::sleep(remaining.min(Duration::from_millis(1)));
    }
    Err(timed_out())
}

fn timed_out() -> io::Error {
    io::Error::new(io::ErrorKind::TimedOut, "Git process exceeded its deadline")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_git_process_that_never_closes_stdout_times_out() {
        // Keep stdin open so git waits for more data and never closes stdout.
        let child = Command::new("git")
            .args(["hash-object", "--stdin"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let error = bounded_output(child, Duration::from_millis(100)).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::TimedOut);
    }
}
