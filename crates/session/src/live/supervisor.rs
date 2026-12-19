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
        mpsc::{self, Receiver, RecvTimeoutError, Sender, SyncSender},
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
    let ticks = trial_ticks(&trial);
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
    let worker = start_worker(trial, watch, &trace)?;

    let mut supervisor = Supervisor {
        child: None,
        diagnostics: None,
        monitor: None,
        activity: None,
        socket: None,
        waiting: None,
        progress: Progress::new(limit),
        aborted: None,
        streaming: false,
        observation: EncoderObservation::Interrupted,
        host,
        channels: channels.is_some(),
        display,
        transfer,
        ticks,
        trace: trace.clone(),
        rx,
    };
    let mut status = supervisor.run_loop(&cancel);
    let Supervisor {
        child,
        diagnostics,
        monitor,
        activity,
        socket,
        waiting,
        progress,
        aborted,
        streaming,
        mut observation,
        rx,
        ..
    } = supervisor;
    let has_channels = channels.is_some();
    let (result, finished) = ShutdownOwner {
        child,
        socket,
        diagnostics,
        channels,
        worker,
        control,
        rx,
        waiting,
        monitor,
    }
    .finish(
        &mut ChildCleanup {
            host,
            display,
            window_host,
            d3d11,
            trace: &trace,
            status: &mut status,
            observation: &mut observation,
        },
        &cancel,
    )?;
    let (profile, mut report, transport) = Outcome {
        status,
        progress: &progress,
        display,
        aborted,
        channels: has_channels,
        started,
        window_host,
        streaming,
        observation,
    }
    .resolve(result, finished)?;
    finish_report(&profile, &mut report, save, &cancel, &trace)?;
    report.engine_activity = activity;
    Ok((report, transport))
}

// Own every resource needed to end a run until its worker has been joined.
struct ShutdownOwner {
    child: Option<Child>,
    socket: Option<TcpStream>,
    diagnostics: Option<thread::JoinHandle<()>>,
    channels: Option<super::gameplay::Handle>,
    worker: Worker,
    control: Arc<Control>,
    rx: Receiver<Event>,
    waiting: Option<Sender<()>>,
    monitor: Option<Monitor>,
}

impl ShutdownOwner {
    fn finish(
        self,
        child_cleanup: &mut ChildCleanup<'_>,
        cancel: &impl Fn() -> bool,
    ) -> std::result::Result<(WorkerResult, Instant), Failure> {
        let Self {
            mut child,
            socket,
            diagnostics,
            channels,
            worker,
            control,
            rx,
            waiting,
            monitor,
        } = self;
        drop(monitor);
        *child_cleanup.status = finish_channels(channels.as_ref(), *child_cleanup.status, cancel);
        record_tcp_end(child_cleanup.trace, socket.as_ref());
        control.stop();
        drop(rx);
        drop(waiting);
        stop_transport(
            &mut child,
            socket,
            &worker,
            child_cleanup.host
                && channels.is_some()
                && *child_cleanup.status == Err(Failure::Cancelled),
        );
        let cleanup = Instant::now();
        child_cleanup.stop(&mut child, cleanup);
        wait_cleanup(&mut child, &worker, diagnostics.as_ref(), cleanup)?;
        if let Some(reader) = diagnostics {
            // Already finished. Diagnostics cannot replace the stream outcome.
            let _ = reader.join();
        }
        worker.join().map_err(|_| Failure::Cleanup)
    }
}

fn finish_report(
    profile: &super::Profile,
    report: &mut Report,
    save: bool,
    cancel: &impl Fn() -> bool,
    trace: &Recorder,
) -> std::result::Result<(), Failure> {
    if cancel() {
        trace.interrupt(Cause::Cancelled, None);
        return Err(Failure::Cancelled);
    }
    if save {
        super::approval::save(profile, report.preset).map_err(|_| Failure::At(Stage::Save))?;
        report.saved = true;
    }
    Ok(())
}

type WorkerResult = Result<(super::Profile, Report, TransportMeasurements)>;
type Worker = thread::JoinHandle<(WorkerResult, Instant)>;

fn start_worker(
    trial: Approved,
    watch: Watch,
    trace: &Recorder,
) -> std::result::Result<Worker, Failure> {
    let evidence = trace.clone();
    thread::Builder::new()
        .spawn(move || {
            let result = super::transfer(trial, watch);
            if let Err(error) = &result {
                evidence.error(error.as_ref());
            }
            (result, Instant::now())
        })
        .map_err(|_| Failure::At(Stage::Setup))
}

fn record_tcp_end(trace: &Recorder, socket: Option<&TcpStream>) {
    if trace.enabled()
        && let Some(tcp) = socket
    {
        trace.tcp_end(super::network::tcp_sample(tcp));
    }
}

