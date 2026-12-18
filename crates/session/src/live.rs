//! Single-use synthetic trials and separately authorized display sharing.
mod approval;
mod series;
pub use series::{TestRate, TestRun};
pub mod collection;
mod decoder;
mod diagnostics;
mod engine;
mod evidence;
pub use evidence::{Cause, EncoderCategory, EncoderStage, Incident, Operation};
pub mod gameplay;
mod inventory;
mod network;
mod pending;
mod pipeline;
mod recovery;
mod share;
mod supervisor;
mod timing;
mod trace;
mod transport;
mod wire;

use self::{approval::Approved, decoder::Receipt, supervisor::Watch, wire::Stream};
use super::{
    Events, IO_TIMEOUT, Profile, Result, Role, Route, SessionId, close_client_inner,
    close_host_inner, open_client_while, open_host_while, receive, record,
};
pub use approval::{Preset, Request};
pub use diagnostics::{EncoderObservation, Interruption, Limit, Step};
pub use engine::EngineActivity;
pub use inventory::{DisplayChoice, list_displays};
pub use network::NetworkMetrics;
pub use recovery::{Recovery, Retry};
pub use share::{DesktopSelection, Display, Endpoint, Panel as DesktopProfile, Share, ShareLength};
use std::{
    io::{self, Read, Write},
    thread,
    time::{Duration, Instant},
};
pub use timing::{Probe, Timing};
pub use trace::DesktopTrace;
pub use transport::TransportMeasurements;
pub use wire::Frame;

const LISTEN: Duration = Duration::from_secs(60);

/// Local to one trial. Never negotiated over the wire or saved with a preset.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum Presenter {
    #[default]
    Reference,
    /// Opt-in DXGI presentation for synthetic laptop playback only.
    D3d11,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    Approval,
    Setup,
    Connection,
    Encode,
    Transfer,
    Decode,
    Completion,
    Save,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Failure {
    At(Stage),
    Timeout(Stage),
    Interrupted(Interruption),
    /// View-only host. Streaming means the first frame passed the local
    /// checks and SEND/HERE barrier, not that it was displayed.
    DesktopEncode {
        streaming: bool,
        observation: EncoderObservation,
    },
    Cancelled,
    ViewerClosed,
    /// The installed gaming PC could not bind its UDP discovery port.
    HostDiscoveryPortInUse,
    /// The local D3D11 test decoder explicitly reported a presenter failure.
    D3d11Unavailable,
    /// The local D3D11 test decoder confirmed device loss.
    D3d11DeviceLost,
    Cleanup,
}

/// Decoded pictures without a DXGI acceptance, counted once by local reason.
#[derive(Debug, Copy, Clone, PartialEq, Eq, Default)]
pub struct GpuMisses {
    pub readiness: usize,
    pub busy: usize,
    pub occluded: usize,
    pub hidden: usize,
    pub superseded: usize,
    pub other: usize,
}

/// Local video slot waits and matched DXGI frame statistics. Redraws
/// are excluded. Observations do not establish physical display times.
#[derive(Debug, Copy, Clone, PartialEq, Eq, Default)]
pub struct PresentationStats {
    /// Includes immediate polls.
    pub wait_p95_us: u64,
    /// Disjoint subsets of readiness misses.
    pub expired: usize,
    pub wake_limit: usize,
    /// Distinct accepted video presents matched to frame statistics.
    pub observed: usize,
    /// Valid gaps between observations in continuous statistics.
    pub intervals: usize,
    /// Gap in refresh periods. Zero only when there are no intervals.
    pub refresh_p95: u32,
}

#[derive(Debug)]
pub struct Report {
    /// Synthetic quality preference. Installed display sharing uses the
    /// independently approved profile and bitrate.
    pub preset: Preset,
    /// Interprets frame markers on the laptop. The host has no local markers
    /// and always uses Reference, independent of the laptop's selection.
    pub presenter: Presenter,
    /// Only available on the laptop after a successful D3D11 trial.
    pub gpu_misses: Option<GpuMisses>,
    /// Present with gpu_misses, even if DXGI provided no observations.
    pub presentation_stats: Option<PresentationStats>,
    /// Local synthetic codec process only. None without valid samples.
    pub engine_activity: Option<EngineActivity>,
    /// Local TCP RTT estimate at trial or window completion, when available.
    pub tcp_rtt_us: Option<u32>,
    /// Local outgoing TCP bytes retransmitted between PRE and POST snapshots.
    /// None outside synthetic trials and installed desktop windows, for
    /// unavailable samples or a counter decrease.
    pub retransmitted_bytes: Option<u32>,
    pub saved: bool,
    pub frames: Vec<Frame>,
    pub timing: Timing,
}

