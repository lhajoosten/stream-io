//! Single-use synthetic trials and separately authorized display sharing.
mod approval;
mod decoder;
mod diagnostics;
pub mod gameplay;
mod network;
mod pending;
mod recovery;
mod share;
mod supervisor;
mod timing;
mod wire;

use self::{approval::Approved, decoder::Receipt, supervisor::Watch, wire::Stream};
use super::{
    Events, IO_TIMEOUT, Profile, Result, Role, SessionId, close_client_inner, close_host_inner,
    open_client_while, open_host_while, receive, record,
};
pub use approval::{Preset, Request};
pub use diagnostics::{Interruption, Limit, Step};
pub use network::NetworkMetrics;
pub use recovery::{Recovery, Retry};
pub use share::{Display, Endpoint, Share, ShareLength};
use std::{
    io::{self, Read, Write},
    thread,
    time::{Duration, Instant},
};
pub use timing::{Probe, Timing};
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
    Cancelled,
    ViewerClosed,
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

#[derive(Debug)]
pub struct Report {
    pub preset: Preset,
    /// Interprets frame markers on the laptop. The host has no local markers
    /// and always uses Reference, independent of the laptop's selection.
    pub presenter: Presenter,
    /// Only available on the laptop after a successful D3D11 trial.
    pub gpu_misses: Option<GpuMisses>,
    /// Local outgoing TCP bytes retransmitted during a synthetic trial.
    /// None for display sharing, unavailable samples or a counter decrease.
    pub retransmitted_bytes: Option<u32>,
    pub saved: bool,
    pub frames: Vec<Frame>,
    pub timing: Timing,
}

impl Request {
    /// Call on a dedicated native worker. Every private-LAN run uses a
    /// fresh local confirmation. Cancellation is polled after the dialog.
    pub fn run(self, cancel: impl Fn() -> bool) -> std::result::Result<Report, Failure> {
        supervisor::run(self.approved(&cancel)?, cancel)
    }

    fn approved(self, cancel: &impl Fn() -> bool) -> std::result::Result<Approved, Failure> {
        if cancel() {
            return Err(Failure::Cancelled);
        }
        let approved = self.approve().map_err(|_| Failure::At(Stage::Approval))?;
        if cancel() {
            return Err(Failure::Cancelled);
        }
        Ok(approved)
    }
}

fn retransmitted_delta(before: Option<u32>, after: Option<u32>) -> Option<u32> {
    after?.checked_sub(before?)
}

#[test]
fn retransmission_samples_distinguish_zero_from_unknown() {
    assert_eq!(retransmitted_delta(Some(42), Some(42)), Some(0));
    assert_eq!(retransmitted_delta(Some(42), Some(1042)), Some(1000));
    assert_eq!(retransmitted_delta(Some(u32::MAX), Some(0)), None);
    assert_eq!(retransmitted_delta(None, Some(42)), None);
    assert_eq!(retransmitted_delta(Some(42), None), None);
}

