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
    time::Duration,
};
use stream_io_native_session::live::{
    DesktopProfile as Profile, DesktopSelection, DisplayChoice, EncoderObservation, Endpoint,
    Share, ShareLength, TestRate, TransportMeasurements, list_displays,
};

#[path = "desktop_metrics.rs"]
mod metrics;
#[path = "reports.rs"]
pub(super) mod reports;
#[path = "desktop_worker.rs"]
mod worker;

#[derive(Debug, Default, PartialEq, Eq)]
struct Counts {
    seconds: u32,
    pictures: usize,
    unused_ticks: usize,
    paints: Option<usize>,
    elapsed_ms: u64,
    payload_bytes: u64,
    longest_skip: u32,
    metrics: metrics::Metrics,
}

// IPC and persisted v1 reports share this positional layout.
type CountsV1 = (
    u32,
    usize,
    usize,
    Option<usize>,
    u64,
    u64,
    u32,
    metrics::MetricsV1,
);

impl Counts {
    fn into_v1(self) -> CountsV1 {
        (
            self.seconds,
            self.pictures,
            self.unused_ticks,
            self.paints,
            self.elapsed_ms,
            self.payload_bytes,
            self.longest_skip,
            self.metrics.into_v1(),
        )
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum DesktopReply {
    State(&'static str),
    Failed(&'static str, &'static str),
    Encode(&'static str, bool, &'static str),
    Listed(Vec<[u32; 3]>),
    Complete(Box<CountsV1>),
}

struct Selection {
    collect: bool,
    settings: DesktopSelection,
    length: ShareLength,
}

enum Action {
    Sync,
    List,
    Start(Selection, u32),
    Test(u32, Option<TestRate>),
    Poll,
    Stop,
}

impl Action {
    fn parse(name: &str, role: Role) -> Option<Self> {
        match name {
            "desktop_status" => Some(Self::Poll),
            "desktop_sync" => Some(Self::Sync),
            "desktop_stop" => Some(Self::Stop),
            "desktop_list" if role == Role::Host => Some(Self::List),
            _ if name.starts_with("desktop_test_") || name.starts_with("desktop_allow_") => {
                Self::parse_test(name, role)
            }
            _ => Self::parse_start(name, role),
        }
    }

    fn parse_test(name: &str, role: Role) -> Option<Self> {
        match name {
            "desktop_test_60" if role == Role::Laptop => {
                Some(Self::Test(0, Some(TestRate::Standard)))
            }
            "desktop_test_120" if role == Role::Laptop => Some(Self::Test(0, Some(TestRate::High))),
            name if role == Role::Host && name.starts_with("desktop_allow_") => Some(Self::Test(
                ordinal(name.strip_prefix("desktop_allow_")?)?,
                None,
            )),
            _ => None,
        }
    }

    fn parse_start(name: &str, role: Role) -> Option<Self> {
        let command = name.strip_prefix("desktop_")?;
        let collect = command.starts_with("collect_");
        let command = command.strip_prefix("collect_").unwrap_or(command);
        let (override_mbps, start) = match command.split_once('_') {
            Some(("b120", start)) => (Some(120), start),
            Some(("b240", start)) => (Some(240), start),
            _ => (None, command),
        };
        let (start, digits) = start.rsplit_once('_')?;
        let (profile, mode) = parse_profile(start)?;
        let length = parse_length(mode)?;
        let n = ordinal(digits)?;
        let selection = Selection {
            collect,
            settings: DesktopSelection::new(profile, override_mbps).ok()?,
            length,
        };
        (role == Role::Host || n == 0).then_some(Self::Start(selection, n))
    }
}

fn parse_length(mode: &str) -> Option<ShareLength> {
    match mode {
        "1m" => Some(ShareLength::OneMinute),
        "5m" => Some(ShareLength::FiveMinutes),
        "15m" => Some(ShareLength::FifteenMinutes),
        "60m" => Some(ShareLength::SixtyMinutes),
        _ => None,
    }
}

fn parse_profile(start: &str) -> Option<(Profile, &str)> {
    Some(match start.rsplit_once('_') {
        None => (Profile::P1080, start),
        Some(("1440", mode)) => (Profile::P1440, mode),
        Some(("1440_120", mode)) => (Profile::H1440, mode),
        Some(("1600_120", mode)) => (Profile::H1600, mode),
        Some(("1800_120", mode)) => (Profile::H1800, mode),
        _ => return None,
    })
}

enum Job {
    Sync(Role),
    List(PathBuf, [u8; 32], u32),
    Share(Share, Selection),
    Series(Share, Option<TestRate>, Codec, u32),
}

// Local observations only. An empty trace is valid on early interruption.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct History {
    observed: u32,
    summary: (u32, u64, u32, u32, u32, u32, u32),
    events: Vec<(u8, u32, u32, u32)>,
    capture_gap: metrics::Stage,
    paint_span_us: Option<u64>,
    maxima: Vec<(u8, u32, u32, u32)>,
    collection: Option<&'static str>,
}

impl serde::Serialize for History {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        (
            self.observed,
            self.summary,
            &self.events,
            self.capture_gap,
            self.paint_span_us,
            &self.maxima,
            self.collection,
        )
            .serialize(serializer)
    }
}

type Response = (DesktopReply, Option<Box<History>>);

enum Output {
    Synced(&'static str),
    Inventory(Vec<DisplayChoice>),
    Result(DesktopReply, Box<History>),
}

impl Job {
    fn execute(self, stop: &AtomicBool) -> Result<Output, Failure> {
        match self {
            Self::Sync(role) => Ok(Output::Synced(reports::recover(role, || {
                stop.load(Ordering::Acquire)
            }))),
            Self::List(path, pin, adapter) => {
                list_displays(&path, pin, adapter).map(Output::Inventory)
            }
            Self::Share(share, selection) => {
                Ok(worker::attempt(share, selection, None, stop).into_output())
            }
            Self::Series(share, rate, inventory, adapter) => {
                worker::series(share, rate, inventory, adapter, stop)
            }
        }
    }
}

struct CompletedAttempt<'a> {
    report: Report,
    elapsed: Duration,
    transport: &'a TransportMeasurements,
}

fn counts(
    role: Role,
    profile: Profile,
    length: ShareLength,
    attempt: CompletedAttempt<'_>,
) -> Counts {
    let CompletedAttempt {
        report,
        elapsed,
        transport,
    } = attempt;
    // The native wire validator enforces distinct, increasing ticks inside
    // the selected budget. Paint markers are not physical refresh evidence.
    let high_rate = profile.height_and_fps().1 == 120;
    let ticks = if high_rate {
        length.ticks_120()
    } else {
        length.ticks()
    };
    let pictures = report.frames.len();
    let payload_bytes = report.frames.iter().map(|f| u64::from(f.bytes)).sum();
    // Trailing ticks count toward the budget but have no following picture.
    // Reverse iteration makes max_by_key retain the earliest tie.
    let (longest_skip, skip_end) = report
        .frames
        .windows(2)
        .rev()
        .map(|pair| (pair[1].tick - pair[0].tick - 1, pair[1].tick))
        .max_by_key(|&(skip, _)| skip)
        .unwrap_or_default();
    let paints = (role == Role::Laptop).then(|| {
        report
            .frames
            .iter()
            .filter(|f| f.paint_us.is_some())
            .count()
    });
    Counts {
        seconds: length.seconds(),
        pictures,
        unused_ticks: ticks as usize - pictures,
        paints,
        elapsed_ms: elapsed.as_millis() as u64,
        payload_bytes,
        longest_skip,
        metrics: metrics::desktop(
            role,
            &report,
            high_rate,
            transport,
            (longest_skip > 0).then_some(skip_end),
        ),
    }
}

fn failed(reason: Failure, listing: bool) -> DesktopReply {
    use DesktopReply::{Failed, State};
    match reason {
        Failure::Cleanup => State("cleanup"),
        Failure::Cancelled => State("cancelled"),
        Failure::At(Stage::Approval) => Failed("failed", "approval"),
        _ if listing => State("list_failed"),
        reason => failed_attempt(reason),
    }
}

fn failed_attempt(reason: Failure) -> DesktopReply {
    use DesktopReply::{Failed, State};
    match reason {
        Failure::Cleanup => State("cleanup"),
        Failure::Cancelled => State("cancelled"),
        Failure::ViewerClosed => State("viewer"),
        Failure::HostDiscoveryPortInUse => Failed("failed", "host_discovery_port_in_use"),
        Failure::At(at) => Failed("failed", stage(at)),
        Failure::Timeout(at) => Failed("timeout", stage(at)),
        Failure::DesktopEncode {
            streaming,
            observation,
        } => encode_failure(streaming, observation),
        Failure::Interrupted(obs) => Failed(
            interruption_status(obs.limit.is_some()),
            stage(obs.step.stage()),
        ),
        Failure::D3d11Unavailable | Failure::D3d11DeviceLost => State("unavailable"),
    }
}

fn interruption_status(timed_out: bool) -> &'static str {
    if timed_out { "timeout" } else { "failed" }
}

