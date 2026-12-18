//! The caller owns the only child. The I/O worker can block on pipes or
//! TLS but cannot launch, save or retry independently after cancellation.
use super::{
    Approved, Cause, Failure, IO_TIMEOUT, LISTEN, Operation, Presenter, Report, Result, Role,
    Stage, Step, TransportMeasurements,
    diagnostics::{EncoderObservation, Progress},
    engine::Monitor,
    pending,
    trace::Recorder,
};
use crate::{
    DeadlineSocket,
    host::{Control, DiscoveryAddressInUse},
};
use std::{
    net::{Shutdown, TcpStream},
    process::{Child, ChildStdin, ChildStdout, Command, Stdio},
    sync::{
        Arc,
        mpsc::{self, RecvTimeoutError, Sender, SyncSender},
    },
    thread,
    time::{Duration, Instant},
};

const POLL: Duration = Duration::from_millis(10);
const CLEANUP: Duration = Duration::from_secs(2);

pub(super) struct Pipes {
    pub input: Option<ChildStdin>,
    pub output: ChildStdout,
}

enum Event {
    Connected(TcpStream, Instant),
    Streaming,
    Progress(Stage, Option<Step>, Instant),
    Admit,
    Abort(Instant),
    Launch(Box<Command>, Sender<Pipes>),
    Wait(Sender<()>),
}

pub(super) struct Watch {
    events: SyncSender<Event>,
    pub control: Arc<Control>,
    pub trace: Recorder,
}

impl Watch {
    fn send(&self, event: Event) -> Result<()> {
        self.events
            .send(event)
            .map_err(|_| "supervisor stopped".into())
    }
    pub fn abort(&self) {
        let _ = self.send(Event::Abort(Instant::now()));
    }
    pub fn admit(&self) -> Result<()> {
        self.send(Event::Admit)
    }
    pub fn connected(&self, socket: &mut DeadlineSocket, awaiting_owner: bool) -> Result<()> {
        self.control.io_phase()?;
        socket.tcp.set_nodelay(true)?;
        // A blocking Winsock read can outlive shutdown on a clone. Keep
        // Stop polling through any post-handshake owner decision.
        if !awaiting_owner {
            Self::enable_transfer(socket)?;
        }
        self.send(Event::Connected(socket.tcp.try_clone()?, Instant::now()))
    }
    fn enable_transfer(socket: &mut DeadlineSocket) -> Result<()> {
        // Keep the transfer path free of per-packet polling delays.
        socket.tcp.set_nonblocking(false)?;
        socket.poll_control = None;
        Ok(())
    }
    pub fn streaming(&self, socket: &mut DeadlineSocket) -> Result<()> {
        self.control.io_phase()?;
        Self::enable_transfer(socket)?;
        self.send(Event::Streaming)
    }
    pub fn progress(&self, stage: Stage) -> Result<()> {
        self.send(Event::Progress(stage, None, Instant::now()))
    }
    /// At the start of each synthetic operation the previous one is complete.
    pub fn observe(&self, step: Step) -> Result<()> {
        self.send(Event::Progress(step.stage(), Some(step), Instant::now()))
    }
    pub fn start(&self, command: Command) -> Result<Pipes> {
        let (reply, rx) = mpsc::channel();
        self.send(Event::Launch(Box::new(command), reply))?;
        Ok(rx.recv()?)
    }
    pub fn wait(&self) -> Result<()> {
        let (reply, rx) = mpsc::channel();
        self.send(Event::Wait(reply))?;
        Ok(rx.recv()?)
    }
}

pub(super) fn run(
    trial: Approved,
    cancel: impl Fn() -> bool,
) -> std::result::Result<Report, Failure> {
    run_measured(trial, cancel, Recorder::default()).map(|(report, _)| report)
}

