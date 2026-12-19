use std::io::{self, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use crate::Result;

pub(crate) struct RunningChild(Child);

impl RunningChild {
    pub(crate) fn spawn(command: &mut Command) -> io::Result<Self> {
        command.spawn().map(Self)
    }

    pub(crate) fn take_stdout(&mut self) -> Option<Stdio> {
        self.0.stdout.take().map(Stdio::from)
    }

    pub(crate) fn wait(&mut self, timeout: Duration) -> io::Result<ExitStatus> {
        let start = Instant::now();
        loop {
            if let Some(status) = self.0.try_wait()? {
                return Ok(status);
            }
            let remaining = timeout.saturating_sub(start.elapsed());
            if remaining.is_zero() {
                return Err(io::Error::new(io::ErrorKind::TimedOut, "tool timed out"));
            }
            thread::sleep(remaining.min(Duration::from_millis(10)));
        }
    }
}

impl Drop for RunningChild {
    fn drop(&mut self) {
        if !matches!(self.0.try_wait(), Ok(Some(_))) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
}

pub(crate) fn run_tool(mut command: Command, trace: bool) -> Result<Vec<u8>> {
    let program = Path::new(command.get_program())
        .file_name()
        .unwrap_or(command.get_program())
        .to_string_lossy()
        .into_owned();
    // Files let the child write both streams without a pipe filling before wait.
    let mut stdout = tempfile::tempfile()?;
    let mut stderr = tempfile::tempfile()?;
    let mut child = RunningChild::spawn(
        command
            .stdout(stdout.try_clone()?)
            .stderr(stderr.try_clone()?),
    )?;
    drop(command);
    let status = child
        .wait(Duration::from_secs(120))
        .map_err(|error| format!("{program}: {error}"))?;
    check_tool_result(&program, status, trace, &mut stderr)?;
    let output = if trace { &mut stderr } else { &mut stdout };
    output.rewind()?;
    let mut data = Vec::new();
    output.read_to_end(&mut data)?;
    Ok(data)
}

fn check_tool_result(
    program: &str,
    status: ExitStatus,
    trace: bool,
    stderr: &mut std::fs::File,
) -> Result<()> {
    if !status.success() || (!trace && stderr.metadata()?.len() > 0) {
        let detail = failure_detail(stderr)?;
        let code = status
            .code()
            .map_or_else(|| status.to_string(), |code| code.to_string());
        return Err(format!("{program} failed ({code}): {detail}").into());
    }
    Ok(())
}

fn failure_detail(stderr: &mut std::fs::File) -> io::Result<String> {
    let size = stderr.metadata()?.len();
    stderr.seek(SeekFrom::Start(size.saturating_sub(8192)))?;
    let mut bytes = Vec::new();
    stderr.read_to_end(&mut bytes)?;
    let decoded = String::from_utf8_lossy(&bytes);
    let trimmed = decoded.trim();
    let start = trimmed
        .char_indices()
        .rev()
        .nth(1999)
        .map_or(0, |(position, _)| position);
    Ok(trimmed[start..].to_owned())
}

pub(crate) fn tool_path(command: &std::ffi::OsStr) -> Result<PathBuf> {
    let path = Path::new(command);
    let candidates: Vec<_> = if path.components().count() > 1 || path.is_absolute() {
        vec![path.to_owned()]
    } else {
        std::env::var_os("PATH")
            .as_ref()
            .map(|variable| {
                std::env::split_paths(variable)
                    .map(|directory| directory.join(path))
                    .collect()
            })
            .unwrap_or_default()
    };
    for candidate in candidates {
        #[cfg(windows)]
        let candidate = if candidate.extension().is_none() {
            candidate.with_extension("exe")
        } else {
            candidate
        };
        if let Ok(metadata) = candidate.metadata() {
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                if metadata.permissions().mode() & 0o111 == 0 {
                    continue;
                }
            }
            if metadata.is_file() {
                return Ok(candidate.canonicalize()?);
            }
        }
    }
    Err(format!("executable not found: {}", command.to_string_lossy()).into())
}
