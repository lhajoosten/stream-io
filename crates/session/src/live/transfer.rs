use super::{
    Approved, Events, GpuMisses, IO_TIMEOUT, LISTEN, Operation, PresentationStats, Profile,
    Receipt, Report, Result, Role, Route, ShareLength, Stage, Step, Stream, Timing,
    TransportMeasurements, Watch, close_client_inner, close_host_inner, decoder, gameplay, network,
    open_client_while, open_host_while, pending, pipeline, receive, record, share, tcp_summary,
};
use std::process::Command;
use std::{
    io::{self, Read, Write},
    thread,
    time::{Duration, Instant},
};

#[derive(Debug, Clone, Copy)]
pub(super) enum TransferError {
    PeerClosedBeforeAck,
    EncoderReaderStopped,
    EncoderTrailingData,
    DisplaySourceEnded,
    DisplayWaitExpired,
}

impl std::fmt::Display for TransferError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::PeerClosedBeforeAck => "peer closed before acknowledgment",
            Self::EncoderReaderStopped => "encoder reader stopped",
            Self::EncoderTrailingData => "encoder trailing data",
            Self::DisplaySourceEnded => "display source ended",
            Self::DisplayWaitExpired => "display wait expired",
        })
    }
}
impl std::error::Error for TransferError {}

#[derive(Clone, Copy)]
struct Settings {
    opening: [u8; 4],
    route: Route,
    display: bool,
    initial: Duration,
    read_cap: Duration,
    length: ShareLength,
    pipelined: bool,
    sample_tcp: bool,
}

// The shared state follows a single admitted transfer through either role.
struct Transfer<'a> {
    trial: &'a Approved,
    watch: &'a Watch,
    settings: Settings,
    timing: Timing,
    transport: TransportMeasurements,
    control: Events<'a>,
}

struct RoleOutcome {
    profile: Profile,
    gpu: Option<(GpuMisses, PresentationStats)>,
    tcp: (Option<u32>, Option<u32>),
    stream: Stream,
}