pub(super) fn run_measured(
    trial: Approved,
    cancel: impl Fn() -> bool,
    trace: Recorder,
) -> std::result::Result<(Report, TransportMeasurements), Failure> {
    let save = trial.request.save_working;
    let host = trial.request.role == Role::Host;
    let display = trial.display();
    let window_host = host && trial.window().is_some();
    let ticks = if trial
        .window()
        .is_some_and(|(panel, _)| panel.fast_height().is_some())
    {
        trial.length().ticks_120()
    } else {
        trial.length().ticks()
    };
    let d3d11 = trial.request.presenter == Presenter::D3d11;
    let channels = trial.channels().map(|session| session.handle());
    let started = Instant::now();
    let transfer = trial.length().transfer();
    let limit = Instant::now() + 4 * IO_TIMEOUT + if host { LISTEN } else { Duration::ZERO };
    let (tx, rx) = mpsc::sync_channel(2);
    let watch = Watch {
        events: tx,
        control: Control::new(),
        trace: trace.clone(),
    };
    let control = watch.control.clone();
    trace.begin(Operation::Setup);
    let evidence = trace.clone();
    let worker = thread::Builder::new()
        .spawn(move || {
            let result = super::transfer(trial, watch);
            if let Err(error) = &result {
                evidence.error(error.as_ref());
            }
            (result, Instant::now())
        })
        .map_err(|_| Failure::At(Stage::Setup))?;

    let mut child: Option<Child> = None;
    let mut diagnostics = None;
    let mut monitor: Option<Monitor> = None;
    let mut activity = None;
    let mut socket = None;
    let mut waiting: Option<Sender<()>> = None;
    let mut progress = Progress::new(limit);
    let mut aborted = None;
    let mut streaming = false;
    let mut observation = EncoderObservation::Interrupted;
    let mut status = loop {
        if cancel() {
            trace.interrupt(Cause::Cancelled, None);
            break Err(Failure::Cancelled);
        }
        if let Some(limit) = progress.expired(Instant::now()) {
            observation = EncoderObservation::Deadline(limit);
            trace.interrupt(
                if limit == super::Limit::Total {
                    Cause::TotalDeadline
                } else {
                    Cause::IdleDeadline
                },
                None,
            );
            break Err(progress.failure(Some(limit)));
        }
        if let Some(process) = child.as_mut() {
            // Read first, then confirm the supervised process was still alive
            // after collection. Discard a racing exit, including any PID reuse.
            let snapshot = monitor.as_ref().and_then(Monitor::snapshot);
            let child_status = process.try_wait();
            match &child_status {
                Ok(Some(exit)) if !exit.success() => {
                    trace.helper_exit(exit.code());
                    trace.interrupt(Cause::HelperExit, None);
                }
                Err(error) => trace.error(error),
                _ => (),
            }
            match child_status {
                Ok(Some(status)) if status.success() => {
                    monitor = None;
                    if let Some(reply) = waiting.take() {
                        let _ = reply.send(());
                        child = None;
                    }
                }
                Ok(None) => activity = snapshot.or(activity),
                Ok(Some(exit)) if host && channels.is_some() && exit.code() == Some(5) => {
                    break Err(Failure::Cancelled);
                }
                _ => {
                    break Err(Failure::At(if host {
                        Stage::Encode
                    } else {
                        Stage::Decode
                    }));
                }
            }
        }
        match rx.recv_timeout(POLL) {
            Ok(Event::Admit) => progress.stage = Stage::Connection,
            Ok(Event::Abort(at)) => {
                aborted = Some(at);
                break Err(Failure::At(progress.stage));
            }
            Ok(Event::Connected(tcp, at)) => {
                socket = Some(tcp);
                progress.phase(at, at + if display { pending::FIRST } else { transfer });
            }
            Ok(Event::Streaming) => {
                streaming = true;
                let at = Instant::now();
                progress.phase(at, at + transfer);
            }
            Ok(Event::Progress(stage, step, at)) => {
                if let Some(limit) = progress.expired(at) {
                    observation = EncoderObservation::Deadline(limit);
                    trace.interrupt(
                        if limit == super::Limit::Total {
                            Cause::TotalDeadline
                        } else {
                            Cause::IdleDeadline
                        },
                        None,
                    );
                    break Err(progress.failure(Some(limit)));
                }
                progress.advance(stage, step, at);
            }
            Ok(Event::Launch(mut command, reply)) => {
                if cancel() {
                    trace.interrupt(Cause::Cancelled, None);
                    break Err(Failure::Cancelled);
                }
                if trace.enabled() {
                    command
                        .env("STREAM_IO_DESKTOP_TRACE", "1")
                        .stderr(Stdio::piped());
                } else {
                    command.env_remove("STREAM_IO_DESKTOP_TRACE");
                }
                let Ok(process) = command.spawn() else {
                    break Err(Failure::At(Stage::Setup));
                };
                let process = child.insert(process);
                if let Some(stderr) = process.stderr.take() {
                    let sink = trace.clone();
                    // Best effort only. Closing the pipe on a failed spawn
                    // must not change authorization or transfer outcomes.
                    diagnostics = thread::Builder::new()
                        .spawn(move || sink.read(stderr, host, ticks))
                        .ok();
                }
                let Some(output) = process.stdout.take() else {
                    break Err(Failure::At(Stage::Setup));
                };
                if !display {
                    monitor = Monitor::start(process.id(), host);
                }
                let _ = reply.send(Pipes {
                    input: process.stdin.take(),
                    output,
                });
            }
            Ok(Event::Wait(reply)) => waiting = Some(reply),
            Err(RecvTimeoutError::Timeout) => (),
            Err(RecvTimeoutError::Disconnected) => break Ok(()),
        }
    };
    drop(monitor);
    // Stop input and audio before waiting on any child or I/O cleanup.
    // Normal Session drop ends the channels without requesting cancellation.
    if let Some(owner) = &channels {
        if cancel() || matches!(status, Err(Failure::Cancelled)) {
            owner.stop();
            status = Err(Failure::Cancelled);
        } else {
            owner.finish();
        }
    }
    if trace.enabled()
        && let Some(tcp) = socket.as_ref()
    {
        trace.tcp_end(super::network::tcp_sample(tcp));
    }
    control.stop();
    drop(rx);
    drop(waiting);
    if host && channels.is_some() && status == Err(Failure::Cancelled) && socket.is_some() {
        // Closing the source pipe unblocks the worker at a frame boundary.
        // Leave TLS to its single owner briefly for a best-effort STOP.
        // Never delay killing the source, or wait for a peer to acknowledge.
        if let Some(process) = child.as_mut() {
            let _ = process.kill();
        }
        let until = Instant::now() + Duration::from_millis(150);
        while !worker.is_finished() && Instant::now() < until {
            thread::sleep(POLL);
        }
    }
    if let Some(tcp) = socket {
        let _ = tcp.shutdown(Shutdown::Both);
    }
    let cleanup = Instant::now();
    if let Some(process) = child.as_mut() {
        // A pipe error can race a local exit. Inspect only the supervised
        // child's confirmed status, before issuing our own kill.
        if (!host || display) && matches!(status, Ok(()) | Err(Failure::At(_))) {
            loop {
                match process.try_wait() {
                    Ok(Some(exit)) if exit.code() == Some(5) => {
                        trace.helper_exit(exit.code());
                        status = Err(if host {
                            Failure::Cancelled
                        } else {
                            Failure::ViewerClosed
                        });
                        break;
                    }
                    Ok(Some(exit)) if window_host && !exit.success() => {
                        trace.helper_exit(exit.code());
                        observation = EncoderObservation::failed_exit(exit.code());
                        break;
                    }
                    Ok(Some(exit)) if d3d11 => {
                        match exit.code() {
                            Some(6) => status = Err(Failure::D3d11Unavailable),
                            Some(7) => status = Err(Failure::D3d11DeviceLost),
                            _ => (),
                        }
                        break;
                    }
                    Ok(None) if cleanup.elapsed() < Duration::from_millis(100) => {
                        thread::sleep(POLL)
                    }
                    _ => break,
                }
            }
        }
        let _ = process.kill();
    }
    loop {
        let reaped = child
            .as_mut()
            .is_none_or(|p| matches!(p.try_wait(), Ok(Some(_))));
        if reaped
            && worker.is_finished()
            && diagnostics
                .as_ref()
                .is_none_or(thread::JoinHandle::is_finished)
        {
            break;
        }
        if cleanup.elapsed() >= CLEANUP {
            return Err(Failure::Cleanup);
        }
        thread::sleep(POLL);
    }
    if let Some(reader) = diagnostics {
        // Already finished. Diagnostics cannot replace the stream outcome.
        let _ = reader.join();
    }
    let (result, finished) = worker.join().map_err(|_| Failure::Cleanup)?;
    let worker_error = result
        .as_ref()
        .err()
        .map(|error| error.as_ref() as &dyn std::error::Error);
    let listener_expired = matches!(status, Ok(()) | Err(Failure::At(_)))
        && channels.is_some()
        && worker_error.is_some_and(|error| error.is::<crate::ListenerExpired>())
        && started.elapsed() >= LISTEN;
    if let Some(failure) = terminal_failure(TerminalFacts {
        status,
        progress: &progress,
        display,
        aborted,
        finished,
        worker_error,
        channels: channels.is_some(),
        listener_expired,
    }) {
        return Err(failure);
    }
    // Preserve the original outcome and stage, including any higher
    // priority cancellation or cleanup failure. Never report our own kill.
    let (profile, mut report, transport) = status
        .and_then(|()| result.map_err(|_| Failure::At(progress.stage)))
        .map_err(|failure| match failure {
            Failure::At(Stage::Encode) | Failure::Timeout(Stage::Encode) if window_host => {
                Failure::DesktopEncode {
                    streaming,
                    observation,
                }
            }
            _ => failure,
        })?;
    if cancel() {
        trace.interrupt(Cause::Cancelled, None);
        return Err(Failure::Cancelled);
    }
    if save {
        super::approval::save(&profile, report.preset).map_err(|_| Failure::At(Stage::Save))?;
        report.saved = true;
    }
    report.engine_activity = activity;
    Ok((report, transport))
}

