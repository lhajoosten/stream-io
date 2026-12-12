//! The native launch fixes both the trial and the commands that window accepts.
//! No path, pin, peer, raw error, event log or frame data crosses the bridge.
use std::{
    ffi::OsString,
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread::{self, JoinHandle},
};
use stream_io_native_session::{
    Role, launcher,
    live::{Failure, Limit, Presenter, Preset, Recovery, Report, Request, Retry, Stage, Step},
};

pub enum Controller {
    Replay(launcher::Window),
    Live(Live),
    Invalid,
}

pub enum Reply {
    Replay(launcher::Snapshot),
    Live(Box<Snapshot>),
}

impl Controller {
    pub fn new(mut args: impl Iterator<Item = OsString>) -> Self {
        if args.next().is_none_or(|first| first != "--live") {
            // The replay supervisor validates its own native arguments.
            return Self::Replay(launcher::Window::default());
        }
        match Owner::parse(args) {
            Some(owner) => Self::Live(Live {
                owner,
                state: State::Ready,
            }),
            None => Self::Invalid,
        }
    }

    // Only constants. The script selects the page, never the native authority.
    pub fn initialization(&self) -> &'static str {
        match self {
            Self::Replay(_) => "",
            Self::Live(live) if live.owner.role == Role::Host => "window.__SETUP_LIVE__ = 'host';",
            Self::Live(_) => "window.__SETUP_LIVE__ = 'laptop';",
            Self::Invalid => "window.__SETUP_LIVE__ = 'invalid';",
        }
    }

    pub fn command(&mut self, action: &str) -> Option<Reply> {
        match self {
            Self::Replay(window) => window.command(action).map(Reply::Replay),
            Self::Live(live) => live
                .command(action, |request, retry, stop| {
                    request.run_reviewed(retry, || stop.load(Ordering::Acquire))
                })
                .map(|reply| Reply::Live(Box::new(reply))),
            Self::Invalid => None,
        }
    }

    pub fn allow_close(&mut self) -> bool {
        match self {
            Self::Replay(window) => window.allow_close(),
            Self::Live(live) => live.allow_close(),
            Self::Invalid => true,
        }
    }
}

struct Owner {
    role: Role,
    adapter: u32,
    executable: PathBuf,
    pin: [u8; 32],
}

impl Owner {
    fn parse(mut args: impl Iterator<Item = OsString>) -> Option<Self> {
        let (role, expected) = match args.next()?.to_str()? {
            "host" => (Role::Host, "video-encode.exe"),
            "laptop" => (Role::Laptop, "video-decode.exe"),
            _ => return None,
        };
        let index = args.next()?;
        let digits = index.to_str()?;
        if digits.len() > 10 || !digits.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        let adapter = digits.parse().ok()?;
        let executable = PathBuf::from(args.next()?);
        if !executable.is_absolute() || !executable.file_name()?.eq_ignore_ascii_case(expected) {
            return None;
        }
        let hash = args.next()?;
        let hash = hash.to_str()?;
        if args.next().is_some() || hash.len() != 64 || !hash.bytes().all(|b| b.is_ascii_hexdigit())
        {
            return None;
        }
        let mut pin = [0; 32];
        for (i, byte) in pin.iter_mut().enumerate() {
            *byte = u8::from_str_radix(&hash[2 * i..2 * i + 2], 16).ok()?;
        }
        Some(Self {
            role,
            adapter,
            executable,
            pin,
        })
    }

    fn request(&self, action: &str) -> Option<Request> {
        use Preset::*;
        let laptop = self.role == Role::Laptop;
        let (action, presenter) = match action.strip_suffix("_d3d11") {
            Some(start) if laptop => (start, Presenter::D3d11),
            Some(_) => return None,
            None => (action, Presenter::Reference),
        };
        let (preset, save_working) = match action {
            "live_balanced" => (Some(Balanced), false),
            "live_low_latency" => (Some(LowLatency), false),
            "live_high_quality" => (Some(HighQuality), false),
            "live_saved" if laptop => (None, false),
            "live_save_balanced" if laptop => (Some(Balanced), true),
            "live_save_low_latency" if laptop => (Some(LowLatency), true),
            "live_save_high_quality" if laptop => (Some(HighQuality), true),
            _ => return None,
        };
        Some(self.trial(preset, save_working, presenter))
    }