impl Settings {
    fn for_trial(trial: &Approved) -> (Self, Stream) {
        let opening = &trial.opening();
        let display = trial.display();
        let panel = trial.window();
        let route = if panel.is_some() {
            Route::Discovery
        } else {
            Route::Saved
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
        let stream = Stream::new(bitrate, length, high_rate);
        let settings = Self {
            opening: *opening,
            route,
            display,
            initial,
            read_cap,
            length,
            pipelined,
            sample_tcp: !display || panel.is_some(),
        };
        (settings, stream)
    }

    fn sample(&self, socket: &crate::DeadlineSocket) -> Option<(u32, Option<u32>)> {
        if self.sample_tcp {
            network::tcp_sample(&socket.tcp)
        } else {
            None
        }
    }
}

fn check(trial: &Approved, watch: &Watch, profile: &Profile) -> Result<()> {
    if watch.control.io_phase().is_err() || profile.binding() != trial.binding {
        return Err(crate::SessionFailure::ApprovalChanged.into());
    }
    profile.try_authorized(|| Ok(()))
}

impl<'a> Transfer<'a> {
    fn host(&mut self, command: Command, mut stream: Stream) -> Result<RoleOutcome> {
        let trial = self.trial;
        let watch = self.watch;
        let settings = self.settings;
        let timing = &mut self.timing;
        let control = &mut self.control;
        let channels = trial.channels();
        let HostConnection {
            profile,
            mut tls,
            id,
            before,
        } = connect_host(trial, watch, settings, control, timing)?;
        watch.progress(Stage::Encode)?;
        watch.trace.begin(Operation::StartHelper);
        let mut pipes = profile.try_authorized(|| watch.start(command))?;
        prepare_host_display(
            pipeline::SendPath {
                watch,
                profile: &profile,
                tls: &mut tls,
                id: &id,
                timing,
            },
            trial,
            settings,
            &mut stream,
            &mut pipes,
        )?;
        let mut pipe = pipes.output;
        if settings.pipelined {
            (stream, self.transport) = pipeline::send(
                pipeline::SendPath {
                    watch,
                    profile: &profile,
                    tls: &mut tls,
                    id: &id,
                    timing,
                },
                stream,
                pipe,
            )?;
            host_pipeline_complete(watch, settings.display)?;
        } else {
            send_legacy(
                pipeline::SendPath {
                    watch,
                    profile: &profile,
                    tls: &mut tls,
                    id: &id,
                    timing,
                },
                &mut stream,
                &mut pipe,
                channels,
            )?;
            watch.progress(Stage::Completion)?;
        }
        let tcp = finish_host_exchange(
            pipeline::SendPath {
                watch,
                profile: &profile,
                tls: &mut tls,
                id: &id,
                timing,
            },
            settings,
            before,
        )?;
        close_host_inner(&profile, tls, id, control)?;
        Ok(RoleOutcome {
            profile,
            gpu: None,
            tcp,
            stream,
        })
    }
    fn laptop(&mut self, command: Command, mut stream: Stream) -> Result<RoleOutcome> {
        let trial = self.trial;
        let watch = self.watch;
        let settings = self.settings;
        let timing = &mut self.timing;
        let control = &mut self.control;
        let channels = trial.channels();
        let LaptopConnection {
            profile,
            mut tls,
            id,
            before,
            h1,
            c2,
        } = connect_laptop(trial, watch, settings, control, timing)?;
        watch.progress(Stage::Decode)?;
        watch.trace.begin(Operation::StartHelper);
        let pipes = profile.try_authorized(|| watch.start(command))?;
        let pipe = pipes.input.ok_or("missing decoder pipe")?;
        let (window, progress) = settings.pipelined.then(decoder::window).unzip();
        let presenter = trial.request.presenter;
        let ticks = stream.ticks;
        let reader = thread::Builder::new()
            .spawn(move || Receipt::read(pipes.output, ticks, presenter, progress))?;
        // On failure signal the supervisor before joining the reader.
        // Terminating the decoder also releases its stdout writer.
        let delivery = LaptopDelivery {
            path: LaptopPath {
                watch,
                profile: &profile,
                tls: &mut tls,
                id: &id,
                timing,
                settings,
            },
            stream: &mut stream,
            window,
            channels,
        }
        .run(pipe, super::timing::ReceivedProbe { h1, c2 });
        if let Err(error) = &delivery {
            watch.trace.error(error.as_ref());
            watch.abort();
        }
        let receipt = reader.join().map_err(|_| "decoder reader stopped")?;
        let probe = delivery?;
        let LaptopOutcome { gpu, tcp } = finish_laptop(
            LaptopPath {
                watch,
                profile: &profile,
                tls: &mut tls,
                id: &id,
                timing,
                settings,
            },
            &mut stream,
            receipt,
            probe,
            before,
        )?;
        close_client_inner(&profile, tls, id, control)?;
        Ok(RoleOutcome {
            profile,
            gpu,
            tcp,
            stream,
        })
    }
}

struct LaptopDelivery<'a> {
    path: LaptopPath<'a>,
    stream: &'a mut Stream,
    window: Option<decoder::Window>,
    channels: Option<&'a gameplay::Session>,
}

struct DeliveredFrame<'a> {
    probe: super::timing::ReceivedProbe,
    end: bool,
    observed: Option<(u32, Instant)>,
    extension: Option<(&'a gameplay::Session, gameplay::Packet)>,
}