fn transfer(trial: Approved, watch: Watch) -> Result<(Profile, Report)> {
    let (command, _pin) = trial.command()?;
    let opening = trial.opening();
    let display = trial.display();
    let sample = |socket: &crate::DeadlineSocket| {
        if display {
            None
        } else {
            network::retransmitted_bytes(&socket.tcp)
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
    let mut stream = Stream::new(trial.preset, length);
    let mut timing = Timing::default();
    let mut control = Events::Window(watch.control.clone());
    let cancelled = || watch.control.io_phase().is_err();
    let check = |profile: &Profile| -> Result<()> {
        if cancelled() || profile.binding() != trial.binding {
            return Err("approval changed".into());
        }
        profile.try_authorized(|| Ok(()))
    };
    watch.admit()?;
    let (profile, gpu_misses, retransmitted_bytes) = match trial.request.role {
        Role::Host => {
            let (profile, mut tls, id) = open_host_while(
                &trial.dir,
                LISTEN,
                opening,
                &mut control,
                Some(&mut io::stderr()),
                |profile| check(profile).is_ok(),
            )?;
            check(&profile)?;
            watch.connected(&mut tls.sock, display)?;
            tls.sock.phase(initial, IO_TIMEOUT);
            watch.progress(Stage::Connection)?;
            let before = sample(&tls.sock);
            timing.exchange(&profile, &mut tls, &id, b"PRE1", &[], None)?;
            watch.progress(Stage::Encode)?;
            let mut pipes = profile.try_authorized(|| watch.start(command))?;
            let mut pipe = pipes.output;
            if display {
                // A short identifier for the owner's window. Authentication
                // already checked the complete DER. Keep the parent pipe open
                // through encoder exit so a lost supervisor stops capture.
                let input = pipes.input.as_mut().ok_or("missing owner pipe")?;
                profile.try_authorized(|| {
                    writeln!(
                        input,
                        "{} {}",
                        length.greeting(),
                        share::peer_hint(&profile)
                    )?;
                    input.flush()?;
                    Ok(())
                })?;
                pending::host(&watch, &profile, &mut tls, &id, || stream.next(&mut pipe))?;
                watch.streaming(&mut tls.sock)?;
                tls.sock.phase(length.transfer(), read_cap);
            }
            // Display approval has already read one validated frame. Never
            // queue another frame until this one has been acknowledged.
            let mut buffered = display;
            let mut pending = None;
            loop {
                let read = if !display {
                    watch.observe(Step::EncoderRead)?;
                    stream.next(&mut pipe)
                } else if buffered {
                    buffered = false;
                    Ok(false)
                } else {
                    watch
                        .progress(Stage::Encode)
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
                    if !display {
                        watch.observe(Step::EncoderDrain)?;
                    }
                    if pipe.read(&mut [0])? != 0 {
                        return Err("encoder trailing data".into());
                    }
                    watch.wait()?;
                }
                if display {
                    watch.progress(Stage::Transfer)?;
                    timing.exchange(&profile, &mut tls, &id, b"FRM1", &stream.packet, extension)?;
                } else {
                    if end {
                        watch.observe(Step::Ack)?;
                        let last = pending.take().ok_or("missing final picture")?;
                        timing.confirm_synthetic(&mut tls, &id, last)?;
                    }
                    watch.observe(Step::Send)?;
                    let wait = profile.try_authorized(|| {
                        timing.send_synthetic(&mut tls, &id, &stream.packet, &mut pending, end)
                    })?;
                    if let Some(h1) = wait {
                        watch.observe(if end { Step::DrainAck } else { Step::Ack })?;
                        timing.confirm_synthetic(&mut tls, &id, h1)?;
                    }
                }
                if end {
                    break;
                }
            }
            if display {
                watch.progress(Stage::Completion)?;
            } else {
                watch.observe(Step::Close)?;
            }
            timing.exchange(&profile, &mut tls, &id, b"POST", &[], None)?;
            let retransmitted = retransmitted_delta(before, sample(&tls.sock));
            if !display && !timing.ordered(true) {
                return Err("invalid synthetic timing".into());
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
            (profile, None, retransmitted)
        }
        Role::Laptop => {
            let profile = Profile::load(&trial.dir, Role::Laptop)?;
            check(&profile)?;
            let (profile, mut tls, id) =
                open_client_while(profile, cancelled, opening, true, Some(&control))?;
            check(&profile)?;
            watch.connected(&mut tls.sock, display)?;
            tls.sock.phase(initial, IO_TIMEOUT);
            watch.progress(Stage::Connection)?;
            let before = sample(&tls.sock);
            let h1 = timing.begin(&mut tls, &id, b"PRE1", None)?;
            let c2 = timing.received()?;
            watch.progress(Stage::Decode)?;
            let pipes = profile.try_authorized(|| watch.start(command))?;
            let mut pipe = pipes.input.ok_or("missing decoder pipe")?;
            let (mut window, progress) = (!display).then(decoder::window).unzip();
            let presenter = trial.request.presenter;
            let reader = thread::Builder::new()
                .spawn(move || Receipt::read(pipes.output, length, presenter, progress))?;
            // On failure signal the supervisor before joining the reader.
            // Terminating the decoder also releases its stdout writer.
            let delivery = (|| -> Result<(u64, u64)> {
                timing.ack(&profile, &mut tls, &id, h1, c2, None)?;
                if display {
                    pending::laptop(&watch, &profile, &mut tls, &id)?;
                    watch.streaming(&mut tls.sock)?;
                    tls.sock.phase(length.transfer(), read_cap);
                }
                loop {
                    let tag = if display {
                        watch.progress(Stage::Transfer)?;
                        b"FRM1"
                    } else {
                        watch.observe(Step::Receive)?;
                        b"FRM2"
                    };
                    let h1 = timing.begin(&mut tls, &id, tag, channels)?;
                    let end = stream.next(&mut tls)?;
                    if !display && end {
                        timing.previous(&mut tls, h1)?;
                    }
                    let c2 = timing.received()?;
                    let extension = match (end, channels) {
                        (false, Some(session)) => {
                            let arrived = Instant::now();
                            let frame = *stream.frames.last().ok_or("missing frame")?;
                            let packet = gameplay::Packet::read(&mut tls, &id, frame, arrived)?;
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
                        window.reserve(stream.frames.last().ok_or("missing frame")?.tick)?;
                        watch.control.io_phase()?;
                    }
                    profile.try_authorized(|| {
                        pipe.write_all(&stream.packet)?;
                        Ok(())
                    })?;
                    if end {
                        if !display {
                            watch.observe(Step::DecoderDrain)?;
                        }
                        drop(pipe);
                        watch.wait()?;
                        return Ok((h1, c2));
                    }
                    if !display {
                        watch.observe(Step::Reply)?;
                    }
                    timing.ack(&profile, &mut tls, &id, h1, c2, extension)?;
                }
            })();
            if delivery.is_err() {
                watch.abort();
            }
            let receipt = reader.join().map_err(|_| "decoder reader stopped")?;
            let (h1, c2) = delivery?;
            let receipt = receipt?;
            let gpu_misses = receipt.verify(&mut stream.frames)?;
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
            let h1 = timing.begin(&mut tls, &id, b"POST", None)?;
            let c2 = timing.received()?;
            timing.ack(&profile, &mut tls, &id, h1, c2, None)?;
            receive(&mut tls, b"LAST", &id)?;
            timing.previous(&mut tls, u64::MAX)?;
            let retransmitted = retransmitted_delta(before, sample(&tls.sock));
            if !display && !timing.ordered(true) {
                return Err("invalid synthetic timing".into());
            }
            close_client_inner(&profile, tls, id, &control)?;
            (profile, gpu_misses, retransmitted)
        }
    };
    check(&profile)?;
    Ok((
        profile,
        Report {
            preset: trial.preset,
            presenter: trial.request.presenter,
            gpu_misses,
            retransmitted_bytes,
            saved: false,
            frames: stream.frames,
            timing,
        },
    ))
}
