//! Synthetic and 120 fps view-only hosts. Keep TLS and both clocks on the transfer worker.
//! A single pipe reader borrows the sole packet buffer by ownership transfer.
use super::{
    Profile, Result, SessionId, Step, Stream, Timing, TransportMeasurements, Watch,
    timing::MESSAGE_LEN,
};
use crate::HostStream;
use std::{
    io::{ErrorKind, Read},
    process::ChildStdout,
    sync::mpsc::{Receiver, RecvTimeoutError, sync_channel},
    thread,
    time::{Duration, Instant},
};

// Inspect already decrypted bytes first. With a partial reply, pull at most
// one nonblocking socket read before checking the encoder again. All partial
// bytes stay in rustls for the next poll or the ordinary blocking ACK path.
fn ack_ready(tls: &mut HostStream) -> Result<bool> {
    if tls.conn.process_new_packets()?.plaintext_bytes_to_read() >= MESSAGE_LEN {
        return Ok(true);
    }
    match tls.conn.read_tls(&mut tls.sock) {
        Ok(0) => Err("peer closed before acknowledgment".into()),
        Ok(_) => Ok(tls.conn.process_new_packets()?.plaintext_bytes_to_read() >= MESSAGE_LEN),
        Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::Interrupted) => Ok(false),
        Err(e) => Err(e.into()),
    }
}

fn next(
    ready: &Receiver<Result<(Stream, bool)>>,
    watch: &Watch,
    tls: &mut HostStream,
    id: &SessionId,
    timing: &mut Timing,
    pending: &mut Option<u64>,
) -> Result<(Stream, bool)> {
    let Some(h1) = *pending else {
        return ready.recv()?;
    };
    tls.sock.tcp.set_nonblocking(true)?;
    let mut encoded = None;
    loop {
        watch.control.io_phase()?;
        if ack_ready(tls).inspect_err(|_| watch.trace.begin(super::Operation::Ack))? {
            watch.trace.begin(super::Operation::Ack);
            timing.confirm_pipelined(&mut tls.conn.reader(), id, h1)?;
            if watch.trace.enabled() {
                watch.trace.acked(Instant::now(), None);
            }
            *pending = None;
            watch.trace.begin(super::Operation::EncoderRead);
            break;
        }
        if encoded.is_some() {
            break;
        }
        // Packet arrival wakes immediately. The timeout only rechecks TLS
        // while the pipe is idle. No progress event extends EncoderRead.
        match ready.recv_timeout(Duration::from_millis(1)) {
            Ok(packet) => encoded = Some(packet),
            Err(RecvTimeoutError::Timeout) => (),
            Err(RecvTimeoutError::Disconnected) => return Err("encoder reader stopped".into()),
        }
    }
    tls.sock.tcp.set_nonblocking(false)?;
    match encoded {
        Some(packet) => packet,
        None => ready.recv()?,
    }
}

pub(super) fn send(
    watch: &Watch,
    profile: &Profile,
    tls: &mut HostStream,
    id: &SessionId,
    timing: &mut Timing,
    mut stream: Stream,
    mut pipe: ChildStdout,
) -> Result<(Stream, TransportMeasurements)> {
    let (request, read) = sync_channel::<Stream>(1);
    let (reply, ready) = sync_channel(1);
    let reader = thread::Builder::new().spawn(move || {
        while let Ok(mut stream) = read.recv() {
            let packet = stream.next(&mut pipe).map(|end| (stream, end));
            if reply.send(packet).is_err() {
                break;
            }
        }
        pipe
    })?;
    // Display consent already consumed and validated picture zero. Its
    // SEND/HERE barrier has completed. Submit it before reading again.
    let display = !stream.frames.is_empty();
    let mut transport =
        TransportMeasurements::with_capacity(if display { stream.ticks } else { 0 });
    let observe = |step: Step| {
        if display {
            watch.trace.begin(match step {
                Step::EncoderRead => super::Operation::EncoderRead,
                Step::EncoderDrain => super::Operation::EncoderDrain,
                Step::Send => super::Operation::Send,
                _ => super::Operation::Ack,
            });
        }
        if display {
            watch.progress(step.stage())
        } else {
            watch.observe(step)
        }
    };
    let mut buffered = display;
    let mut pending = None;
    let transfer = (|| -> Result<Stream> {
        loop {
            let end = if buffered {
                buffered = false;
                false
            } else {
                observe(Step::EncoderRead)?;
                request.send(stream)?;
                let end;
                (stream, end) = next(&ready, watch, tls, id, timing, &mut pending)?;
                end
            };
            if end {
                // Do not charge a slow encoder exit to the last picture.
                if let Some(h1) = pending.take() {
                    observe(Step::Ack)?;
                    timing.confirm_pipelined(tls, id, h1)?;
                    if watch.trace.enabled() {
                        watch.trace.acked(Instant::now(), None);
                    }
                }
                return Ok(stream);
            }
            observe(Step::Send)?;
            let (wait, write) = profile.try_authorized(|| {
                let mut writer = rustls::Stream::new(&mut tls.conn, &mut tls.sock);
                let start = display.then(Instant::now);
                let wait =
                    timing.send_pipelined(&mut writer, id, &stream.packet, &mut pending, false)?;
                let elapsed = start.map(|at| {
                    let finish = Instant::now();
                    if let Some(frame) = stream.frames.last() {
                        watch.trace.sent(frame.tick, at, finish);
                    }
                    finish.duration_since(at)
                });
                Ok((wait, elapsed))
            })?;
            let elapsed = if let Some(h1) = wait {
                // Full window. No third read or send until the oldest ACK.
                observe(Step::Ack)?;
                let start = display.then(Instant::now);
                timing.confirm_pipelined(tls, id, h1)?;
                start.map(|at| {
                    let finish = Instant::now();
                    let duration = finish.duration_since(at);
                    watch.trace.acked(finish, Some(duration));
                    duration
                })
            } else {
                None
            };
            if let (Some(duration), Some(frame)) = (write, stream.frames.last()) {
                transport.record(frame.tick, duration, elapsed);
            }
        }
    })();
    drop(request);
    drop(ready);
    if let Err(error) = &transfer {
        watch.trace.error(error.as_ref());
        // If a reply failed while the pipe was blocked, the supervisor must
        // terminate the encoder to release the read before we can join it.
        watch.abort();
    }
    let mut pipe = reader.join().map_err(|_| "encoder reader stopped")?;
    let stream = transfer?;
    observe(Step::EncoderDrain)?;
    if pipe.read(&mut [0])? != 0 {
        return Err("encoder trailing data".into());
    }
    watch.wait()?;
    observe(Step::Send)?;
    let end = profile
        .try_authorized(|| timing.send_pipelined(tls, id, &stream.packet, &mut pending, true))?;
    observe(Step::DrainAck)?;
    timing.confirm_pipelined(tls, id, end.ok_or("missing END stamp")?)?;
    Ok((stream, transport))
}
