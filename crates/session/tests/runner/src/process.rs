use std::{
    io,
    path::Path,
    process::{Child, Command},
    thread,
    time::{Duration, Instant},
};

pub fn error(message: impl Into<String>) -> io::Error {
    io::Error::other(message.into())
}

pub fn timeout(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::TimedOut, format!("Timed out: {message}"))
}

pub fn checked(command: &mut Command, label: &'static str) -> io::Result<()> {
    let status = command
        .status()
        .map_err(|err| error(format!("Could not start {label}: {err}")))?;
    if !status.success() {
        return Err(error(format!("{label} failed ({status}).")));
    }
    Ok(())
}

pub fn cargo_test(project: &Path, fixture: &Path) -> Command {
    let mut command = Command::new(env!("CARGO"));
    command
        .current_dir(project)
        .env("STREAM_IO_FIXTURE_ROOT", fixture)
        .args(["test", "--frozen"]);
    command
}

pub struct Worker(pub Child);

impl Worker {
    pub fn spawn(command: &mut Command) -> io::Result<Self> {
        command.spawn().map(Self)
    }

    pub fn finish(&mut self, deadline: Instant, label: &'static str) -> io::Result<()> {
        loop {
            if let Some(status) = self.0.try_wait()? {
                return if status.success() {
                    Ok(())
                } else {
                    Err(error(format!("{label} failed ({status}).")))
                };
            }
            let remaining = deadline
                .checked_duration_since(Instant::now())
                .filter(|duration| !duration.is_zero())
                .ok_or_else(|| timeout(label))?;
            thread::sleep(remaining.min(Duration::from_millis(10)));
        }
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        if !matches!(self.0.try_wait(), Ok(Some(_))) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
}
