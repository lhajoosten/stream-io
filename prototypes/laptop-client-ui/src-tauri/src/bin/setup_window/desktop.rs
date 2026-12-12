//! Single-use, view-only desktop attempts. A picker ordinal selects one
//! native endpoint from the last successful scan. It never names a DXGI
//! output directly. Only the worker touches enrollment, codecs or sessions.
use super::{Failure, Live, Owner, Report, Role, Stage, State, ordinal, parse_pin, stage};
use std::{
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};
use stream_io_native_session::live::{DisplayChoice, Endpoint, Share, ShareLength, list_displays};

// Requested ceiling in seconds, distinct coded pictures, missing source
// ticks, optional local GDI paints, local attempt ms (including approval).
type Counts = (u32, usize, usize, Option<usize>, u64);

#[derive(Debug, PartialEq, Eq)]
pub enum DesktopReply {
    State(&'static str),
    Failed(&'static str, &'static str),
    Listed(Vec<[u32; 3]>),
    Complete(Counts),
}

enum Action {
    List,
    Start(ShareLength, u32),
    Poll,
    Stop,
}

impl Action {
    fn parse(name: &str, role: Role) -> Option<Self> {
        match name {
            "desktop_status" => Some(Self::Poll),
            "desktop_stop" => Some(Self::Stop),
            "desktop_list" if role == Role::Host => Some(Self::List),
            _ => {
                let (length, digits) = match name.strip_prefix("desktop_trial_") {
                    Some(digits) => (ShareLength::Trial, digits),
                    None => (
                        ShareLength::UpTo65Minutes,
                        name.strip_prefix("desktop_session_")?,
                    ),
                };
                let n = ordinal(digits)?;
                (role == Role::Host || n == 0).then_some(Self::Start(length, n))
            }
        }
    }
}

enum Job {
    List(PathBuf, [u8; 32], u32),
    Share(Share, ShareLength),
}

enum Output {
    Inventory(Vec<DisplayChoice>),
    Result(DesktopReply),
}

impl Job {
    fn execute(self, stop: &AtomicBool) -> Result<Output, Failure> {
        match self {
            Self::List(path, pin, adapter) => {
                list_displays(&path, pin, adapter).map(Output::Inventory)
            }
            Self::Share(share, length) => {
                let role = share.endpoint.role();
                let start = Instant::now();
                let report = share.run_window(length, || stop.load(Ordering::Acquire))?;
                let counts = counts(role, length, report, start.elapsed());
                Ok(Output::Result(DesktopReply::Complete(counts)))
            }
        }
    }
}

fn counts(role: Role, length: ShareLength, report: Report, elapsed: Duration) -> Counts {
    // The native wire validator enforces distinct, increasing ticks inside
    // the selected budget. Paint markers are not physical refresh evidence.
    let pictures = report.frames.len();
    let paints = (role == Role::Laptop).then(|| {
        report
            .frames
            .iter()
            .filter(|f| f.paint_us.is_some())
            .count()
    });
    (
        length.seconds(),
        pictures,
        length.ticks() as usize - pictures,
        paints,
        elapsed.as_millis() as u64,
    )
}

fn failed(reason: Failure, listing: bool) -> DesktopReply {
    use DesktopReply::{Failed, State};
    match reason {
        Failure::Cleanup => State("cleanup"),
        Failure::Cancelled => State("cancelled"),
        Failure::At(Stage::Approval) => Failed("failed", "approval"),
        _ if listing => State("list_failed"),
        Failure::ViewerClosed => State("viewer"),
        Failure::At(at) => Failed("failed", stage(at)),
        Failure::Timeout(at) => Failed("timeout", stage(at)),
        Failure::Interrupted(obs) => Failed(
            if obs.limit.is_some() {
                "timeout"
            } else {
                "failed"
            },
            stage(obs.step.stage()),
        ),
        Failure::D3d11Unavailable | Failure::D3d11DeviceLost => State("unavailable"),
    }
}

struct Worker {
    listing: bool,
    stop: Arc<AtomicBool>,
    handle: JoinHandle<Result<Output, Failure>>,
}

enum Phase {
    Ready(Vec<DisplayChoice>),
    Working(Worker),
    Halted,
    Cleanup,
}

pub(super) struct Desktop {
    executable: PathBuf,
    pin: [u8; 32],
    phase: Phase,
}

impl Desktop {
    pub(super) fn installed(owner: &Owner) -> Option<Self> {
        // Packaging checks that both ASCII pins survived release optimization.
        // Neither the runtime environment nor the supplied motion pin grants
        // access to any other desktop executable.
        let host = option_env!("STREAM_IO_SHARE_SHA256")?;
        let laptop = option_env!("STREAM_IO_SHARE_DECODE_SHA256")?;
        Self::package(
            owner,
            &std::env::current_exe().ok()?,
            std::hint::black_box(host),
            std::hint::black_box(laptop),
        )
    }

    pub(super) fn package(owner: &Owner, window: &Path, host: &str, laptop: &str) -> Option<Self> {
        let host = parse_pin(host)?;
        let laptop = parse_pin(laptop)?;
        if !window.is_absolute()
            || !window
                .file_name()?
                .eq_ignore_ascii_case("stream-io-setup-window.exe")
        {
            return None;
        }
        let folder = window.parent()?;
        let (executable, pin) = match owner.role {
            Role::Host if owner.executable == folder.join("video-encode.exe") => {
                (folder.join("video-share.exe"), host)
            }
            Role::Laptop
                if owner.executable == folder.join("video-decode.exe") && owner.pin == laptop =>
            {
                (owner.executable.clone(), laptop)
            }
            _ => return None,
        };
        Some(Self {
            executable,
            pin,
            phase: Phase::Ready(Vec::new()),
        })
    }