fn encode_failure(streaming: bool, observation: EncoderObservation) -> DesktopReply {
    use EncoderObservation::*;
    let detail = match observation {
        Deadline(limit) => return DesktopReply::Encode("timeout", streaming, limit.code()),
        ExitError => "exit_error",
        ExitUsage => "exit_usage",
        ExitUnsupported => "exit_unsupported",
        ExitMismatch => "exit_mismatch",
        ExitOther => "exit_other",
        Interrupted => "interrupted",
    };
    DesktopReply::Encode("failed", streaming, detail)
}

fn test_endpoint(
    role: Role,
    rate: Option<TestRate>,
    index: u32,
    adapter: u32,
    displays: &mut Vec<DisplayChoice>,
) -> Option<Endpoint> {
    match (role, rate) {
        (Role::Host, None) => {
            let display = std::mem::take(displays).into_iter().nth(index as usize)?;
            if (display.width, display.height) != (2560, 1440) {
                return None;
            }
            Some(Endpoint::Host(display.endpoint))
        }
        (Role::Laptop, Some(_)) if index == 0 => Some(Endpoint::Laptop(adapter)),
        _ => None,
    }
}

fn share_endpoint(
    role: Role,
    profile: Profile,
    index: u32,
    adapter: u32,
    displays: &mut Vec<DisplayChoice>,
) -> Option<Endpoint> {
    match role {
        Role::Host => {
            // Preserve inventory order and let the native helper recheck capture.
            let display = std::mem::take(displays).into_iter().nth(index as usize)?;
            if profile != Profile::P1080 && (display.width, display.height) != (2560, 1440) {
                return None;
            }
            Some(Endpoint::Host(display.endpoint))
        }
        Role::Laptop => Some(Endpoint::Laptop(adapter)),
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

#[derive(Clone)]
struct Codec {
    executable: PathBuf,
    pin: [u8; 32],
}

#[derive(Clone, Copy)]
struct Pins<'a> {
    motion_host: &'a str,
    // (host encoder, laptop decoder) for each view-only profile.
    p1080: (&'a str, &'a str),
    p1440: (&'a str, &'a str),
    p1440_120: (&'a str, &'a str),
    p1600_120: (&'a str, &'a str),
    p1800_120: (&'a str, &'a str),
}

/// Only an installed hardware home has this capability. The synthetic
/// worker checks its actual request (including a retry) against it.
pub(super) struct Motion {
    role: Role,
    codec: Codec,
}

impl Motion {
    pub(super) fn matches(&self, request: &super::Request) -> bool {
        request.role == self.role
            && request.executable == self.codec.executable
            && request.expected_sha256 == self.codec.pin
    }
}

pub(super) struct Desktop {
    pub(super) motion: Arc<Motion>,
    p1080: Codec,
    p1440: Codec,
    p1440_120: Codec,
    p1600_120: Codec,
    p1800_120: Codec,
    phase: Phase,
}

fn unique_pin(seen: &mut std::collections::HashSet<[u8; 32]>, raw: &str) -> Option<[u8; 32]> {
    let pin = parse_pin(raw)?;
    seen.insert(pin).then_some(pin)
}

fn package_folder(window: &Path) -> Option<&Path> {
    if !window.is_absolute()
        || !window
            .file_name()?
            .eq_ignore_ascii_case("stream-io-setup-window.exe")
    {
        return None;
    }
    window.parent()
}

fn installed_pins() -> Option<Pins<'static>> {
    Some(Pins {
        motion_host: option_env!("STREAM_IO_HOME_ENCODE_SHA256")?,
        p1080: (
            option_env!("STREAM_IO_SHARE_SHA256")?,
            option_env!("STREAM_IO_SHARE_DECODE_SHA256")?,
        ),
        p1440: (
            option_env!("STREAM_IO_SHARE_1440_SHA256")?,
            option_env!("STREAM_IO_SHARE_DECODE_1440_SHA256")?,
        ),
        p1440_120: (
            option_env!("STREAM_IO_SHARE_1440_120_SHA256")?,
            option_env!("STREAM_IO_SHARE_DECODE_1440_120_SHA256")?,
        ),
        p1600_120: (
            option_env!("STREAM_IO_SHARE_1600_120_SHA256")?,
            option_env!("STREAM_IO_SHARE_DECODE_1600_120_SHA256")?,
        ),
        p1800_120: (
            option_env!("STREAM_IO_SHARE_1800_120_SHA256")?,
            option_env!("STREAM_IO_SHARE_DECODE_1800_120_SHA256")?,
        ),
    })
}

