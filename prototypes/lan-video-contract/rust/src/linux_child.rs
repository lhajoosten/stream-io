use std::{
    io,
    os::unix::process::CommandExt,
    process::{Child, Command, ExitStatus},
    thread,
    time::{Duration, Instant},
};

use rustix::{
    event::{PollFd, Timespec, poll},
    process::{Pid, Signal, WaitId, WaitIdOptions, kill_process_group, waitid},
};

use crate::transport::remaining;

pub struct OwnedChild {
    pub child: Child,
    group: Option<Pid>,
    exited: bool,
}

impl OwnedChild {
    pub fn spawn(command: &mut Command, private_group: bool) -> io::Result<Self> {
        if private_group {
            command.process_group(0);
        }
        let child = command.spawn()?;
        let group = private_group.then(|| Pid::from_child(&child));
        Ok(Self {
            child,
            group,
            exited: false,
        })
    }

    pub fn wait(&mut self, deadline: Instant, message: &'static str) -> io::Result<ExitStatus> {
        loop {
            let time = remaining(deadline, message)?;
            if let Some(group) = self.group {
                // Inspect failure before reaping, while our group still owns its ID.
                let flags = WaitIdOptions::EXITED | WaitIdOptions::NOHANG | WaitIdOptions::NOWAIT;
                match waitid(WaitId::Pid(group), flags) {
                    Ok(Some(status)) if status.exit_status() != Some(0) => {
                        return self.kill_and_reap();
                    }
                    Ok(Some(_)) => {
                        let status = self.child.wait()?;
                        self.exited = true;
                        return Ok(status);
                    }
                    Ok(None) | Err(rustix::io::Errno::INTR) => {}
                    Err(error) => return Err(error.into()),
                }
            } else if let Some(status) = self.child.try_wait()? {
                self.exited = true;
                return Ok(status);
            }
            thread::sleep(time.min(Duration::from_millis(5)));
        }
    }

    fn kill_and_reap(&mut self) -> io::Result<ExitStatus> {
        // Keep the leader unreaped until after signaling its private group.
        // This prevents a recycled PID from identifying an unrelated group.
        if !self.exited {
            if let Some(group) = self.group {
                let _ = kill_process_group(group, Signal::KILL);
            } else {
                let _ = self.child.kill();
            }
        }
        let status = self.child.wait()?;
        self.exited = true;
        Ok(status)
    }
}

impl Drop for OwnedChild {
    fn drop(&mut self) {
        if !self.exited {
            let _ = self.kill_and_reap();
        }
    }
}

pub fn poll_until(
    fds: &mut [PollFd<'_>],
    deadline: Instant,
    message: &'static str,
) -> io::Result<()> {
    loop {
        let left = remaining(deadline, message)?;
        let timeout = Timespec {
            tv_sec: left.as_secs() as i64,
            tv_nsec: left.subsec_nanos().into(),
        };
        match poll(fds, Some(&timeout)) {
            Ok(0) | Err(rustix::io::Errno::INTR) => continue,
            Ok(_) => return Ok(()),
            Err(error) => return Err(error.into()),
        }
    }
}
