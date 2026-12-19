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
        return Err("approval changed".into());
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
        let cancelled = || watch.control.io_phase().is_err();
        let active = |profile: &Profile| !cancelled() && profile.binding() == trial.binding;
        let check = |profile: &Profile| check(trial, watch, profile);
        let (profile, mut tls, id) = open_host_while(
            &trial.dir,
            LISTEN,
            &settings.opening,
            settings.route,
            control,
            Some(&mut io::stderr()),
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
        timing.exchange(&profile, &mut tls, &id, (b"PRE1", &[]), None, None)?;
        watch.progress(Stage::Encode)?;
        watch.trace.begin(Operation::StartHelper);
        let mut pipes = profile.try_authorized(|| watch.start(command))?;
        let mut pipe = pipes.output;
        if settings.display {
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
            pending::host(watch, &profile, &mut tls, &id, || stream.next(&mut pipe))?;
            watch.streaming(&mut tls.sock)?;
            tls.sock
                .phase(settings.length.transfer(), settings.read_cap);
        }
        if settings.pipelined {
            (stream, self.transport) =
                pipeline::send(watch, &profile, &mut tls, &id, timing, stream, pipe)?;
            if settings.display {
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
        let tcp = tcp_summary(before, settings.sample(&tls.sock));
        if settings.pipelined && !timing.ordered(true) {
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
        let cancelled = || watch.control.io_phase().is_err();
        let check = |profile: &Profile| check(trial, watch, profile);
        let profile = Profile::load(&trial.dir, Role::Laptop)?;
        check(&profile)?;
        let (profile, mut tls, id) = open_client_while(
            profile,
            cancelled,
            &settings.opening,
            true,
            settings.route,
            Some(control),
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
        watch.progress(Stage::Decode)?;
        watch.trace.begin(Operation::StartHelper);
        let pipes = profile.try_authorized(|| watch.start(command))?;
        let mut pipe = pipes.input.ok_or("missing decoder pipe")?;
        let (mut window, progress) = settings.pipelined.then(decoder::window).unzip();
        let presenter = trial.request.presenter;
        let ticks = stream.ticks;
        let reader = thread::Builder::new()
            .spawn(move || Receipt::read(pipes.output, ticks, presenter, progress))?;
        // On failure signal the supervisor before joining the reader.
        // Terminating the decoder also releases its stdout writer.
        let delivery =
            (|| -> Result<(u64, u64)> {
                timing.ack(&profile, &mut tls, &id, h1, c2, None)?;
                if settings.display {
                    watch.trace.begin(Operation::DisplayBarrier);
                    pending::laptop(watch, &profile, &mut tls, &id)?;
                    watch.streaming(&mut tls.sock)?;
                    tls.sock
                        .phase(settings.length.transfer(), settings.read_cap);
                }
                loop {
                    if settings.display {
                        watch.progress(Stage::Transfer)?;
                    } else {
                        watch.observe(Step::Receive)?;
                    }
                    let tag = if settings.pipelined { b"FRM2" } else { b"FRM1" };
                    let receiving = watch.trace.enabled().then(Instant::now);
                    watch.trace.begin(Operation::ReceiveProbe);
                    let h1 = timing.begin(&mut tls, &id, tag, channels)?;
                    watch.trace.begin(Operation::ReceiveFrame);
                    let end = stream.next(&mut tls)?;
                    if settings.pipelined && end {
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
                    if settings.display {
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
                        if !settings.display {
                            watch.observe(Step::DecoderDrain)?;
                        }
                        watch.trace.begin(Operation::DecoderDrain);
                        drop(pipe);
                        watch.wait()?;
                        return Ok((h1, c2));
                    }
                    if !settings.display {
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
        if !settings.display {
            watch.observe(Step::Reply)?;
        }
        timing.ack(&profile, &mut tls, &id, h1, c2, None)?;
        if settings.display {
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
        let tcp = tcp_summary(before, settings.sample(&tls.sock));
        if settings.pipelined && !timing.ordered(true) {
            return Err("invalid pipeline timing".into());
        }
        close_client_inner(&profile, tls, id, control)?;
        Ok(RoleOutcome {
            profile,
            gpu,
            tcp,
            stream,
        })
    }
}

pub(super) fn transfer(
    trial: Approved,
    watch: Watch,
) -> Result<(Profile, Report, TransportMeasurements)> {
    let (command, _pin) = trial.command()?;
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
    let timing = Timing::default();
    let transport = TransportMeasurements::default();
    let control = Events::Window(watch.control.clone());
    watch.trace.begin(Operation::Connect);
    watch.admit()?;
    let settings = Settings {
        opening: *opening,
        route,
        display,
        initial,
        read_cap,
        length,
        pipelined,
        sample_tcp: !display || panel.is_some(),
    };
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