impl<'a> LaptopDelivery<'a> {
    fn run(
        mut self,
        mut pipe: std::process::ChildStdin,
        initial: super::timing::ReceivedProbe,
    ) -> Result<super::timing::ReceivedProbe> {
        self.path.timing.ack(
            self.path.profile,
            self.path.tls,
            super::timing::AckReply {
                id: self.path.id,
                channels: None,
            },
            initial,
        )?;
        self.display_barrier()?;
        loop {
            let frame = self.receive_frame()?;
            self.write_frame(&mut pipe, frame.end)?;
            if frame.end {
                if !self.path.settings.display {
                    self.path.watch.observe(Step::DecoderDrain)?;
                }
                self.path.watch.trace.begin(Operation::DecoderDrain);
                drop(pipe);
                self.path.watch.wait()?;
                return Ok(frame.probe);
            }
            self.reply(frame)?;
        }
    }

    fn display_barrier(&mut self) -> Result<()> {
        if self.path.settings.display {
            self.path.watch.trace.begin(Operation::DisplayBarrier);
            pending::laptop(
                self.path.watch,
                self.path.profile,
                self.path.tls,
                self.path.id,
            )?;
            self.path.watch.streaming(&mut self.path.tls.sock)?;
            self.path.tls.sock.phase(
                self.path.settings.length.transfer(),
                self.path.settings.read_cap,
            );
        }
        Ok(())
    }

    fn receive_frame(&mut self) -> Result<DeliveredFrame<'a>> {
        let LaptopPath {
            watch,
            tls,
            id,
            timing,
            settings,
            ..
        } = &mut self.path;
        if settings.display {
            watch.progress(Stage::Transfer)?;
        } else {
            watch.observe(Step::Receive)?;
        }
        let tag = if settings.pipelined { b"FRM2" } else { b"FRM1" };
        let receiving = watch.trace.enabled().then(Instant::now);
        watch.trace.begin(Operation::ReceiveProbe);
        let h1 = timing.begin(tls, id, tag, self.channels)?;
        watch.trace.begin(Operation::ReceiveFrame);
        let end = self.stream.next(tls)?;
        if settings.pipelined && end {
            timing.previous(tls, h1)?;
        }
        let c2 = timing.received()?;
        let observed = receiving
            .zip(self.stream.frames.last())
            .filter(|_| !end)
            .map(|(start, frame)| {
                let at = Instant::now();
                watch
                    .trace
                    .event(13, frame.tick, at.duration_since(start), 0);
                (frame.tick, at)
            });
        let extension = receive_extension(end, self.channels, tls, id, &self.stream.frames)?;
        Ok(DeliveredFrame {
            probe: super::timing::ReceivedProbe { h1, c2 },
            end,
            observed,
            extension,
        })
    }

    fn write_frame(&mut self, pipe: &mut std::process::ChildStdin, end: bool) -> Result<()> {
        let watch = self.path.watch;
        if self.path.settings.display {
            watch.progress(Stage::Decode)?;
        } else {
            watch.observe(Step::DecoderWrite)?;
        }
        // Await decoder capacity outside the permission check. END must
        // reach the decoder even with a full window.
        if !end && let Some(window) = &mut self.window {
            watch.trace.begin(Operation::DecoderSlot);
            window.reserve(self.stream.frames.last().ok_or("missing frame")?.tick)?;
            watch.control.io_phase()?;
        }
        self.path.profile.try_authorized(|| {
            watch.trace.begin(Operation::DecoderWrite);
            pipe.write_all(&self.stream.packet)?;
            Ok(())
        })
    }

    fn reply(&mut self, frame: DeliveredFrame<'a>) -> Result<()> {
        let watch = self.path.watch;
        if !self.path.settings.display {
            watch.observe(Step::Reply)?;
        }
        let replying = frame.observed.map(|(tick, start)| {
            let at = Instant::now();
            watch.trace.event(14, tick, at.duration_since(start), 0);
            (tick, at)
        });
        watch.trace.begin(Operation::Reply);
        self.path.timing.ack(
            self.path.profile,
            self.path.tls,
            super::timing::AckReply {
                id: self.path.id,
                channels: frame.extension,
            },
            frame.probe,
        )?;
        if let Some((tick, start)) = replying {
            watch.trace.event(15, tick, start.elapsed(), 0);
        }
        Ok(())
    }
}