impl Desktop {
    pub(super) fn installed(owner: &Owner) -> Option<Self> {
        // Packaging checks that all eleven ASCII pins survived release optimization.
        // Neither the runtime environment nor the supplied motion pin grants
        // access to any other desktop executable.
        let pins = installed_pins()?;
        Self::package(
            owner,
            &std::env::current_exe().ok()?,
            std::hint::black_box(pins),
        )
    }

    fn package(owner: &Owner, window: &Path, pins: Pins<'_>) -> Option<Self> {
        let folder = package_folder(window)?;
        // A repeated digest could substitute a different profile or
        // allow a desktop encoder to run as the synthetic motion helper.
        let mut seen = std::collections::HashSet::new();
        let mut unique_pin = |raw| unique_pin(&mut seen, raw);
        let motion_host = unique_pin(pins.motion_host)?;
        let mut codec = |suffix: &str, (host, laptop)| {
            let host = unique_pin(host)?;
            let laptop = unique_pin(laptop)?;
            let (program, pin) = match owner.role {
                Role::Host => ("video-share", host),
                Role::Laptop => ("video-decode", laptop),
            };
            Some(Codec {
                executable: folder.join(format!("{program}{suffix}.exe")),
                pin,
            })
        };
        let p1080 = codec("", pins.p1080)?;
        let motion = match owner.role {
            Role::Host => Codec {
                executable: folder.join("video-encode.exe"),
                pin: motion_host,
            },
            Role::Laptop => p1080.clone(),
        };
        if owner.executable != motion.executable || owner.pin != motion.pin {
            return None;
        }
        Some(Self {
            motion: Arc::new(Motion {
                role: owner.role,
                codec: motion,
            }),
            p1080,
            p1440: codec("-1440", pins.p1440)?,
            p1440_120: codec("-1440-120", pins.p1440_120)?,
            p1600_120: codec("-1600-120", pins.p1600_120)?,
            p1800_120: codec("-1800-120", pins.p1800_120)?,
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
    ) -> Option<Response> {
        let action = Action::parse(action, live.owner.role)?;
        let state = |name| Some((DesktopReply::State(name), None));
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
            Action::Stop => self.stop(),
            _ if self.busy() => state("busy"),
            _ => self
                .start(action, &live.owner, status, Job::execute)
                .map(|reply| (reply, None)),
        }
    }

    fn stop(&mut self) -> Option<Response> {
        if let Phase::Working(worker) = &self.phase {
            worker.stop.store(true, Ordering::Release);
            // Only Status consumes a result, including a cleanup failure.
            return Some((DesktopReply::State("stopping"), None));
        }
        // Stop can overtake Start; prevent delayed launches.
        self.phase = Phase::Halted;
        Some((DesktopReply::State("unavailable"), None))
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
            Action::Sync => {
                displays.clear();
                Job::Sync(role)
            }
            Action::List => {
                displays.clear();
                Job::List(self.p1080.executable.clone(), self.p1080.pin, owner.adapter)
            }
            Action::Test(index, rate) => {
                let endpoint = test_endpoint(role, rate, index, owner.adapter, displays)?;
                displays.clear();
                Job::Series(
                    Share {
                        endpoint,
                        executable: self.p1440_120.executable.clone(),
                        expected_sha256: self.p1440_120.pin,
                    },
                    rate,
                    self.p1080.clone(),
                    owner.adapter,
                )
            }
            Action::Start(selection, index) => {
                let profile = selection.settings.profile();
                let endpoint = share_endpoint(role, profile, index, owner.adapter, displays)?;
                displays.clear();
                let codec = self.profile_codec(profile);
                Job::Share(
                    Share {
                        endpoint,
                        executable: codec.executable.clone(),
                        expected_sha256: codec.pin,
                    },
                    selection,
                )
            }
            _ => return None,
        };
        self.launch(job, role, status, run)
    }