impl Request {
    /// Call on a dedicated native worker. Every private-LAN run uses a
    /// fresh local confirmation. Cancellation is polled after the dialog.
    pub fn run(self, cancel: impl Fn() -> bool) -> std::result::Result<Report, Failure> {
        supervisor::run(
            self.approved(approval::MotionReview::Native, &cancel)?,
            cancel,
        )
    }

    fn approved(
        self,
        review: approval::MotionReview,
        cancel: &impl Fn() -> bool,
    ) -> std::result::Result<Approved, Failure> {
        if cancel() {
            return Err(Failure::Cancelled);
        }
        let approved = self
            .approve(review)
            .map_err(|_| Failure::At(Stage::Approval))?;
        if cancel() {
            return Err(Failure::Cancelled);
        }
        Ok(approved)
    }
}

fn tcp_summary(
    before: Option<(u32, Option<u32>)>,
    after: Option<(u32, Option<u32>)>,
) -> (Option<u32>, Option<u32>) {
    let retransmitted = before
        .zip(after)
        .and_then(|(start, end)| end.0.checked_sub(start.0));
    (retransmitted, after.and_then(|sample| sample.1))
}

#[test]
fn tcp_summary_uses_only_the_final_rtt_and_checked_byte_deltas() {
    let before = Some((42, Some(99)));
    assert_eq!(tcp_summary(before, Some((42, None))), (Some(0), None));
    assert_eq!(
        tcp_summary(before, Some((1042, Some(17)))),
        (Some(1000), Some(17))
    );
    assert_eq!(tcp_summary(before, Some((0, Some(17)))), (None, Some(17)));
    assert_eq!(tcp_summary(None, before), (None, Some(99)));
    assert_eq!(tcp_summary(before, None), (None, None));
}