fn receive_extension<'a>(
    end: bool,
    channels: Option<&'a gameplay::Session>,
    tls: &mut crate::ClientStream,
    id: &super::SessionId,
    frames: &[super::Frame],
) -> Result<Option<(&'a gameplay::Session, gameplay::Packet)>> {
    Ok(match (end, channels) {
        (false, Some(session)) => {
            let arrived = Instant::now();
            let packet = gameplay::Packet::read(tls, id, frames, arrived)?;
            Some((session, packet))
        }
        (true, Some(session)) => {
            session.finish();
            None
        }
        (_, None) => None,
    })
}

struct LaptopPath<'a> {
    watch: &'a Watch,
    profile: &'a Profile,
    tls: &'a mut crate::ClientStream,
    id: &'a super::SessionId,
    timing: &'a mut Timing,
    settings: Settings,
}

struct LaptopOutcome {
    gpu: Option<(GpuMisses, PresentationStats)>,
    tcp: (Option<u32>, Option<u32>),
}

fn finish_laptop(
    path: LaptopPath<'_>,
    stream: &mut Stream,
    receipt: Result<Receipt>,
    probe: super::timing::ReceivedProbe,
    before: Option<(u32, Option<u32>)>,
) -> Result<LaptopOutcome> {
    let LaptopPath {
        watch,
        profile,
        tls,
        id,
        timing,
        settings,
    } = path;
    let super::timing::ReceivedProbe { h1, c2 } = probe;
    watch.trace.begin(Operation::VerifyReceipt);
    let gpu = verify_laptop_receipt(timing, stream, receipt)?;
    if !settings.display {
        watch.observe(Step::Reply)?;
    }
    timing.ack(
        profile,
        tls,
        super::timing::AckReply { id, channels: None },
        super::timing::ReceivedProbe { h1, c2 },
    )?;
    if settings.display {
        watch.progress(Stage::Completion)?;
    } else {
        watch.observe(Step::Close)?;
    }
    let tcp = close_laptop_exchange(
        LaptopPath {
            watch,
            profile,
            tls,
            id,
            timing,
            settings,
        },
        before,
    )?;
    Ok(LaptopOutcome { gpu, tcp })
}

fn verify_laptop_receipt(
    timing: &mut Timing,
    stream: &mut Stream,
    receipt: Result<Receipt>,
) -> Result<Option<(GpuMisses, PresentationStats)>> {
    let receipt = receipt?;
    let gpu = receipt.verify(&mut stream.frames)?;
    // Disposable codecs model deterministic timestamps and have
    // no shared clock with the process running the transport.
    if !cfg!(feature = "loopback-fixture") {
        let drained = timing.received()?;
        timing.check_markers(&stream.frames, drained)?;
    }
    Ok(gpu)
}

fn close_laptop_exchange(
    path: LaptopPath<'_>,
    before: Option<(u32, Option<u32>)>,
) -> Result<(Option<u32>, Option<u32>)> {
    let LaptopPath {
        watch,
        profile,
        tls,
        id,
        timing,
        settings,
    } = path;
    watch.trace.begin(Operation::Close);
    let h1 = timing.begin(tls, id, b"POST", None)?;
    let c2 = timing.received()?;
    timing.ack(
        profile,
        tls,
        super::timing::AckReply { id, channels: None },
        super::timing::ReceivedProbe { h1, c2 },
    )?;
    receive(tls, b"LAST", id)?;
    timing.previous(tls, u64::MAX)?;
    let tcp = tcp_summary(before, settings.sample(&tls.sock));
    if settings.pipelined && !timing.ordered(true) {
        return Err(super::timing::TimingError::Order(
            super::timing::OrderError::InvalidPipelineTiming,
        )
        .into());
    }
    Ok(tcp)
}

struct LaptopConnection {
    profile: Profile,
    tls: crate::ClientStream,
    id: super::SessionId,
    before: Option<(u32, Option<u32>)>,
    h1: u64,
    c2: u64,
}

