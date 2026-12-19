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
    sync::mpsc::{Receiver, RecvTimeoutError, SyncSender, sync_channel},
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
        Ok(0) => Err(super::transfer::TransferError::PeerClosedBeforeAck.into()),
        Ok(_) => Ok(tls.conn.process_new_packets()?.plaintext_bytes_to_read() >= MESSAGE_LEN),
        Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::Interrupted) => Ok(false),
        Err(e) => Err(e.into()),
    }
}

pub(super) struct SendPath<'a> {
    pub watch: &'a Watch,
    pub profile: &'a Profile,
    pub tls: &'a mut HostStream,
    pub id: &'a SessionId,
    pub timing: &'a mut Timing,
}

struct Pipeline<'a> {
    path: SendPath<'a>,
    pending: Option<u64>,
    display: bool,
    transport: TransportMeasurements,
}

pub(super) fn send(
    path: SendPath<'_>,
    stream: Stream,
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
    // Display consent already consumed the first validated picture.
    let display = !stream.frames.is_empty();
    let mut pipeline = Pipeline {
        path,
        pending: None,
        display,
        transport: TransportMeasurements::with_capacity(if display { stream.ticks } else { 0 }),
    };
    let transfer = pipeline.transfer(stream, &request, &ready);
    drop(request);
    drop(ready);
    if let Err(error) = &transfer {
        pipeline.path.watch.trace.error(error.as_ref());
        // Release a reader blocked in a pipe before joining it.
        pipeline.path.watch.abort();
    }
    let mut pipe = reader
        .join()
        .map_err(|_| super::transfer::TransferError::EncoderReaderStopped)?;
    let stream = transfer?;
    pipeline.finish(&stream, &mut pipe)?;
    Ok((stream, pipeline.transport))
}

impl Pipeline<'_> {
    fn observe(&self, step: Step) -> Result<()> {
        let watch = self.path.watch;
        if self.display {
            watch.trace.begin(match step {
                Step::EncoderRead => super::Operation::EncoderRead,
                Step::EncoderDrain => super::Operation::EncoderDrain,
                Step::Send => super::Operation::Send,
                _ => super::Operation::Ack,
            });
            watch.progress(step.stage())
        } else {
            watch.observe(step)
        }
    }

    fn next(&mut self, ready: &Receiver<Result<(Stream, bool)>>) -> Result<(Stream, bool)> {
        let Some(h1) = self.pending else {
            return ready.recv()?;
        };
        self.path.tls.sock.tcp.set_nonblocking(true)?;
        let encoded = self.poll_until_ready(ready, h1)?;
        self.path.tls.sock.tcp.set_nonblocking(false)?;
        match encoded {
            Some(packet) => packet,
            None => ready.recv()?,
        }
    }

    fn poll_until_ready(
        &mut self,
        ready: &Receiver<Result<(Stream, bool)>>,
        h1: u64,
    ) -> Result<Option<Result<(Stream, bool)>>> {
        let mut encoded = None;
        loop {
            self.path.watch.control.io_phase()?;
            if self.poll_ack(h1)? {
                break;
            }
            if encoded.is_some() {
                break;
            }
            // Wake on packet arrival and recheck TLS while the pipe is idle.
            match ready.recv_timeout(Duration::from_millis(1)) {
                Ok(packet) => encoded = Some(packet),
                Err(RecvTimeoutError::Timeout) => (),
                Err(RecvTimeoutError::Disconnected) => {
                    return Err(super::transfer::TransferError::EncoderReaderStopped.into());
                }
            }
        }
        Ok(encoded)
    }

    fn poll_ack(&mut self, h1: u64) -> Result<bool> {
        if ack_ready(self.path.tls)
            .inspect_err(|_| self.path.watch.trace.begin(super::Operation::Ack))?
        {
            self.path.watch.trace.begin(super::Operation::Ack);
            self.path.timing.confirm_pipelined(
                &mut self.path.tls.conn.reader(),
                self.path.id,
                h1,
            )?;
            if self.path.watch.trace.enabled() {
                self.path.watch.trace.acked(Instant::now(), None);
            }
            self.pending = None;
            self.path.watch.trace.begin(super::Operation::EncoderRead);
            return Ok(true);
        }
        Ok(false)
    }

    fn transfer(
        &mut self,
        mut stream: Stream,
        request: &SyncSender<Stream>,
        ready: &Receiver<Result<(Stream, bool)>>,
    ) -> Result<Stream> {
        let mut buffered = self.display;
        loop {
            let end = if buffered {
                buffered = false;
                false
            } else {
                self.observe(Step::EncoderRead)?;
                request.send(stream)?;
                let end;
                (stream, end) = self.next(ready)?;
                end
            };
            if end {
                // Do not charge a slow encoder exit to the last picture.
                self.drain_pending()?;
                return Ok(stream);
            }
            self.send_frame(&stream)?;
        }
    }

    fn drain_pending(&mut self) -> Result<()> {
        if let Some(h1) = self.pending.take() {
            self.observe(Step::Ack)?;
            self.path
                .timing
                .confirm_pipelined(self.path.tls, self.path.id, h1)?;
            if self.path.watch.trace.enabled() {
                self.path.watch.trace.acked(Instant::now(), None);
            }
        }
        Ok(())
    }

    fn send_frame(&mut self, stream: &Stream) -> Result<()> {
        self.observe(Step::Send)?;
        let (wait, write) = self.path.profile.try_authorized(|| {
            let mut writer = rustls::Stream::new(&mut self.path.tls.conn, &mut self.path.tls.sock);
            let start = self.display.then(Instant::now);
            let wait = self.path.timing.send_pipelined(
                &mut writer,
                self.path.id,
                super::timing::PipelinedMessage {
                    packet: &stream.packet,
                    end: false,
                },
                &mut self.pending,
            )?;
            let elapsed = start.map(|at| {
                let finish = Instant::now();
                if let Some(frame) = stream.frames.last() {
                    self.path.watch.trace.sent(frame.tick, at, finish);
                }
                finish.duration_since(at)
            });
            Ok((wait, elapsed))
        })?;
        let elapsed = if let Some(h1) = wait {
            // Full window: acknowledge before submitting another picture.
            self.observe(Step::Ack)?;
            let start = self.display.then(Instant::now);
            self.path
                .timing
                .confirm_pipelined(self.path.tls, self.path.id, h1)?;
            start.map(|at| {
                let finish = Instant::now();
                let duration = finish.duration_since(at);
                self.path.watch.trace.acked(finish, Some(duration));
                duration
            })
        } else {
            None
        };
        if let (Some(duration), Some(frame)) = (write, stream.frames.last()) {
            self.transport.record(frame.tick, duration, elapsed);
        }
        Ok(())
    }

    fn finish(&mut self, stream: &Stream, pipe: &mut ChildStdout) -> Result<()> {
        self.observe(Step::EncoderDrain)?;
        if pipe.read(&mut [0])? != 0 {
            return Err(super::transfer::TransferError::EncoderTrailingData.into());
        }
        self.path.watch.wait()?;
        self.observe(Step::Send)?;
        let end = self.path.profile.try_authorized(|| {
            self.path.timing.send_pipelined(
                self.path.tls,
                self.path.id,
                super::timing::PipelinedMessage {
                    packet: &stream.packet,
                    end: true,
                },
                &mut self.pending,
            )
        })?;
        self.observe(Step::DrainAck)?;
        self.path.timing.confirm_pipelined(
            self.path.tls,
            self.path.id,
            end.ok_or("missing END stamp")?,
        )?;
        Ok(())
    }
}
