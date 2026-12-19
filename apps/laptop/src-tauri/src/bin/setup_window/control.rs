//! The native launch fixes both the trial and the commands that window accepts.
//! No path, pin, peer, raw error, unvalidated event or frame content crosses the bridge.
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

#[path = "desktop.rs"]
mod desktop;
pub use desktop::DesktopReply;
#[cfg(windows)]
pub use desktop::History;
pub(crate) use desktop::reports::export;
#[path = "home.rs"]
mod home;
use home::Home;

pub enum Controller {
    Replay(launcher::Window),
    Live(Live),
    Home(Home),
    Invalid,
}

pub enum Reply {
    Export(
        Role,
        fn(Role) -> stream_io_native_session::Result<desktop::reports::Export>,
    ),
    Replay(launcher::Snapshot),
    Live(Box<Snapshot>),
    Home(&'static str),
    Desktop(DesktopReply, Option<Box<desktop::History>>),
}

impl Controller {
    pub fn new(mut args: impl Iterator<Item = OsString>) -> Self {
        let home = match args.next().as_ref().and_then(|mode| mode.to_str()) {
            Some("--home") => true,
            Some("--live") => false,
            // The replay supervisor validates its own native arguments.
            _ => return Self::Replay(launcher::Window::default()),
        };
        let Some(owner) = Owner::parse(args, home) else {
            return Self::Invalid;
        };
        let live = Live {
            owner,
            state: State::Ready,
        };
        if home {
            Self::Home(Home::new(live))
        } else {
            Self::Live(live)
        }
    }

    pub fn title(&self) -> &'static str {
        if matches!(self, Self::Home(_)) {
            "Stream I/O"
        } else {
            "Stream I/O · Setup test"
        }
    }