fn connect_laptop(
    trial: &Approved,
    watch: &Watch,
    settings: Settings,
    control: &mut Events<'_>,
    timing: &mut Timing,
) -> Result<LaptopConnection> {
    let cancelled = || watch.control.io_phase().is_err();
    let check = |profile: &Profile| check(trial, watch, profile);
    let profile = Profile::load(&trial.dir, Role::Laptop)?;
    check(&profile)?;
    let (profile, mut tls, id) = open_client_while(
        profile,
        cancelled,
        &settings.opening,
        crate::ClientOptions {
            fail_on_contention: true,
            route: settings.route,
            control: Some(control),
        },
    )?;
    check(&profile)?;
    watch.trace.identify(&id, profile.binding());
    watch.connected(&mut tls.sock, settings.display)?;
    tls.sock.phase(settings.initial, IO_TIMEOUT);
    watch.progress(Stage::Connection)?;
    let before = settings.sample(&tls.sock);
    watch.trace.tcp_before(before);
    watch.trace.begin(Operation::Greeting);
    let h1 = timing.begin(&mut tls, &id, b"PRE1", None)?;
    let c2 = timing.received()?;
    Ok(LaptopConnection {
        profile,
        tls,
        id,
        before,
        h1,
        c2,
    })
}

fn host_pipeline_complete(watch: &Watch, display: bool) -> Result<()> {
    if display {
        watch.progress(Stage::Completion)
    } else {
        watch.observe(Step::Close)
    }
}

struct HostConnection {
    profile: Profile,
    tls: crate::HostStream,
    id: super::SessionId,
    before: Option<(u32, Option<u32>)>,
}

fn connect_host(
    trial: &Approved,
    watch: &Watch,
    settings: Settings,
    control: &mut Events<'_>,
    timing: &mut Timing,
) -> Result<HostConnection> {
    let cancelled = || watch.control.io_phase().is_err();
    let active = |profile: &Profile| !cancelled() && profile.binding() == trial.binding;
    let check = |profile: &Profile| check(trial, watch, profile);
    let (profile, mut tls, id) = open_host_while(
        &trial.dir,
        LISTEN,
        &settings.opening,
        crate::HostOptions {
            route: settings.route,
            status: control,
            log: Some(&mut io::stderr()),
        },
        active,
    )?;
    check(&profile)?;
    watch.trace.identify(&id, profile.binding());
    watch.connected(&mut tls.sock, settings.display)?;
    tls.sock.phase(settings.initial, IO_TIMEOUT);
    watch.progress(Stage::Connection)?;
    let before = settings.sample(&tls.sock);
    watch.trace.tcp_before(before);
    watch.trace.begin(Operation::Greeting);
    timing.exchange(
        &profile,
        &mut tls,
        &id,
        super::timing::Exchange {
            tag: b"PRE1",
            packet: &[],
            channels: None,
            trace: None,
        },
    )?;
    Ok(HostConnection {
        profile,
        tls,
        id,
        before,
    })
}

