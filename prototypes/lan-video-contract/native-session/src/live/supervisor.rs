//! The caller owns the only child. The I/O worker can block on pipes or
//! TLS but cannot launch, save or retry independently after cancellation.
use super::{Approved, Failure, IO_TIMEOUT, LISTEN, Profile, Report, Result, Role, Stage, pending};
use crate::{DeadlineSocket, host::Control};
use std::{
    net::{Shutdown, TcpStream},
    process::{Child, ChildStdin, ChildStdout, Command},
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
    Connected(TcpStream),
    Streaming,
    Progress(Stage, Instant),
    Admit,
    Abort,
    Launch(Box<Command>, Sender<Pipes>),
    Wait(Sender<()>),
}

pub(super) struct Watch {
    events: SyncSender<Event>,
    pub control: Arc<Control>,
}

impl Watch {
    fn send(&self, event: Event) -> Result<()> {
        self.events
            .send(event)
            .map_err(|_| "supervisor stopped".into())
    }
    pub fn abort(&self) {
        let _ = self.send(Event::Abort);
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
        self.send(Event::Connected(socket.tcp.try_clone()?))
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
        self.send(Event::Progress(stage, Instant::now() + IO_TIMEOUT))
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
    let save = trial.request.save_working;
    let host = trial.request.role == Role::Host;
    let display = trial.display();
    let channels = trial.channels().map(|session| session.handle());
    let started = Instant::now();
    let transfer = trial.length().transfer();
    let limit = Instant::now() + 4 * IO_TIMEOUT + if host { LISTEN } else { Duration::ZERO };
    let (tx, rx) = mpsc::sync_channel(2);
    let watch = Watch {
        events: tx,
        control: Control::new(),
    };
    let control = watch.control.clone();
    let worker = thread::Builder::new()
        .spawn(move || super::transfer(trial, watch))
        .map_err(|_| Failure::At(Stage::Setup))?;

    let mut child: Option<Child> = None;
    let mut socket = None;
    let mut waiting: Option<Sender<()>> = None;
    let mut stage = Stage::Setup;
    let mut end = limit;
    let mut deadline = limit;
    let mut status = loop {
        if cancel() {
            break Err(Failure::Cancelled);
        }
        if Instant::now() >= deadline {
            break Err(Failure::Timeout(stage));
        }
        if let Some(process) = child.as_mut() {
            match process.try_wait() {
                Ok(Some(status)) if status.success() => {
                    if let Some(reply) = waiting.take() {
                        let _ = reply.send(());
                        child = None;
                    }
                }
                Ok(None) => (),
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
            Ok(Event::Admit) => stage = Stage::Connection,
            Ok(Event::Abort) => break Err(Failure::At(stage)),
            Ok(Event::Connected(tcp)) => {
                socket = Some(tcp);
                end = Instant::now() + if display { pending::FIRST } else { transfer };
                deadline = end.min(Instant::now() + IO_TIMEOUT);
            }
            Ok(Event::Streaming) => {
                end = Instant::now() + transfer;
                deadline = end.min(Instant::now() + IO_TIMEOUT);
            }
            Ok(Event::Progress(next, until)) => {
                stage = next;
                deadline = end.min(until);
            }
            Ok(Event::Launch(mut command, reply)) => {
                if cancel() {
                    break Err(Failure::Cancelled);
                }
                let Ok(process) = command.spawn() else {
                    break Err(Failure::At(Stage::Setup));
                };
                let process = child.insert(process);
                let Some(output) = process.stdout.take() else {
                    break Err(Failure::At(Stage::Setup));
                };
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
        // Broken pipe may race a local viewer Disconnect or encoder Stop.
        // Only a confirmed local code 5 identifies it. Never infer peer intent.
        if (!host || display) && matches!(status, Ok(()) | Err(Failure::At(_))) {
            loop {
                match process.try_wait() {
                    Ok(Some(exit)) if exit.code() == Some(5) => {
                        status = Err(if host {
                            Failure::Cancelled
                        } else {
                            Failure::ViewerClosed
                        });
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
        if reaped && worker.is_finished() {
            break;
        }
        if cleanup.elapsed() >= CLEANUP {
            return Err(Failure::Cleanup);
        }
        thread::sleep(POLL);
    }
    let result = worker.join().map_err(|_| Failure::Cleanup)?;
    if channels.is_some()
        && matches!(status, Ok(()) | Err(Failure::At(_)))
        && let Err(error) = &result
        && ((error.is::<crate::ListenerExpired>() && started.elapsed() >= LISTEN)
            || error.downcast_ref::<std::io::Error>().is_some_and(|e| {
                matches!(
                    e.kind(),
                    std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock
                )
            }))
    {
        return Err(Failure::Timeout(stage));
    }
    status?;
    let (profile, mut report): (Profile, Report) = result.map_err(|_| Failure::At(stage))?;
    if cancel() {
        return Err(Failure::Cancelled);
    }
    if save {
        super::approval::save(&profile, report.preset).map_err(|_| Failure::At(Stage::Save))?;
        report.saved = true;
    }
    Ok(report)
}