fn trial_ticks(trial: &Approved) -> u32 {
    if trial
        .window()
        .is_some_and(|(panel, _)| panel.fast_height().is_some())
    {
        trial.length().ticks_120()
    } else {
        trial.length().ticks()
    }
}

struct Outcome<'a> {
    status: std::result::Result<(), Failure>,
    progress: &'a Progress,
    display: bool,
    aborted: Option<Instant>,
    channels: bool,
    started: Instant,
    window_host: bool,
    streaming: bool,
    observation: EncoderObservation,
}

impl Outcome<'_> {
    fn resolve(
        self,
        result: Result<(super::Profile, Report, TransportMeasurements)>,
        finished: Instant,
    ) -> std::result::Result<(super::Profile, Report, TransportMeasurements), Failure> {
        let worker_error = result
            .as_ref()
            .err()
            .map(|error| error.as_ref() as &dyn std::error::Error);
        let listener_expired = matches!(self.status, Ok(()) | Err(Failure::At(_)))
            && self.channels
            && worker_error.is_some_and(|error| error.is::<crate::ListenerExpired>())
            && self.started.elapsed() >= LISTEN;
        if let Some(failure) = terminal_failure(TerminalFacts {
            status: self.status,
            progress: self.progress,
            display: self.display,
            aborted: self.aborted,
            finished,
            worker_error,
            channels: self.channels,
            listener_expired,
        }) {
            return Err(failure);
        }
        // Preserve the original outcome and stage, including any higher
        // priority cancellation or cleanup failure. Never report our own kill.
        self.status
            .and_then(|()| result.map_err(|_| Failure::At(self.progress.stage)))
            .map_err(|failure| match failure {
                Failure::At(Stage::Encode) | Failure::Timeout(Stage::Encode)
                    if self.window_host =>
                {
                    Failure::DesktopEncode {
                        streaming: self.streaming,
                        observation: self.observation,
                    }
                }
                _ => failure,
            })
    }
}

// End channels before stopping the worker or waiting for the helper.
fn finish_channels(
    owner: Option<&super::gameplay::Handle>,
    mut status: std::result::Result<(), Failure>,
    cancel: &impl Fn() -> bool,
) -> std::result::Result<(), Failure> {
    if let Some(owner) = owner {
        if cancel() || matches!(status, Err(Failure::Cancelled)) {
            owner.stop();
            status = Err(Failure::Cancelled);
        } else {
            owner.finish();
        }
    }
    status
}

fn stop_transport<T>(
    child: &mut Option<Child>,
    socket: Option<TcpStream>,
    worker: &thread::JoinHandle<T>,
    send_stop: bool,
) {
    if send_stop && socket.is_some() {
        // Kill the source immediately, then briefly leave TLS to its owner
        // for a best-effort STOP without waiting for an acknowledgement.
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
}

struct ChildCleanup<'a> {
    host: bool,
    display: bool,
    window_host: bool,
    d3d11: bool,
    trace: &'a Recorder,
    status: &'a mut std::result::Result<(), Failure>,
    observation: &'a mut EncoderObservation,
}