    pub(super) fn busy(&self) -> bool {
        matches!(self.phase, Phase::Working(_))
    }

    pub(super) fn forget_displays(&mut self) {
        if let Phase::Ready(displays) = &mut self.phase {
            displays.clear();
        }
    }

    pub(super) fn command(
        &mut self,
        action: &str,
        live: &Live,
        managing: bool,
        status: impl FnOnce(Role) -> &'static str + Send + 'static,
    ) -> Option<DesktopReply> {
        let action = Action::parse(action, live.owner.role)?;
        let state = |name| Some(DesktopReply::State(name));
        if matches!(self.phase, Phase::Cleanup) {
            return state("cleanup");
        }
        if matches!(self.phase, Phase::Halted) || matches!(live.state, State::Closed) {
            return state("unavailable");
        }
        if managing || !matches!(live.state, State::Ready) {
            return state("busy");
        }
        match action {
            Action::Poll => Some(self.poll()),
            Action::Stop => {
                if let Phase::Working(worker) = &self.phase {
                    worker.stop.store(true, Ordering::Release);
                    // Only Status consumes a result. A late Stop cannot hide
                    // a cleanup failure or race a second poll to rearm.
                    return state("stopping");
                }
                // Stop can overtake Start. Ignore delayed launches until the
                // owner opens a fresh window, even on the inventory-free laptop.
                self.phase = Phase::Halted;
                state("unavailable")
            }
            _ if self.busy() => state("busy"),
            _ => self.start(action, &live.owner, status, Job::execute),
        }
    }

    fn start(
        &mut self,
        action: Action,
        owner: &Owner,
        status: impl FnOnce(Role) -> &'static str + Send + 'static,
        run: impl FnOnce(Job, &AtomicBool) -> Result<Output, Failure> + Send + 'static,
    ) -> Option<DesktopReply> {
        let Phase::Ready(displays) = &mut self.phase else {
            return None;
        };
        let role = owner.role;
        let job = match action {
            Action::List => Job::List(self.executable.clone(), self.pin, owner.adapter),
            Action::Start(length, index) => {
                let endpoint = match role {
                    Role::Host => Endpoint::Host(
                        std::mem::take(displays)
                            .into_iter()
                            .nth(index as usize)?
                            .endpoint,
                    ),
                    Role::Laptop => Endpoint::Laptop(owner.adapter),
                };
                Job::Share(
                    Share {
                        endpoint,
                        executable: self.executable.clone(),
                        expected_sha256: self.pin,
                    },
                    length,
                )
            }
            _ => return None,
        };
        displays.clear();
        let listing = matches!(job, Job::List(..));
        let stop = Arc::new(AtomicBool::new(false));
        let signal = Arc::clone(&stop);
        let worker = thread::Builder::new().spawn(move || {
            if signal.load(Ordering::Acquire) {
                return Err(Failure::Cancelled);
            }
            let paired = status(role) == "paired";
            if signal.load(Ordering::Acquire) {
                return Err(Failure::Cancelled);
            }
            if !paired {
                return Err(Failure::At(Stage::Approval));
            }
            run(job, &signal)
        });
        let Ok(handle) = worker else {
            return Some(DesktopReply::State("unavailable"));
        };
        self.phase = Phase::Working(Worker {
            listing,
            stop,
            handle,
        });
        Some(DesktopReply::State(if listing {
            "listing"
        } else {
            "running"
        }))
    }

    fn poll(&mut self) -> DesktopReply {
        let Phase::Working(worker) = &self.phase else {
            return DesktopReply::State("idle");
        };
        let stopped = worker.stop.load(Ordering::Acquire);
        if !worker.handle.is_finished() {
            return DesktopReply::State(if stopped {
                "stopping"
            } else if worker.listing {
                "listing"
            } else {
                "running"
            });
        }
        let Phase::Working(worker) = std::mem::replace(&mut self.phase, Phase::Ready(Vec::new()))
        else {
            unreachable!()
        };
        match worker.handle.join().unwrap_or(Err(Failure::Cleanup)) {
            Err(Failure::Cleanup) => {
                self.phase = Phase::Cleanup;
                DesktopReply::State("cleanup")
            }
            // Inventory is a bounded metadata subprocess. A Stop while it
            // drains discards all choices, even if it succeeded.
            _ if stopped && worker.listing => DesktopReply::State("cancelled"),
            Err(reason) => failed(reason, worker.listing),
            Ok(Output::Result(reply)) => reply,
            Ok(Output::Inventory(displays)) => {
                let list = displays
                    .iter()
                    .map(|d| [d.number, d.width, d.height])
                    .collect();
                self.phase = Phase::Ready(displays);
                DesktopReply::Listed(list)
            }
        }
    }

    pub(super) fn allow_close(&mut self) -> bool {
        if let Phase::Working(worker) = &self.phase {
            worker.stop.store(true, Ordering::Release);
            if !worker.handle.is_finished() {
                return false;
            }
            self.poll();
        }
        true
    }
}

impl Drop for Desktop {
    fn drop(&mut self) {
        if let Phase::Working(worker) = std::mem::replace(&mut self.phase, Phase::Halted) {
            worker.stop.store(true, Ordering::Release);
            let _ = worker.handle.join();
        }
    }
}

#[cfg(test)]
#[path = "desktop_tests.rs"]
mod tests;