    // Only constants. The script selects the page, never the native authority.
    pub fn initialization(&self) -> &'static str {
        match self {
            Self::Replay(_) => "",
            Self::Live(live) if live.owner.role == Role::Host => "window.__SETUP_LIVE__ = 'host';",
            Self::Live(_) => "window.__SETUP_LIVE__ = 'laptop';",
            Self::Home(home) => home.initialization(),
            Self::Invalid => "window.__SETUP_LIVE__ = 'invalid';",
        }
    }

    pub fn command(&mut self, action: &str) -> Option<Reply> {
        match self {
            Self::Replay(window) => window.command(action).map(Reply::Replay),
            Self::Live(live) => live
                .command(action, reviewed)
                .map(|reply| Reply::Live(Box::new(reply))),
            Self::Home(home) => home.command(action),
            Self::Invalid => None,
        }
    }

    pub fn allow_close(&mut self) -> bool {
        match self {
            Self::Replay(window) => window.allow_close(),
            Self::Live(live) => live.allow_close(),
            Self::Home(home) => home.allow_close(),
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
    fn parse(mut args: impl Iterator<Item = OsString>, home: bool) -> Option<Self> {
        let (role, expected, adapter) = parse_identity(&mut args, home)?;
        let executable = parse_executable(args.next()?, expected)?;
        let pin = parse_pin(args.next()?.to_str()?)?;
        if args.next().is_some() {
            return None;
        }
        Some(Self {
            role,
            adapter,
            executable,
            pin,
        })
    }

    fn request(&self, action: &str) -> Option<Request> {
        let laptop = self.role == Role::Laptop;
        let (action, presenter) = match action.strip_suffix("_d3d11") {
            Some(start) if laptop => (start, Presenter::D3d11),
            Some(_) => return None,
            None => (action, Presenter::Reference),
        };
        let (preset, save_working) = request_preset(action, laptop)?;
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

fn parse_identity(
    args: &mut impl Iterator<Item = OsString>,
    home: bool,
) -> Option<(Role, &'static str, u32)> {
    let (role, expected) = parse_role(args.next()?.to_str()?)?;
    let adapter = parse_adapter(args.next()?.to_str()?, home)?;
    Some((role, expected, adapter))
}

fn parse_role(value: &str) -> Option<(Role, &'static str)> {
    match value {
        "host" => Some((Role::Host, "video-encode.exe")),
        "laptop" => Some((Role::Laptop, "video-decode.exe")),
        _ => None,
    }
}

fn parse_executable(value: OsString, expected: &str) -> Option<PathBuf> {
    let executable = PathBuf::from(value);
    (executable.is_absolute() && executable.file_name()?.eq_ignore_ascii_case(expected))
        .then_some(executable)
}

fn parse_adapter(digits: &str, home: bool) -> Option<u32> {
    if (home && digits != "0") || digits.len() > 10 || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    digits.parse().ok()
}

fn request_preset(action: &str, laptop: bool) -> Option<(Option<Preset>, bool)> {
    use Preset::*;
    Some(match action {
        "live_balanced" => (Some(Balanced), false),
        "live_low_latency" => (Some(LowLatency), false),
        "live_high_quality" => (Some(HighQuality), false),
        _ if laptop => return laptop_preset(action),
        _ => return None,
    })
}

fn laptop_preset(action: &str) -> Option<(Option<Preset>, bool)> {
    use Preset::*;
    Some(match action {
        "live_saved" => (None, false),
        "live_save_balanced" => (Some(Balanced), true),
        "live_save_low_latency" => (Some(LowLatency), true),
        "live_save_high_quality" => (Some(HighQuality), true),
        _ => return None,
    })
}

fn parse_pin(hash: &str) -> Option<[u8; 32]> {
    if hash.len() != 64 || !hash.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let mut pin = [0; 32];
    for (i, byte) in pin.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&hash[2 * i..2 * i + 2], 16).ok()?;
    }
    Some(pin)
}

fn ordinal(digits: &str) -> Option<u32> {
    match digits.as_bytes() {
        [d @ b'0'..=b'9'] => Some((d - b'0').into()),
        [b'1', d @ b'0'..=b'5'] => Some((10 + (d - b'0')).into()),
        _ => None,
    }
}

// Wait p95 (us), expired, wake limit, matched presents, valid intervals
// and p95 refresh periods. No raw display counters cross the bridge.
type Dxgi = (u64, usize, usize, usize, usize, u32);
// Presenter, distinct successes, active span (us), miss counts, gap p95
// (us) and optional DXGI evidence. Timestamps stay in the worker.
type Presentation = (
    &'static str,
    usize,
    Option<u64>,
    Option<[usize; 6]>,
    Option<u64>,
    Option<Dxgi>,
);
// Exchange, jitter, picture count, handoff, send and arrival gaps.
// All timings are p95 in microseconds.
type Network = (u64, Option<u64>, usize, u64, Option<u64>, Option<u64>);
// Resolved request, saved, distinct pictures, payload bytes, local presentation,
// laptop interval, exchange metrics, local TCP retransmitted bytes and RTT
// snapshot (us), local codec engine samples and active subset.
type Counts = (
    &'static str,
    bool,
    usize,
    u64,
    Option<Presentation>,
    Option<u64>,
    Option<Network>,
    Option<u32>,
    Option<u32>,
    Option<(usize, usize)>,
);
// Optional fixed codes for the observed limit, current step and last
// confirmed step. Never forward a native error or peer-supplied string.
type Observation = (Option<&'static str>, &'static str, Option<&'static str>);
type Interruption = (&'static str, &'static str, Option<Observation>);
type Snapshot = (&'static str, Option<Interruption>, Option<Counts>);
type Outcome = Result<Report, Failure>;

fn reviewed(request: Request, retry: Option<Retry>, stop: Arc<AtomicBool>) -> (Outcome, Recovery) {
    request.run_reviewed(retry, || stop.load(Ordering::Acquire))
}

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

const MAX_INTERVAL_US: u64 = 120_000_000;

fn presentation(report: &Report) -> Presentation {
    let (presenter, misses, dxgi) = match report.presenter {
        Presenter::Reference => ("gdi", None, None),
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
            report.presentation_stats.map(|s| {
                (
                    s.wait_p95_us,
                    s.expired,
                    s.wake_limit,
                    s.observed,
                    s.intervals,
                    s.refresh_p95,
                )
            }),
        ),
    };
    // The decoder validates nondecreasing markers. Skip misses, retaining
    // their elapsed time in the gap between adjacent successes.
    let mut stamps = report.frames.iter().filter_map(|f| f.paint_us);
    let count = stamps.clone().count();
    let mut gaps = Vec::with_capacity(count.saturating_sub(1));
    let mut span = None;
    if let Some(first) = stamps.next() {
        let mut last = first;
        for stamp in stamps {
            gaps.push(stamp - last);
            last = stamp;
        }
        span = Some(last - first).filter(|us| (1..=MAX_INTERVAL_US).contains(us));
    }
    // Nearest rank ceil(0.95 n), including coincident markers.
    let n = gaps.len();
    let gap = (n - n / 20)
        .checked_sub(1)
        .map(|index| *gaps.select_nth_unstable(index).1)
        .filter(|&us| us <= MAX_INTERVAL_US);
    (presenter, count, span, misses, gap, dxgi)
}

fn snapshot(role: Role, outcome: Outcome) -> Snapshot {
    let report = match outcome {
        Ok(report) => report,
        Err(failure) => return failure_snapshot(failure),
    };
    let frames = &report.frames;
    let payload = frames.iter().map(|f| u64::from(f.bytes)).sum();
    let presentation = (role == Role::Laptop).then(|| presentation(&report));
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
        (1..=u128::from(MAX_INTERVAL_US))
            .contains(&us)
            .then_some(us as u64)
    })();
    let network = report
        .network_metrics()
        .filter(|m| {
            [
                Some(m.exchange_p95_us),
                m.jitter_p95_us,
                Some(m.handoff_p95_us),
                m.send_gap_p95_us,
                m.arrival_gap_p95_us,
            ]
            .into_iter()
            .flatten()
            .all(|us| us <= MAX_INTERVAL_US)
        })
        .map(|m| {
            (
                m.exchange_p95_us,
                m.jitter_p95_us,
                m.samples,
                m.handoff_p95_us,
                m.send_gap_p95_us,
                m.arrival_gap_p95_us,
            )
        });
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
            report.tcp_rtt_us,
            report.engine_activity.map(|a| (a.samples, a.active)),
        )),
    )
}