    fn trial(&self, preset: Option<Preset>, save_working: bool, presenter: Presenter) -> Request {
        Request {
            role: self.role,
            presenter,
            adapter: self.adapter,
            executable: self.executable.clone(),
            expected_sha256: self.pin,
            preset,
            save_working,
        }
    }
}

// Presenter, distinct successes, first-to-last success span in microseconds
// and optional D3D11 miss counts. Per-picture timestamps stay in the worker.
type Presentation = (&'static str, usize, Option<u64>, Option<[usize; 6]>);
// Picture exchange and arrival jitter p95 in microseconds, picture count.
type Network = (u64, Option<u64>, usize);
// Resolved request, saved, distinct pictures, payload bytes, local presentation,
// laptop interval, exchange metrics and local outgoing TCP retransmitted bytes.
type Counts = (
    &'static str,
    bool,
    usize,
    u64,
    Option<Presentation>,
    Option<u64>,
    Option<Network>,
    Option<u32>,
);
// Optional fixed codes for the observed limit, current step and last
// confirmed step. Never forward a native error or peer-supplied string.
type Observation = (Option<&'static str>, &'static str, Option<&'static str>);
type Interruption = (&'static str, &'static str, Option<Observation>);
type Snapshot = (&'static str, Option<Interruption>, Option<Counts>);
type Outcome = Result<Report, Failure>;

fn stage(stage: Stage) -> &'static str {
    match stage {
        Stage::Approval => "approval",
        Stage::Setup => "setup",
        Stage::Connection => "connection",
        Stage::Encode => "encode",
        Stage::Transfer => "transfer",
        Stage::Decode => "decode",
        Stage::Completion => "completion",
        Stage::Save => "save",
    }
}

fn snapshot(role: Role, outcome: Outcome) -> Snapshot {
    let report = match outcome {
        Ok(report) => report,
        Err(Failure::At(at)) => return ("failed", Some((stage(at), "none", None)), None),
        Err(Failure::Timeout(at)) => return ("timeout", Some((stage(at), "none", None)), None),
        Err(Failure::Interrupted(observation)) => {
            let at = stage(observation.step.stage());
            let detail = (
                observation.limit.map(Limit::code),
                observation.step.code(),
                observation.last.map(Step::code),
            );
            let reason = if observation.limit.is_some() {
                "timeout"
            } else {
                "failed"
            };
            return (reason, Some((at, "none", Some(detail))), None);
        }
        Err(Failure::D3d11Unavailable) => return ("d3d11_unavailable", None, None),
        Err(Failure::D3d11DeviceLost) => return ("d3d11_device_lost", None, None),
        Err(Failure::ViewerClosed) => return ("viewer", None, None),
        Err(Failure::Cancelled) => return ("cancelled", None, None),
        Err(Failure::Cleanup) => return ("cleanup", None, None),
    };
    let frames = &report.frames;
    let payload = frames.iter().map(|f| u64::from(f.bytes)).sum();
    let presentation = (role == Role::Laptop).then(|| {
        let (presenter, misses) = match report.presenter {
            Presenter::Reference => ("gdi", None),
            Presenter::D3d11 => (
                "d3d11",
                report.gpu_misses.map(|m| {
                    [
                        m.readiness,
                        m.busy,
                        m.occluded,
                        m.hidden,
                        m.superseded,
                        m.other,
                    ]
                }),
            ),
        };
        // The decoder validates timestamp order. Ignore missed pictures at
        // either end and require two successes with a positive time span.
        let mut stamps = frames.iter().filter_map(|f| f.paint_us);
        let count = stamps.clone().count();
        let span = stamps
            .next()
            .zip(stamps.next_back())
            .and_then(|(first, last)| last.checked_sub(first))
            .filter(|us| (1..=120_000_000).contains(us));
        (presenter, count, span, misses)
    });
    // PRE precedes codec work and POST follows decoder drain. Keep the
    // denominator in one clock domain. No estimates from requested cadence.
    let timing = &report.timing;
    let elapsed = (|| {
        let ticks = timing
            .probes
            .last()?
            .c2
            .checked_sub(timing.probes.first()?.c2)?;
        let us = (u128::from(ticks) * 1_000_000).checked_div(timing.laptop_hz.into())?;
        (1..=120_000_000).contains(&us).then_some(us as u64)
    })();
    let network = report
        .network_metrics()
        .filter(|m| m.exchange_p95_us <= 120_000_000 && m.jitter_p95_us.unwrap_or(0) <= 120_000_000)
        .map(|m| (m.exchange_p95_us, m.jitter_p95_us, m.samples));
    (
        "complete",
        None,
        Some((
            report.preset.name(),
            report.saved,
            frames.len(),
            payload,
            presentation,
            elapsed,
            network,
            report.retransmitted_bytes,
        )),
    )
}

pub struct Live {
    owner: Owner,
    state: State,
}

enum State {
    Ready,
    Running(Arc<AtomicBool>, JoinHandle<(Snapshot, Recovery)>),
    Ended(Box<Snapshot>, Recovery),
    Closed,
}

impl Live {
    // All transitions are serialized by the shell lock. The worker never
    // takes that lock. Request::run_reviewed owns the codec and I/O threads.
    fn command(
        &mut self,
        action: &str,
        run: impl FnOnce(Request, Option<Retry>, Arc<AtomicBool>) -> (Outcome, Recovery)
        + Send
        + 'static,
    ) -> Option<Snapshot> {
        match action {
            "live_status" => return Some(self.status()),
            "live_stop" => match &self.state {
                State::Running(stop, _) => stop.store(true, Ordering::Release),
                // Stop can overtake Start or Retry. Close the window to
                // launches so a delayed retry cannot consume a later pin.
                State::Ready | State::Ended(_, Recovery::Review(_)) => self.state = State::Closed,
                _ => (),
            },
            "live_clear" => {
                if let State::Ended(reply, _) = &self.state
                    && reply.0 != "cleanup"
                {
                    self.state = State::Ready;
                }
            }
            _ => {
                let (request, retry) = if matches!(action, "live_retry" | "live_retry_saved") {
                    let State::Ended(_, Recovery::Review(pin)) = &self.state else {
                        return None;
                    };
                    let preset = match action {
                        "live_retry" if pin.can_repeat() => pin.requested(),
                        "live_retry_saved" if pin.can_restore() => None,
                        _ => return None,
                    };
                    // Consume the original pin before launching. No new Start
                    // or delayed retry can use it again, even if spawn fails.
                    let State::Ended(_, Recovery::Review(pin)) =
                        std::mem::replace(&mut self.state, State::Closed)
                    else {
                        unreachable!()
                    };
                    (self.owner.trial(preset, false, pin.presenter()), Some(pin))
                } else {
                    let request = self.owner.request(action)?;
                    if !matches!(self.state, State::Ready) {
                        return Some(self.status());
                    }
                    (request, None)
                };
                let stop = Arc::new(AtomicBool::new(false));
                let signal = Arc::clone(&stop);
                let role = request.role;
                self.state = match thread::Builder::new().spawn(move || {
                    let (result, recovery) = run(request, retry, signal);
                    (snapshot(role, result), recovery)
                }) {
                    Ok(worker) => State::Running(stop, worker),
                    Err(_) => State::Ended(Box::new(("launch", None, None)), Recovery::None),
                };
            }
        }
        Some(self.status())
    }

    fn status(&mut self) -> Snapshot {
        match &self.state {
            State::Ready => ("idle", None, None),
            State::Closed => ("halted", None, None),
            State::Ended(reply, recovery) => {
                let mut reply = **reply;
                if let Some((_, hint, _)) = &mut reply.1 {
                    *hint = match recovery {
                        Recovery::None => "none",
                        Recovery::Revoked => "revoked",
                        Recovery::Unverified => "unverified",
                        Recovery::Review(pin) if pin.can_repeat() => "retry",
                        Recovery::Review(_) => "saved",
                    };
                }
                reply
            }
            State::Running(stop, worker) if !worker.is_finished() => {
                let label = if stop.load(Ordering::Acquire) {
                    "stopping"
                } else {
                    "running"
                };
                (label, None, None)
            }
            State::Running(_, _) => {
                let State::Running(stop, worker) =
                    std::mem::replace(&mut self.state, State::Closed)
                else {
                    unreachable!()
                };
                let (result, mut recovery) = worker
                    .join()
                    .unwrap_or((("cleanup", None, None), Recovery::None));
                if stop.load(Ordering::Acquire) && matches!(recovery, Recovery::Review(_)) {
                    recovery = Recovery::None;
                }
                self.state = State::Ended(Box::new(result), recovery);
                self.status()
            }
        }
    }

    fn allow_close(&mut self) -> bool {
        if let State::Running(stop, _) = &self.state {
            stop.store(true, Ordering::Release);
            self.status();
            return false;
        }
        self.state = State::Closed;
        true
    }
}

#[cfg(test)]
#[path = "tests.rs"]
mod tests;