fn finish_host_exchange(
    path: pipeline::SendPath<'_>,
    settings: Settings,
    before: Option<(u32, Option<u32>)>,
) -> Result<(Option<u32>, Option<u32>)> {
    let pipeline::SendPath {
        watch,
        profile,
        tls,
        id,
        timing,
    } = path;
    watch.trace.begin(Operation::Close);
    timing.exchange(
        profile,
        tls,
        id,
        super::timing::Exchange {
            tag: b"POST",
            packet: &[],
            channels: None,
            trace: None,
        },
    )?;
    let tcp = tcp_summary(before, settings.sample(&tls.sock));
    if settings.pipelined && !timing.ordered(true) {
        return Err(super::timing::TimingError::Order(
            super::timing::OrderError::InvalidPipelineTiming,
        )
        .into());
    }
    profile.try_authorized(|| {
        tls.write_all(&record(b"LAST", id))?;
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
    receive(tls, b"CLOS", id)?;
    Ok(tcp)
}

fn prepare_host_display(
    path: pipeline::SendPath<'_>,
    trial: &Approved,
    settings: Settings,
    stream: &mut Stream,
    pipes: &mut super::supervisor::Pipes,
) -> Result<()> {
    let pipeline::SendPath {
        watch,
        profile,
        tls,
        id,
        ..
    } = path;
    if settings.display {
        // A short identifier for the owner's window. Authentication
        // already checked the complete DER. Keep the parent pipe open
        // through encoder exit so a lost supervisor stops capture.
        let input = pipes.input.as_mut().ok_or("missing owner pipe")?;
        profile.try_authorized(|| {
            writeln!(input, "{} {}", trial.greeting(), share::peer_hint(profile))?;
            input.flush()?;
            Ok(())
        })?;
        watch.trace.begin(Operation::DisplayBarrier);
        pending::host(watch, profile, tls, id, || stream.next(&mut pipes.output))?;
        watch.streaming(&mut tls.sock)?;
        tls.sock
            .phase(settings.length.transfer(), settings.read_cap);
    }
    Ok(())
}

fn send_legacy(
    path: pipeline::SendPath<'_>,
    stream: &mut Stream,
    pipe: &mut std::process::ChildStdout,
    channels: Option<&gameplay::Session>,
) -> Result<()> {
    let pipeline::SendPath {
        watch,
        profile,
        tls,
        id,
        timing,
    } = path;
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
                .and_then(|_| stream.next(pipe))
        };
        if let Some(session) = channels {
            session.check_stop(profile, tls, id)?;
        }
        let end = read?;
        let extension = legacy_extension(end, channels, stream)?;
        if end {
            finish_encoder(watch, pipe)?;
        }
        watch.progress(Stage::Transfer)?;
        let trace = stream
            .frames
            .last()
            .filter(|_| !end && watch.trace.enabled())
            .map(|f| (&watch.trace, f.tick));
        timing.exchange(
            profile,
            tls,
            id,
            super::timing::Exchange {
                tag: b"FRM1",
                packet: &stream.packet,
                channels: extension,
                trace,
            },
        )?;
        if end {
            break;
        }
    }
    Ok(())
}

fn finish_encoder(watch: &Watch, pipe: &mut std::process::ChildStdout) -> Result<()> {
    if pipe.read(&mut [0])? != 0 {
        return Err(TransferError::EncoderTrailingData.into());
    }
    watch.wait()
}

fn legacy_extension<'a>(
    end: bool,
    channels: Option<&'a gameplay::Session>,
    stream: &Stream,
) -> Result<Option<(&'a gameplay::Session, super::Frame)>> {
    Ok(match (end, channels) {
        (false, Some(session)) => Some((session, *stream.frames.last().ok_or("missing frame")?)),
        (true, Some(session)) => {
            session.finish();
            None
        }
        (_, None) => None,
    })
}

pub(super) fn transfer(
    trial: Approved,
    watch: Watch,
) -> Result<(Profile, Report, TransportMeasurements)> {
    let (command, _pin) = trial.command()?;
    let (settings, stream) = Settings::for_trial(&trial);
    let timing = Timing::default();
    let transport = TransportMeasurements::default();
    let control = Events::Window(watch.control.clone());
    watch.trace.begin(Operation::Connect);
    watch.admit()?;
    let mut transfer = Transfer {
        trial: &trial,
        watch: &watch,
        settings,
        timing,
        transport,
        control,
    };
    let RoleOutcome {
        profile,
        gpu,
        tcp,
        stream,
    } = match trial.request.role {
        Role::Host => transfer.host(command, stream)?,
        Role::Laptop => transfer.laptop(command, stream)?,
    };
    check(&trial, &watch, &profile)?;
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
            timing: transfer.timing,
        },
        transfer.transport,
    ))
}