// Decide only from observations already collected after cleanup. The caller
// retains all polling, clock sampling, process ownership and cleanup ordering.
struct TerminalFacts<'a> {
    status: std::result::Result<(), Failure>,
    progress: &'a Progress,
    display: bool,
    aborted: Option<Instant>,
    finished: Instant,
    worker_error: Option<&'a (dyn std::error::Error + 'static)>,
    channels: bool,
    listener_expired: bool,
}

fn terminal_failure(facts: TerminalFacts<'_>) -> Option<Failure> {
    if !matches!(facts.status, Ok(()) | Err(Failure::At(_))) {
        return None;
    }
    let error = facts.worker_error?;
    if error.is::<DiscoveryAddressInUse>() {
        return Some(Failure::HostDiscoveryPortInUse);
    }
    let socket_timeout = error.downcast_ref::<std::io::Error>().is_some_and(|e| {
        matches!(
            e.kind(),
            std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock
        )
    });
    if facts.channels && (facts.listener_expired || socket_timeout) {
        return Some(Failure::Timeout(facts.progress.stage));
    }
    // Exclude teardown time and do not relabel a confirmed child exit or
    // local disconnect as a timeout.
    if !facts.display && (facts.status.is_ok() || facts.aborted.is_some()) {
        let limit = if socket_timeout
            && matches!(facts.progress.stage, Stage::Transfer | Stage::Completion)
        {
            Some(
                facts
                    .progress
                    .expired(facts.aborted.unwrap_or(facts.finished))
                    .unwrap_or(super::Limit::Socket),
            )
        } else {
            None
        };
        return Some(facts.progress.failure(limit));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn terminal_failure_precedence_for_observed_races() {
        let now = Instant::now();
        let mut progress = Progress::new(now + Duration::from_secs(10));
        progress.stage = Stage::Transfer;
        let socket = std::io::Error::from(std::io::ErrorKind::TimedOut);
        let pipe = std::io::Error::from(std::io::ErrorKind::BrokenPipe);
        let stale_authority = std::io::Error::other("stale authority");
        let listener = crate::ListenerExpired;
        let socket_failure = TerminalFacts {
            status: Ok(()),
            progress: &progress,
            display: false,
            aborted: None,
            finished: now,
            worker_error: Some(&socket),
            channels: false,
            listener_expired: false,
        };
        // An earlier decision beats even a channel timeout after abort.
        for prior in [
            Failure::Cancelled,
            Failure::Cleanup,
            Failure::ViewerClosed,
            Failure::Timeout(Stage::Transfer),
        ] {
            assert_eq!(
                terminal_failure(TerminalFacts {
                    status: Err(prior),
                    channels: true,
                    aborted: Some(now),
                    ..socket_failure
                }),
                None,
                "{prior:?}"
            );
        }

        let child_exit = TerminalFacts {
            status: Err(Failure::At(Stage::Encode)),
            ..socket_failure
        };
        let timeout = Some(Failure::Timeout(Stage::Transfer));
        let cases = [
            (
                "listener deadline",
                TerminalFacts {
                    worker_error: Some(&listener),
                    channels: true,
                    listener_expired: true,
                    ..socket_failure
                },
                timeout,
            ),
            (
                "channel timeout after abort",
                TerminalFacts {
                    channels: true,
                    aborted: Some(now),
                    ..child_exit
                },
                timeout,
            ),
            (
                "socket timeout before poll",
                TerminalFacts { ..socket_failure },
                timeout,
            ),
            (
                "child exited before socket timeout",
                TerminalFacts { ..child_exit },
                None,
            ),
            (
                "supervisor killed child",
                TerminalFacts {
                    aborted: Some(now),
                    ..child_exit
                },
                timeout,
            ),
            (
                "display disconnected",
                TerminalFacts {
                    display: true,
                    aborted: Some(now),
                    ..socket_failure
                },
                None,
            ),
            (
                "stale authority",
                TerminalFacts {
                    worker_error: Some(&stale_authority),
                    ..socket_failure
                },
                Some(Failure::At(Stage::Transfer)),
            ),
            (
                "pipe closed after child exit",
                TerminalFacts {
                    worker_error: Some(&pipe),
                    ..child_exit
                },
                None,
            ),
        ];
        for (scenario, facts, expected) in cases {
            assert_eq!(terminal_failure(facts), expected, "{scenario}");
        }
    }
}