fn transfer(trial: Approved, watch: Watch) -> Result<(Profile, Report, TransportMeasurements)> {
    let (command, _pin) = trial.command()?;
    let opening = &trial.opening();
    let display = trial.display();
    let panel = trial.window();
    let route = if panel.is_some() {
        Route::Discovery
    } else {
        Route::Saved
    };
    let sample = |socket: &crate::DeadlineSocket| {
        if display && panel.is_none() {
            None
        } else {
            network::tcp_sample(&socket.tcp)
        }
    };
    let channels = trial.channels();
    // Bound a blocking Winsock read below the supervisor cleanup budget.
    // During the potentially much longer consent prompt we poll instead.
    let read_cap = if channels.is_some() {
        Duration::from_secs(1)
    } else {
        IO_TIMEOUT
    };
    let length = trial.length();
    let initial = if display {
        pending::FIRST
    } else {
        length.transfer()
    };
    let high_rate = panel.is_some_and(|(panel, _)| panel.fast_height().is_some());
    let bitrate = panel.map_or_else(
        || trial.preset.bps(),
        |(panel, rate)| panel.mbps(rate) * 1_000_000,
    );
    let pipelined = !display || high_rate;
    let mut stream = Stream::new(bitrate, length, high_rate);
    let mut timing = Timing::default();
    let mut transport = TransportMeasurements::default();
    let mut control = Events::Window(watch.control.clone());
    let cancelled = || watch.control.io_phase().is_err();
    let active = |profile: &Profile| !cancelled() && profile.binding() == trial.binding;
    let check = |profile: &Profile| -> Result<()> {
        if !active(profile) {
            return Err("approval changed".into());
        }
        profile.try_authorized(|| Ok(()))
    };
    watch.trace.begin(Operation::Connect);
    watch.admit()?;
    let (profile, gpu, tcp) = match trial.request.role {
        Role::Host => {
            let (profile, mut tls, id) = open_host_while(
                &trial.dir,
                LISTEN,
                opening,
                route,
                &mut control,
                Some(&mut io::stderr()),
                active,
            )?;
            check(&profile)?;
            watch.trace.identify(&id, profile.binding());
            watch.connected(&mut tls.sock, display)?;
            tls.sock.phase(initial, IO_TIMEOUT);
            watch.progress(Stage::Connection)?;
            let before = sample(&tls.sock);
            watch.trace.tcp_before(before);
            watch.trace.begin(Operation::Greeting);
            timing.exchange(&profile, &mut tls, &id, (b"PRE1", &[]), None, None)?;
            watch.progress(Stage::Encode)?;
            watch.trace.begin(Operation::StartHelper);
            let mut pipes = profile.try_authorized(|| watch.start(command))?;
            let mut pipe = pipes.output;
            if display {
                // A short identifier for the owner's window. Authentication
                // already checked the complete DER. Keep the parent pipe open
                // through encoder exit so a lost supervisor stops capture.
                let input = pipes.input.as_mut().ok_or("missing owner pipe")?;
                profile.try_authorized(|| {
                    writeln!(input, "{} {}", trial.greeting(), share::peer_hint(&profile))?;
                    input.flush()?;
                    Ok(())
                })?;
                watch.trace.begin(Operation::DisplayBarrier);
                pending::host(&watch, &profile, &mut tls, &id, || stream.next(&mut pipe))?;
                watch.streaming(&mut tls.sock)?;
                tls.sock.phase(length.transfer(), read_cap);
            }
            if pipelined {
                (stream, transport) =
                    pipeline::send(&watch, &profile, &mut tls, &id, &mut timing, stream, pipe)?;
                if display {
                    watch.progress(Stage::Completion)?;
                } else {
                    watch.observe(Step::Close)?;
                }
            } else {
                // Display approval has already read one validated frame. Never
                // queue another frame until this one has been acknowledged.
                let mut buffered = true;
                loop {
                    let read = if buffered {
                        buffered = false;
                        Ok(false)
                    } else {
                        watch
                            .progress(Stage::Encode)
                            .inspect(|_| watch.trace.begin(Operation::EncoderRead))
                            .and_then(|_| stream.next(&mut pipe))
                    };
                    if let Some(session) = channels {
                        session.check_stop(&profile, &mut tls, &id)?;
                    }
                    let end = read?;
                    let extension = match (end, channels) {
                        (false, Some(session)) => {
                            Some((session, *stream.frames.last().ok_or("missing frame")?))
                        }
                        (true, Some(session)) => {
                            session.finish();
                            None
                        }
                        (_, None) => None,
                    };
                    if end {
                        if pipe.read(&mut [0])? != 0 {
                            return Err("encoder trailing data".into());
                        }
                        watch.wait()?;
                    }
                    watch.progress(Stage::Transfer)?;
                    let trace = stream
                        .frames
                        .last()
                        .filter(|_| !end && watch.trace.enabled())
                        .map(|f| (&watch.trace, f.tick));
                    timing.exchange(
                        &profile,
                        &mut tls,
                        &id,
                        (b"FRM1", &stream.packet),
                        extension,
                        trace,
                    )?;
                    if end {
                        break;
                    }
                }
                watch.progress(Stage::Completion)?;
            }
            watch.trace.begin(Operation::Close);
            timing.exchange(&profile, &mut tls, &id, (b"POST", &[]), None, None)?;
            let tcp = tcp_summary(before, sample(&tls.sock));
            if pipelined && !timing.ordered(true) {
                return Err("invalid pipeline timing".into());
            }
            profile.try_authorized(|| {
                tls.write_all(&record(b"LAST", &id))?;
                tls.write_all(
                    &timing
                        .probes
                        .last()
                        .ok_or("missing probe")?
                        .h4
                        .to_be_bytes(),
                )?;
                tls.flush()?;
                Ok(())
            })?;
            receive(&mut tls, b"CLOS", &id)?;
            close_host_inner(&profile, tls, id, &control)?;
            (profile, None, tcp)
        }
        Role::Laptop => {
            let profile = Profile::load(&trial.dir, Role::Laptop)?;
            check(&profile)?;
            let (profile, mut tls, id) =
                open_client_while(profile, cancelled, opening, true, route, Some(&control))?;
            check(&profile)?;
            watch.trace.identify(&id, profile.binding());
            watch.connected(&mut tls.sock, display)?;
            tls.sock.phase(initial, IO_TIMEOUT);
            watch.progress(Stage::Connection)?;
            let before = sample(&tls.sock);
            watch.trace.tcp_before(before);
            watch.trace.begin(Operation::Greeting);
            let h1 = timing.begin(&mut tls, &id, b"PRE1", None)?;
            let c2 = timing.received()?;
            watch.progress(Stage::Decode)?;
            watch.trace.begin(Operation::StartHelper);
            let pipes = profile.try_authorized(|| watch.start(command))?;
            let mut pipe = pipes.input.ok_or("missing decoder pipe")?;
            let (mut window, progress) = pipelined.then(decoder::window).unzip();
            let presenter = trial.request.presenter;
            let ticks = stream.ticks;
            let reader = thread::Builder::new()
                .spawn(move || Receipt::read(pipes.output, ticks, presenter, progress))?;
            // On failure signal the supervisor before joining the reader.
            // Terminating the decoder also releases its stdout writer.
            let delivery = (|| -> Result<(u64, u64)> {
                timing.ack(&profile, &mut tls, &id, h1, c2, None)?;
                if display {
                    watch.trace.begin(Operation::DisplayBarrier);
                    pending::laptop(&watch, &profile, &mut tls, &id)?;
                    watch.streaming(&mut tls.sock)?;
                    tls.sock.phase(length.transfer(), read_cap);
                }
                loop {
                    if display {
                        watch.progress(Stage::Transfer)?;
                    } else {
                        watch.observe(Step::Receive)?;
                    }
                    let tag = if pipelined { b"FRM2" } else { b"FRM1" };
                    let receiving = watch.trace.enabled().then(Instant::now);
                    watch.trace.begin(Operation::ReceiveProbe);
                    let h1 = timing.begin(&mut tls, &id, tag, channels)?;
                    watch.trace.begin(Operation::ReceiveFrame);
                    let end = stream.next(&mut tls)?;
                    if pipelined && end {
                        timing.previous(&mut tls, h1)?;
                    }
                    let c2 = timing.received()?;
                    let observed = receiving.zip(stream.frames.last()).filter(|_| !end).map(
                        |(start, frame)| {
                            let at = Instant::now();
                            watch
                                .trace
                                .event(13, frame.tick, at.duration_since(start), 0);
                            (frame.tick, at)
                        },
                    );
                    let extension = match (end, channels) {
                        (false, Some(session)) => {
                            let arrived = Instant::now();
                            let packet =
                                gameplay::Packet::read(&mut tls, &id, &stream.frames, arrived)?;
                            Some((session, packet))
                        }
                        (true, Some(session)) => {
                            session.finish();
                            None
                        }
                        (_, None) => None,
                    };
                    if display {
                        watch.progress(Stage::Decode)?;
                    } else {
                        watch.observe(Step::DecoderWrite)?;
                    }
                    // Await decoder capacity outside the permission check.
                    // END must reach the decoder even with a full window.
                    if !end && let Some(window) = &mut window {
                        watch.trace.begin(Operation::DecoderSlot);
                        window.reserve(stream.frames.last().ok_or("missing frame")?.tick)?;
                        watch.control.io_phase()?;
                    }
                    profile.try_authorized(|| {
                        watch.trace.begin(Operation::DecoderWrite);
                        pipe.write_all(&stream.packet)?;
                        Ok(())
                    })?;
                    if end {
                        if !display {
                            watch.observe(Step::DecoderDrain)?;
                        }
                        watch.trace.begin(Operation::DecoderDrain);
                        drop(pipe);
                        watch.wait()?;
                        return Ok((h1, c2));
                    }
                    if !display {
                        watch.observe(Step::Reply)?;
                    }
                    let replying = observed.map(|(tick, start)| {
                        let at = Instant::now();
                        watch.trace.event(14, tick, at.duration_since(start), 0);
                        (tick, at)
                    });
                    watch.trace.begin(Operation::Reply);
                    timing.ack(&profile, &mut tls, &id, h1, c2, extension)?;
                    if let Some((tick, start)) = replying {
                        watch.trace.event(15, tick, start.elapsed(), 0);
                    }
                }
            })();
            if let Err(error) = &delivery {
                watch.trace.error(error.as_ref());
                watch.abort();
            }
            let receipt = reader.join().map_err(|_| "decoder reader stopped")?;
            let (h1, c2) = delivery?;
            watch.trace.begin(Operation::VerifyReceipt);
            let receipt = receipt?;
            let gpu = receipt.verify(&mut stream.frames)?;
            // Disposable codecs model deterministic timestamps and have
            // no shared clock with the process running the transport.
            if !cfg!(feature = "loopback-fixture") {
                let drained = timing.received()?;
                timing.check_markers(&stream.frames, drained)?;
            }
            if !display {
                watch.observe(Step::Reply)?;
            }
            timing.ack(&profile, &mut tls, &id, h1, c2, None)?;
            if display {
                watch.progress(Stage::Completion)?;
            } else {
                watch.observe(Step::Close)?;
            }
            watch.trace.begin(Operation::Close);
            let h1 = timing.begin(&mut tls, &id, b"POST", None)?;
            let c2 = timing.received()?;
            timing.ack(&profile, &mut tls, &id, h1, c2, None)?;
            receive(&mut tls, b"LAST", &id)?;
            timing.previous(&mut tls, u64::MAX)?;
            let tcp = tcp_summary(before, sample(&tls.sock));
            if pipelined && !timing.ordered(true) {
                return Err("invalid pipeline timing".into());
            }
            close_client_inner(&profile, tls, id, &control)?;
            (profile, gpu, tcp)
        }
    };
    check(&profile)?;
    let (gpu_misses, presentation_stats) = gpu.unzip();
    let (retransmitted_bytes, tcp_rtt_us) = tcp;
    Ok((
        profile,
        Report {
            preset: trial.preset,
            presenter: trial.request.presenter,
            gpu_misses,
            presentation_stats,
            engine_activity: None,
            tcp_rtt_us,
            retransmitted_bytes,
            saved: false,
            frames: stream.frames,
            timing,
        },
        transport,
    ))
}