impl ChildCleanup<'_> {
    fn stop(&mut self, child: &mut Option<Child>, cleanup: Instant) {
        let Some(process) = child.as_mut() else {
            return;
        };
        // Inspect only the supervised child's confirmed exit before our kill.
        if (!self.host || self.display) && matches!(self.status, Ok(()) | Err(Failure::At(_))) {
            loop {
                match process.try_wait() {
                    Ok(Some(exit)) => {
                        self.exit(exit);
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

    fn exit(&mut self, exit: std::process::ExitStatus) {
        if exit.code() == Some(5) {
            self.trace.helper_exit(exit.code());
            *self.status = Err(if self.host {
                Failure::Cancelled
            } else {
                Failure::ViewerClosed
            });
        } else if self.window_host && !exit.success() {
            self.trace.helper_exit(exit.code());
            *self.observation = EncoderObservation::failed_exit(exit.code());
        } else if self.d3d11 {
            match exit.code() {
                Some(6) => *self.status = Err(Failure::D3d11Unavailable),
                Some(7) => *self.status = Err(Failure::D3d11DeviceLost),
                _ => (),
            }
        }
    }
}

fn wait_cleanup<T>(
    child: &mut Option<Child>,
    worker: &thread::JoinHandle<T>,
    diagnostics: Option<&thread::JoinHandle<()>>,
    cleanup: Instant,
) -> std::result::Result<(), Failure> {
    loop {
        let reaped = child
            .as_mut()
            .is_none_or(|p| matches!(p.try_wait(), Ok(Some(_))));
        if reaped && worker.is_finished() && diagnostics.is_none_or(thread::JoinHandle::is_finished)
        {
            return Ok(());
        }
        if cleanup.elapsed() >= CLEANUP {
            return Err(Failure::Cleanup);
        }
        thread::sleep(POLL);
    }
}

struct Supervisor {
    child: Option<Child>,
    diagnostics: Option<thread::JoinHandle<()>>,
    monitor: Option<Monitor>,
    activity: Option<super::engine::EngineActivity>,
    socket: Option<TcpStream>,
    waiting: Option<Sender<()>>,
    progress: Progress,
    aborted: Option<Instant>,
    streaming: bool,
    observation: EncoderObservation,
    host: bool,
    channels: bool,
    display: bool,
    transfer: Duration,
    ticks: u32,
    trace: Recorder,
    rx: mpsc::Receiver<Event>,
}

impl Supervisor {
    fn run_loop(&mut self, cancel: &impl Fn() -> bool) -> std::result::Result<(), Failure> {
        loop {
            if cancel() {
                self.trace.interrupt(Cause::Cancelled, None);
                return Err(Failure::Cancelled);
            }
            self.check_deadline(Instant::now())?;
            self.poll_child()?;
            match self.rx.recv_timeout(POLL) {
                Ok(event) => self.handle_event(event, cancel)?,
                Err(RecvTimeoutError::Timeout) => (),
                Err(RecvTimeoutError::Disconnected) => return Ok(()),
            }
        }
    }

    fn check_deadline(&mut self, at: Instant) -> std::result::Result<(), Failure> {
        if let Some(limit) = self.progress.expired(at) {
            self.observation = EncoderObservation::Deadline(limit);
            self.trace.interrupt(
                if limit == super::Limit::Total {
                    Cause::TotalDeadline
                } else {
                    Cause::IdleDeadline
                },
                None,
            );
            return Err(self.progress.failure(Some(limit)));
        }
        Ok(())
    }

    fn poll_child(&mut self) -> std::result::Result<(), Failure> {
        let Some(process) = self.child.as_mut() else {
            return Ok(());
        };
        // Sample before confirming this same child is still alive; discard a
        // racing exit so a reused PID cannot be credited to the helper.
        let snapshot = self.monitor.as_ref().and_then(Monitor::snapshot);
        let child_status = process.try_wait();
        self.record_child_status(&child_status);
        match child_status {
            Ok(Some(status)) if status.success() => {
                self.monitor = None;
                if let Some(reply) = self.waiting.take() {
                    let _ = reply.send(());
                    self.child = None;
                }
            }
            Ok(None) => self.activity = snapshot.or(self.activity),
            Ok(Some(exit)) if self.host && self.channels && exit.code() == Some(5) => {
                return Err(Failure::Cancelled);
            }
            _ => {
                return Err(Failure::At(if self.host {
                    Stage::Encode
                } else {
                    Stage::Decode
                }));
            }
        }
        Ok(())
    }

    fn record_child_status(
        &self,
        child_status: &std::io::Result<Option<std::process::ExitStatus>>,
    ) {
        match child_status {
            Ok(Some(exit)) if !exit.success() => {
                self.trace.helper_exit(exit.code());
                self.trace.interrupt(Cause::HelperExit, None);
            }
            Err(error) => self.trace.error(error),
            _ => (),
        }
    }

    fn handle_event(
        &mut self,
        event: Event,
        cancel: &impl Fn() -> bool,
    ) -> std::result::Result<(), Failure> {
        match event {
            Event::Admit => self.progress.stage = Stage::Connection,
            Event::Abort(at) => {
                self.aborted = Some(at);
                return Err(Failure::At(self.progress.stage));
            }
            Event::Connected(tcp, at) => {
                self.socket = Some(tcp);
                self.progress.phase(
                    at,
                    at + if self.display {
                        pending::FIRST
                    } else {
                        self.transfer
                    },
                );
            }
            Event::Streaming => {
                self.streaming = true;
                let at = Instant::now();
                self.progress.phase(at, at + self.transfer);
            }
            Event::Progress(stage, step, at) => {
                self.check_deadline(at)?;
                self.progress.advance(stage, step, at);
            }
            Event::Launch(command, reply) => {
                if cancel() {
                    self.trace.interrupt(Cause::Cancelled, None);
                    return Err(Failure::Cancelled);
                }
                self.launch(*command, reply)?;
            }
            Event::Wait(reply) => self.waiting = Some(reply),
        }
        Ok(())
    }

    fn launch(
        &mut self,
        mut command: Command,
        reply: Sender<Pipes>,
    ) -> std::result::Result<(), Failure> {
        if self.trace.enabled() {
            command
                .env("STREAM_IO_DESKTOP_TRACE", "1")
                .stderr(Stdio::piped());
        } else {
            command.env_remove("STREAM_IO_DESKTOP_TRACE");
        }
        let process = command.spawn().map_err(|_| Failure::At(Stage::Setup))?;
        let process = self.child.insert(process);
        if let Some(stderr) = process.stderr.take() {
            let sink = self.trace.clone();
            let host = self.host;
            let ticks = self.ticks;
            // Best effort only; failed diagnostics must not change the outcome.
            self.diagnostics = thread::Builder::new()
                .spawn(move || sink.read(stderr, host, ticks))
                .ok();
        }
        let output = process.stdout.take().ok_or(Failure::At(Stage::Setup))?;
        if !self.display {
            self.monitor = Monitor::start(process.id(), self.host);
        }
        let _ = reply.send(Pipes {
            input: process.stdin.take(),
            output,
        });
        Ok(())
    }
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
    fn finish_channels_stops_on_cancellation_and_finishes_other_outcomes() {
        use super::super::gameplay::{Phase, Session};

        for (status, cancelled, expected, requested) in [
            (Ok(()), true, Err(Failure::Cancelled), true),
            (
                Err(Failure::Cancelled),
                false,
                Err(Failure::Cancelled),
                true,
            ),
            (Ok(()), false, Ok(()), false),
            (
                Err(Failure::At(Stage::Encode)),
                false,
                Err(Failure::At(Stage::Encode)),
                false,
            ),
        ] {
            let (_session, handle) = Session::new(Role::Host);
            let observer = handle.clone();
            assert_eq!(
                finish_channels(Some(&handle), status, &|| cancelled),
                expected
            );
            assert_eq!(observer.status().phase, Phase::Ended);
            assert_eq!(observer.requested(), requested);
        }
        assert_eq!(finish_channels(None, Ok(()), &|| true), Ok(()));
    }

    #[test]
    fn successful_shutdown_waits_for_worker() {
        let (release, wait) = mpsc::channel();
        let worker = thread::spawn(move || {
            wait.recv().unwrap();
            (Err("worker stopped".into()), Instant::now())
        });
        let (_events, rx) = mpsc::sync_channel(2);
        let shutdown = ShutdownOwner {
            child: None,
            socket: None,
            diagnostics: None,
            channels: None,
            worker,
            control: Control::new(),
            rx,
            waiting: None,
            monitor: None,
        };
        let (done, completed) = mpsc::channel();
        let runner = thread::spawn(move || {
            let trace = Recorder::default();
            let mut status = Ok(());
            let mut observation = EncoderObservation::Interrupted;
            let result = shutdown.finish(
                &mut ChildCleanup {
                    host: false,
                    display: false,
                    window_host: false,
                    d3d11: false,
                    trace: &trace,
                    status: &mut status,
                    observation: &mut observation,
                },
                &|| false,
            );
            done.send(result.is_ok()).unwrap();
        });
        assert!(matches!(
            completed.recv_timeout(Duration::from_millis(50)),
            Err(RecvTimeoutError::Timeout)
        ));
        release.send(()).unwrap();
        assert_eq!(completed.recv_timeout(Duration::from_secs(2)), Ok(true));
        runner.join().unwrap();
    }

    #[test]
    fn cleanup_requires_both_threads_to_finish_even_when_budget_is_exhausted() {
        fn held_thread() -> (mpsc::Sender<()>, thread::JoinHandle<()>) {
            let (release, wait) = mpsc::channel();
            (
                release,
                thread::spawn(move || {
                    let _ = wait.recv();
                }),
            )
        }
        fn wait_finished(thread: &thread::JoinHandle<()>) {
            let deadline = Instant::now() + Duration::from_secs(30);
            while !thread.is_finished() {
                assert!(Instant::now() < deadline, "released thread did not finish");
                thread::yield_now();
            }
        }

        let (release_worker, worker) = held_thread();
        let (release_diagnostics, diagnostics) = held_thread();
        let mut child = None;
        let expired = Instant::now() - CLEANUP;
        assert_eq!(
            wait_cleanup(&mut child, &worker, None, expired),
            Err(Failure::Cleanup)
        );
        release_worker.send(()).unwrap();
        wait_finished(&worker);
        assert_eq!(
            wait_cleanup(&mut child, &worker, Some(&diagnostics), expired),
            Err(Failure::Cleanup)
        );
        // The worker must also finish when a diagnostics reader is present.
        assert_eq!(
            wait_cleanup(&mut child, &diagnostics, Some(&worker), expired),
            Err(Failure::Cleanup)
        );
        release_diagnostics.send(()).unwrap();
        wait_finished(&diagnostics);
        assert_eq!(
            wait_cleanup(&mut child, &worker, Some(&diagnostics), expired),
            Ok(())
        );
        assert_eq!(wait_cleanup(&mut child, &worker, None, expired), Ok(()));
        worker.join().unwrap();
        diagnostics.join().unwrap();
    }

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
