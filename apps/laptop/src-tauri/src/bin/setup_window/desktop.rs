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
    DisplayChoice, EncoderObservation, Endpoint, Share, ShareLength, TestRate,
    TransportMeasurements, list_displays,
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Profile {
    P1080,
    P1440,
    P1440_120,
    P1600_120,
    P1800_120,
}

impl Profile {
    fn height_and_fps(self) -> (u32, u32) {
        match self {
            Self::P1080 => (1080, 60),
            Self::P1440 => (1440, 60),
            Self::P1440_120 => (1440, 120),
            Self::P1600_120 => (1600, 120),
            Self::P1800_120 => (1800, 120),
        }
    }
}

struct Selection {
    collect: bool,
    profile: Profile,
    length: ShareLength,
    override_mbps: Option<u32>,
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
            "desktop_test_60" if role == Role::Laptop => {
                Some(Self::Test(0, Some(TestRate::Standard)))
            }
            "desktop_test_120" if role == Role::Laptop => Some(Self::Test(0, Some(TestRate::High))),
            name if role == Role::Host && name.starts_with("desktop_allow_") => Some(Self::Test(
                ordinal(name.strip_prefix("desktop_allow_")?)?,
                None,
            )),
            _ => {
                let command = name.strip_prefix("desktop_")?;
                let collect = command.starts_with("collect_");
                let command = command.strip_prefix("collect_").unwrap_or(command);
                let (override_mbps, start) = match command.split_once('_') {
                    Some(("b120", start)) => (Some(120), start),
                    Some(("b240", start)) => (Some(240), start),
                    _ => (None, command),
                };
                let (start, digits) = start.rsplit_once('_')?;
                let (profile, mode) = match start.rsplit_once('_') {
                    None => (Profile::P1080, start),
                    Some(("1440", mode)) => (Profile::P1440, mode),
                    Some(("1440_120", mode)) => (Profile::P1440_120, mode),
                    Some(("1600_120", mode)) => (Profile::P1600_120, mode),
                    Some(("1800_120", mode)) => (Profile::P1800_120, mode),
                    _ => return None,
                };
                let length = match mode {
                    "trial" => ShareLength::Trial,
                    "session" => ShareLength::UpTo65Minutes,
                    _ => return None,
                };
                let n = ordinal(digits)?;
                let selection = Selection {
                    collect,
                    profile,
                    length,
                    override_mbps,
                };
                (role == Role::Host || n == 0).then_some(Self::Start(selection, n))
            }
        }
    }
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

fn counts(
    role: Role,
    profile: Profile,
    length: ShareLength,
    report: Report,
    elapsed: Duration,
    transport: &TransportMeasurements,
) -> Counts {
    // The native wire validator enforces distinct, increasing ticks inside
    // the selected budget. Paint markers are not physical refresh evidence.
    let ticks = match profile {
        Profile::P1080 | Profile::P1440 => length.ticks(),
        Profile::P1440_120 | Profile::P1600_120 | Profile::P1800_120 => length.ticks_120(),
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
            profile.height_and_fps().1 == 120,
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
        Failure::ViewerClosed => State("viewer"),
        Failure::HostDiscoveryPortInUse => Failed("failed", "host_discovery_port_in_use"),
        Failure::At(at) => Failed("failed", stage(at)),
        Failure::Timeout(at) => Failed("timeout", stage(at)),
        Failure::DesktopEncode {
            streaming,
            observation,
        } => {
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

impl Desktop {
    pub(super) fn installed(owner: &Owner) -> Option<Self> {
        // Packaging checks that all eleven ASCII pins survived release optimization.
        // Neither the runtime environment nor the supplied motion pin grants
        // access to any other desktop executable.
        let pins = Pins {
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
        };
        Self::package(
            owner,
            &std::env::current_exe().ok()?,
            std::hint::black_box(pins),
        )
    }

    fn package(owner: &Owner, window: &Path, pins: Pins<'_>) -> Option<Self> {
        if !window.is_absolute()
            || !window
                .file_name()?
                .eq_ignore_ascii_case("stream-io-setup-window.exe")
        {
            return None;
        }
        let folder = window.parent()?;
        // A repeated digest could substitute a different profile or
        // allow a desktop encoder to run as the synthetic motion helper.
        let mut seen = std::collections::HashSet::new();
        let mut unique_pin = |raw| {
            let pin = parse_pin(raw)?;
            seen.insert(pin).then_some(pin)
        };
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
            _ => self
                .start(action, &live.owner, status, Job::execute)
                .map(|reply| (reply, None)),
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
            Action::Sync => Job::Sync(role),
            Action::List => Job::List(self.p1080.executable.clone(), self.p1080.pin, owner.adapter),
            Action::Test(index, rate) => {
                let endpoint = match (role, rate) {
                    (Role::Host, None) => {
                        let display = std::mem::take(displays).into_iter().nth(index as usize)?;
                        if (display.width, display.height) != (2560, 1440) {
                            return None;
                        }
                        Endpoint::Host(display.endpoint)
                    }
                    (Role::Laptop, Some(_)) if index == 0 => Endpoint::Laptop(owner.adapter),
                    _ => return None,
                };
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
                let profile = selection.profile;
                let endpoint = match role {
                    Role::Host => {
                        // Keep the original inventory order across profiles.
                        // The native helper rechecks this before capture.
                        let display = std::mem::take(displays).into_iter().nth(index as usize)?;
                        if profile != Profile::P1080
                            && (display.width, display.height) != (2560, 1440)
                        {
                            return None;
                        }
                        Endpoint::Host(display.endpoint)
                    }
                    Role::Laptop => Endpoint::Laptop(owner.adapter),
                };
                let codec = match profile {
                    Profile::P1080 => &self.p1080,
                    Profile::P1440 => &self.p1440,
                    Profile::P1440_120 => &self.p1440_120,
                    Profile::P1600_120 => &self.p1600_120,
                    Profile::P1800_120 => &self.p1800_120,
                };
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