    fn profile_codec(&self, profile: Profile) -> &Codec {
        match profile {
            Profile::P1080 => &self.p1080,
            Profile::P1440 => &self.p1440,
            Profile::H1440 => &self.p1440_120,
            Profile::H1600 => &self.p1600_120,
            Profile::H1800 => &self.p1800_120,
        }
    }

    fn launch(
        &mut self,
        job: Job,
        role: Role,
        status: impl FnOnce(Role) -> &'static str + Send + 'static,
        run: impl FnOnce(Job, &AtomicBool) -> Result<Output, Failure> + Send + 'static,
    ) -> Option<DesktopReply> {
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

    fn poll(&mut self) -> Response {
        let Phase::Working(worker) = &self.phase else {
            return (DesktopReply::State("idle"), None);
        };
        let stopped = worker.stop.load(Ordering::Acquire);
        if !worker.handle.is_finished() {
            return (
                DesktopReply::State(if stopped {
                    "stopping"
                } else if worker.listing {
                    "listing"
                } else {
                    "running"
                }),
                None,
            );
        }
        let Phase::Working(worker) = std::mem::replace(&mut self.phase, Phase::Ready(Vec::new()))
        else {
            unreachable!()
        };
        self.finish_worker(worker, stopped)
    }

    fn finish_worker(&mut self, worker: Worker, stopped: bool) -> Response {
        let reply = match worker.handle.join().unwrap_or(Err(Failure::Cleanup)) {
            Err(Failure::Cleanup) => {
                self.phase = Phase::Cleanup;
                DesktopReply::State("cleanup")
            }
            // Inventory is a bounded metadata subprocess. A Stop while it
            // drains discards all choices, even if it succeeded.
            _ if stopped && worker.listing => DesktopReply::State("cancelled"),
            Err(reason) => failed(reason, worker.listing),
            Ok(Output::Synced(label)) => DesktopReply::State(label),
            Ok(Output::Result(reply, history)) => {
                if matches!(reply, DesktopReply::State("cleanup")) {
                    self.phase = Phase::Cleanup;
                }
                return (reply, Some(history));
            }
            Ok(Output::Inventory(displays)) => {
                let list = displays
                    .iter()
                    .map(|d| [d.number, d.width, d.height])
                    .collect();
                self.phase = Phase::Ready(displays);
                DesktopReply::Listed(list)
            }
        };
        (reply, None)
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