fn failure_snapshot(failure: Failure) -> Snapshot {
    match failure {
        Failure::At(at) => ("failed", Some((stage(at), "none", None)), None),
        // A desktop share cannot be retried through the synthetic test.
        Failure::DesktopEncode { .. } => ("failed", Some(("encode", "none", None)), None),
        Failure::HostDiscoveryPortInUse => ("failed", Some(("connection", "none", None)), None),
        Failure::Timeout(at) => ("timeout", Some((stage(at), "none", None)), None),
        Failure::Interrupted(observation) => {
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
            (reason, Some((at, "none", Some(detail))), None)
        }
        Failure::D3d11Unavailable => ("d3d11_unavailable", None, None),
        Failure::D3d11DeviceLost => ("d3d11_device_lost", None, None),
        Failure::ViewerClosed => ("viewer", None, None),
        Failure::Cancelled => ("cancelled", None, None),
        Failure::Cleanup => ("cleanup", None, None),
    }
}

fn ended_status(reply: &Snapshot, recovery: &Recovery) -> Snapshot {
    let mut reply = *reply;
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
            "live_stop" => self.stop(),
            "live_clear" => {
                if let State::Ended(reply, _) = &self.state
                    && reply.0 != "cleanup"
                {
                    self.state = State::Ready;
                }
            }
            _ => {
                if !matches!(action, "live_retry" | "live_retry_saved")
                    && self.owner.request(action).is_some()
                    && !matches!(self.state, State::Ready)
                {
                    return Some(self.status());
                }
                let (request, retry) = self.launch_request(action)?;
                self.start(request, retry, run);
            }
        }
        Some(self.status())
    }

    fn stop(&mut self) {
        match &self.state {
            State::Running(stop, _) => stop.store(true, Ordering::Release),
            // Stop can overtake Start or Retry; prevent delayed launches.
            State::Ready | State::Ended(_, Recovery::Review(_)) => self.state = State::Closed,
            _ => (),
        }
    }

    fn start(
        &mut self,
        request: Request,
        retry: Option<Retry>,
        run: impl FnOnce(Request, Option<Retry>, Arc<AtomicBool>) -> (Outcome, Recovery)
        + Send
        + 'static,
    ) {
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

    fn launch_request(&mut self, action: &str) -> Option<(Request, Option<Retry>)> {
        if matches!(action, "live_retry" | "live_retry_saved") {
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
            Some((self.owner.trial(preset, false, pin.presenter()), Some(pin)))
        } else {
            let request = self.owner.request(action)?;
            if !matches!(self.state, State::Ready) {
                return None;
            }
            Some((request, None))
        }
    }

    fn status(&mut self) -> Snapshot {
        match &self.state {
            State::Ready => ("idle", None, None),
            State::Closed => ("halted", None, None),
            State::Ended(reply, recovery) => ended_status(reply, recovery),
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
