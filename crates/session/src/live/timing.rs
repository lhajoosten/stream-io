//! PRE1, each packet (including END1), and POST are numbered four-stamp
//! exchanges on the authenticated stream. Keep raw counters in both reports.
use super::{
    Frame, Profile, Report, Result, SessionId,
    gameplay::{Packet, Session},
};
use crate::{receive, record};
use std::io::{ErrorKind, IoSlice, Read, Write};

#[derive(Debug, Clone, Copy)]
pub(super) enum TimingError {
    Clock(ClockError),
    Protocol(ProtocolError),
    Order(OrderError),
}

impl std::fmt::Display for TimingError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Clock(error) => error.message(),
            Self::Protocol(error) => error.message(),
            Self::Order(error) => error.message(),
        })
    }
}
impl std::error::Error for TimingError {}

#[derive(Debug, Clone, Copy)]
pub(super) enum ClockError {
    #[cfg(windows)]
    ClockUnavailable,
    ClockDiscontinuity,
    ReversedHostClock,
}

impl ClockError {
    fn message(self) -> &'static str {
        match self {
            #[cfg(windows)]
            Self::ClockUnavailable => "clock unavailable",
            Self::ClockDiscontinuity => "clock discontinuity",
            Self::ReversedHostClock => "reversed host clock",
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub(super) enum ProtocolError {
    Ack,
    Record,
    Probe,
}

impl ProtocolError {
    fn message(self) -> &'static str {
        match self {
            Self::Ack => "unexpected acknowledgment",
            Self::Record => "unexpected session record",
            Self::Probe => "unexpected probe",
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub(super) enum OrderError {
    UnorderedSend,
    UnexpectedFirstStamp,
    InvalidClosingStamp,
    UnexpectedPriorStamp,
    OverlappingProbe,
    UnorderedProbe,
    CodecOutsideProbes,
    ProbeCount,
    InvalidPipelineTiming,
}

impl OrderError {
    fn message(self) -> &'static str {
        match self {
            Self::UnorderedSend => "unordered send",
            Self::UnexpectedFirstStamp => "unexpected first stamp",
            Self::InvalidClosingStamp => "invalid closing stamp",
            Self::UnexpectedPriorStamp => "unexpected prior stamp",
            Self::OverlappingProbe => "overlapping probe",
            Self::UnorderedProbe => "unordered probe",
            Self::CodecOutsideProbes => "codec outside clock probes",
            Self::ProbeCount => "probe count",
            Self::InvalidPipelineTiming => "invalid pipeline timing",
        }
    }
}

pub(super) const MESSAGE_LEN: usize = 52;

pub(super) struct Exchange<'a> {
    pub tag: &'a [u8; 4],
    pub packet: &'a [u8],
    pub channels: Option<(&'a Session, Frame)>,
    pub trace: Option<(&'a super::trace::Recorder, u32)>,
}

pub(super) struct PipelinedMessage<'a> {
    pub packet: &'a [u8],
    pub end: bool,
}

pub(super) struct AckReply<'a> {
    pub id: &'a SessionId,
    pub channels: Option<(&'a Session, Packet)>,
}

pub(super) struct ReceivedProbe {
    pub h1: u64,
    pub c2: u64,
}

#[derive(Debug)]
pub struct Probe {
    pub h1: u64,
    pub c2: u64,
    pub c3: u64,
    pub h4: u64,
}

#[derive(Default, Debug)]
pub struct Timing {
    pub host_hz: u64,
    pub laptop_hz: u64,
    pub probes: Vec<Probe>,
}

#[cfg(windows)]
fn counter() -> Result<(u64, u64)> {
    use windows_sys::Win32::System::Performance::{
        QueryPerformanceCounter, QueryPerformanceFrequency,
    };
    let (mut value, mut hz) = (0, 0);
    // SAFETY: synchronous kernel32 writes to distinct, aligned live i64
    // stack slots. Neither pointer escapes. No handles or callbacks.
    if unsafe {
        QueryPerformanceFrequency(&mut hz) == 0 || QueryPerformanceCounter(&mut value) == 0
    } || value < 0
        || hz <= 0
    {
        return Err(TimingError::Clock(ClockError::ClockUnavailable).into());
    }
    Ok((value as u64, hz as u64))
}

#[cfg(not(windows))]
fn counter() -> Result<(u64, u64)> {
    // Headless fixture only. Distinct process origins, no physical claims.
    use std::{sync::OnceLock, time::Instant};
    static START: OnceLock<Instant> = OnceLock::new();
    Ok((
        START
            .get_or_init(Instant::now)
            .elapsed()
            .as_nanos()
            .try_into()?,
        1_000_000_000,
    ))
}

fn stamp(hz: &mut u64) -> Result<u64> {
    let (ticks, rate) = counter()?;
    verify_rate(hz, rate)?;
    Ok(ticks)
}
fn verify_rate(hz: &mut u64, rate: u64) -> Result<()> {
    if rate == 0 || (*hz != 0 && *hz != rate) {
        return Err(TimingError::Clock(ClockError::ClockDiscontinuity).into());
    }
    *hz = rate;
    Ok(())
}

fn word(tls: &mut impl Read) -> Result<u64> {
    let mut bytes = [0; 8];
    tls.read_exact(&mut bytes)?;
    Ok(u64::from_be_bytes(bytes))
}

fn message(tag: &[u8; 4], id: &SessionId, fields: [u64; 4]) -> [u8; MESSAGE_LEN] {
    let mut bytes = [0; MESSAGE_LEN];
    bytes[..20].copy_from_slice(&record(tag, id));
    for (slot, value) in bytes[20..].as_chunks_mut::<8>().0.iter_mut().zip(fields) {
        slot.copy_from_slice(&value.to_be_bytes());
    }
    bytes
}

fn receive_opening(
    tls: &mut impl Read,
    id: &SessionId,
    tag: &[u8; 4],
    channels: Option<&Session>,
) -> Result<()> {
    let mut start = [0; 20];
    tls.read_exact(&mut start)?;
    if let Some(session) = channels
        && tag == b"FRM1"
        && start == record(b"STOP", id)
    {
        session.note_host_stop();
        return Err(Box::new(crate::HostStopped));
    }
    if start != record(tag, id) {
        return Err(TimingError::Protocol(ProtocolError::Record).into());
    }
    Ok(())
}

fn write_packet(tls: &mut impl Write, header: &[u8], packet: &[u8]) -> Result<()> {
    let mut parts = &mut [IoSlice::new(header), IoSlice::new(packet)][..];
    while !parts.is_empty() {
        match tls.write_vectored(parts) {
            Ok(0) => return Err(std::io::Error::from(ErrorKind::WriteZero).into()),
            Ok(n) => IoSlice::advance_slices(&mut parts, n),
            Err(e) if e.kind() == ErrorKind::Interrupted => continue,
            Err(e) => return Err(e.into()),
        }
    }
    Ok(())
}

impl Timing {
    fn roundtrip_us(&self) -> Option<u64> {
        // PRE1 is startup. Only report completed video exchanges.
        if self.probes.len() < 2 {
            return None;
        }
        let p = self.probes.last()?;
        us(p.h4.checked_sub(p.h1)?, self.host_hz)
    }

    pub(super) fn exchange(
        &mut self,
        profile: &Profile,
        tls: &mut (impl Read + Write),
        id: &SessionId,
        exchange: Exchange<'_>,
    ) -> Result<()> {
        let Exchange {
            tag,
            packet,
            channels,
            trace,
        } = exchange;
        let n = self.probes.len() as u64;
        let previous = self.probes.last().map_or(0, |p| p.h4);
        if let Some((recorder, _)) = trace {
            recorder.begin(super::Operation::Send);
        }
        let (h1, offer) = profile.try_authorized(|| {
            let start = trace.map(|_| std::time::Instant::now());
            let h1 = stamp(&mut self.host_hz)?;
            tls.write_all(&message(tag, id, [n, self.host_hz, h1, previous]))?;
            tls.write_all(packet)?;
            let offer = channels
                .map(|(session, frame)| {
                    session
                        .offer(tls, id, frame)
                        .map(|challenge| (session, challenge))
                })
                .transpose()?;
            tls.flush()?;
            if let (Some((recorder, tick)), Some(start)) = (trace, start) {
                recorder.sent(tick, start, std::time::Instant::now());
            }
            Ok((h1, offer))
        })?;
        if let Some((recorder, _)) = trace {
            recorder.begin(super::Operation::Ack);
        }
        let (c2, c3) = self.read_ack(tls, id)?;
        let reply = offer
            .map(|(session, challenge)| challenge.answer(tls).map(|answer| (session, answer)))
            .transpose()?;
        let h4 = stamp(&mut self.host_hz)?;
        self.push(Probe { h1, c2, c3, h4 })?;
        if h4 < h1 {
            return Err(TimingError::Clock(ClockError::ReversedHostClock).into());
        }
        if let Some((recorder, _)) = trace {
            recorder.acked(std::time::Instant::now(), None);
        }
        if let Some((session, answer)) = reply {
            profile.try_authorized(|| session.apply(answer, self.roundtrip_us()))?;
        }
        Ok(())
    }

    fn read_ack(&mut self, tls: &mut impl Read, id: &SessionId) -> Result<(u64, u64)> {
        let n = self.probes.len() as u64;
        receive(tls, b"RCV1", id)?;
        if word(tls)? != n {
            return Err(TimingError::Protocol(ProtocolError::Ack).into());
        }
        verify_rate(&mut self.laptop_hz, word(tls)?)?;
        let (c2, c3) = (word(tls)?, word(tls)?);
        Ok((c2, c3))
    }

    /// FRM2 keeps only the previous picture's h1. On a full
    /// window the caller must consume the returned probe before sending
    /// again. Drain that last pending picture before sending END.
    pub(super) fn send_pipelined(
        &mut self,
        tls: &mut impl Write,
        id: &SessionId,
        message_data: PipelinedMessage<'_>,
        pending: &mut Option<u64>,
    ) -> Result<Option<u64>> {
        let PipelinedMessage { packet, end } = message_data;
        let n = self.probes.len() + usize::from(pending.is_some());
        // The first picture has no two-back stamp. END also carries
        // the final picture stamp, after the eight-byte END1 payload.
        let lagged = if n >= 2 { self.probes[n - 2].h4 } else { 0 };
        let h1 = stamp(&mut self.host_hz)?;
        let header = message(b"FRM2", id, [n as u64, self.host_hz, h1, lagged]);
        // Submit the small probe and the access unit together so rustls
        // can fill the first TLS record without a separate header write.
        write_packet(tls, &header, packet)?;
        if end {
            let last = self.probes.last().ok_or("missing final picture")?;
            tls.write_all(&last.h4.to_be_bytes())?;
        }
        tls.flush()?;
        Ok(if end { Some(h1) } else { pending.replace(h1) })
    }

    pub(super) fn confirm_pipelined(
        &mut self,
        tls: &mut impl Read,
        id: &SessionId,
        h1: u64,
    ) -> Result<()> {
        let (c2, c3) = self.read_ack(tls, id)?;
        let h4 = stamp(&mut self.host_hz)?;
        if h4 < h1 || self.probes.last().is_some_and(|p| p.h4 > h4) {
            return Err(TimingError::Clock(ClockError::ReversedHostClock).into());
        }
        self.push_ordered(Probe { h1, c2, c3, h4 })
    }

    pub(super) fn begin(
        &mut self,
        tls: &mut impl Read,
        id: &SessionId,
        tag: &[u8; 4],
        channels: Option<&Session>,
    ) -> Result<u64> {
        receive_opening(tls, id, tag, channels)?;
        if word(tls)? != self.probes.len() as u64 {
            return Err(TimingError::Protocol(ProtocolError::Probe).into());
        }
        verify_rate(&mut self.host_hz, word(tls)?)?;
        let h1 = word(tls)?;
        if tag == b"FRM2" {
            self.begin_pipelined(tls, h1)?;
        } else {
            self.previous(tls, h1)?;
        }
        Ok(h1)
    }

    fn begin_pipelined(&mut self, tls: &mut impl Read, h1: u64) -> Result<()> {
        let lagged = word(tls)?;
        let n = self.probes.len();
        let prior = self.probes.last().ok_or("missing initial probe")?;
        if h1 < prior.h1 {
            return Err(TimingError::Order(OrderError::UnorderedSend).into());
        }
        if n == 1 {
            if lagged != 0 {
                return Err(TimingError::Order(OrderError::UnexpectedFirstStamp).into());
            }
        } else {
            // PRE must finish before the first picture. Other
            // replies must precede the send two pictures ahead.
            let until = if n == 2 { prior.h1 } else { h1 };
            self.close_stamp(n - 2, lagged, until)?;
        }
        Ok(())
    }

    fn close_stamp(&mut self, index: usize, h4: u64, until: u64) -> Result<()> {
        if h4 < self.probes[index].h1 || h4 > until || (index > 0 && h4 < self.probes[index - 1].h4)
        {
            return Err(TimingError::Order(OrderError::InvalidClosingStamp).into());
        }
        self.probes[index].h4 = h4;
        Ok(())
    }

    pub(super) fn previous(&mut self, tls: &mut impl Read, until: u64) -> Result<()> {
        let h4 = word(tls)?;
        match self.probes.len() {
            0 if h4 == 0 => Ok(()),
            0 => Err(TimingError::Order(OrderError::UnexpectedPriorStamp).into()),
            n => self.close_stamp(n - 1, h4, until),
        }
    }

    pub(super) fn received(&mut self) -> Result<u64> {
        stamp(&mut self.laptop_hz)
    }

    pub(super) fn ack(
        &mut self,
        profile: &Profile,
        tls: &mut impl Write,
        reply: AckReply<'_>,
        received: ReceivedProbe,
    ) -> Result<()> {
        let AckReply { id, channels } = reply;
        let ReceivedProbe { h1, c2 } = received;
        let n = self.probes.len() as u64;
        let roundtrip = self.roundtrip_us();
        profile.try_authorized(|| {
            let c3 = stamp(&mut self.laptop_hz)?;
            self.push(Probe { h1, c2, c3, h4: 0 })?;
            tls.write_all(&message(b"RCV1", id, [n, self.laptop_hz, c2, c3]))?;
            if let Some((session, packet)) = channels {
                session.reply(tls, packet, roundtrip)?;
            }
            tls.flush()?;
            Ok(())
        })
    }

    pub(super) fn check_markers(&self, frames: &[Frame], drained: u64) -> Result<()> {
        // Called before END acknowledgment. PRE finished before generation.
        // Each earlier packet probe surrounds delivery to its decoder pipe.
        let first = self.probes.first().ok_or("missing initial probe")?;
        if self.probes.len() != frames.len() + 1 {
            return Err(TimingError::Order(OrderError::ProbeCount).into());
        }
        let start = us(first.h4, self.host_hz).ok_or("invalid host stamp")?;
        let finish = us(drained, self.laptop_hz).ok_or("invalid drain stamp")?;
        for (frame, probe) in frames.iter().zip(&self.probes[1..]) {
            self.check_frame_markers(frame, probe, start, finish)?;
        }
        Ok(())
    }

    fn check_frame_markers(
        &self,
        frame: &Frame,
        probe: &Probe,
        start: u64,
        finish: u64,
    ) -> Result<()> {
        let sent = us(probe.h1, self.host_hz).ok_or("invalid send stamp")?;
        let received = us(probe.c2, self.laptop_hz).ok_or("invalid receive stamp")?;
        let decoded = frame.decoded_us.ok_or("no decode stamp")?;
        if frame.source_us.saturating_add(2) < start
            || frame.encoded_us > sent.saturating_add(2)
            || decoded.saturating_add(2) < received
            || frame.paint_us.unwrap_or(decoded) > finish.saturating_add(2)
        {
            return Err(TimingError::Order(OrderError::CodecOutsideProbes).into());
        }
        Ok(())
    }

    /// Only adjacent pipelined picture probes can overlap. PRE, END
    /// and POST are barriers. Both host stamp sequences stay sorted,
    /// which also preserves the two binary searches for paint bounds.
    pub fn ordered(&self, pipelined: bool) -> bool {
        let probes = &self.probes;
        probes.iter().all(|p| p.h4 >= p.h1 && p.c3 >= p.c2)
            && probes.windows(2).enumerate().all(|(i, pair)| {
                let (a, b) = (&pair[0], &pair[1]);
                let pictures = pipelined && i > 0 && i + 3 < probes.len();
                a.c3 <= b.c2 && a.h1 <= b.h1 && a.h4 <= b.h4 && (pictures || a.h4 <= b.h1)
            })
            && probes.windows(3).all(|p| p[0].h4 <= p[2].h1)
    }

    fn push(&mut self, next: Probe) -> Result<()> {
        if self.probes.last().is_some_and(|p| next.h1 < p.h4) {
            return Err(TimingError::Order(OrderError::OverlappingProbe).into());
        }
        self.push_ordered(next)
    }

    fn push_ordered(&mut self, next: Probe) -> Result<()> {
        if next.c3 < next.c2
            || self
                .probes
                .last()
                .is_some_and(|p| next.c2 < p.c3 || next.h1 < p.h1)
        {
            return Err(TimingError::Order(OrderError::UnorderedProbe).into());
        }
        self.probes.push(next);
        Ok(())
    }
}

pub(super) fn us(ticks: u64, hz: u64) -> Option<u64> {
    (u128::from(ticks) * 1_000_000)
        .checked_div(hz.into())?
        .try_into()
        .ok()
}

impl Report {
    /// Diagnostic monotonic brackets to the GDI paint or DXGI acceptance
    /// specified by the presenter. Assumes continuous counters and microsecond
    /// quantization only. No rate or display qualification. Only the first
    /// picture of an acquisition is eligible, even if it wasn't painted.
    pub fn source_to_paint_us(&self, frame: &Frame) -> Option<(u64, u64)> {
        // Wire order is nondecreasing by source and strictly increasing by tick.
        // Find the first picture without scanning a long idle stretch.
        let first = self
            .frames
            .partition_point(|f| f.source_us < frame.source_us);
        let capture = self.frames.get(first)?;
        if capture.source_us != frame.source_us || capture.tick != frame.tick {
            return None;
        }
        self.picture_to_paint_us(frame)
    }

    /// Raw per-picture bracket for synthetic generation. Use
    /// source_to_paint_us for displays to exclude refreshes.
    pub fn picture_to_paint_us(&self, frame: &Frame) -> Option<(u64, u64)> {
        let paint = frame.paint_us?;
        let t = &self.timing;
        // Both h1 and h4 are independently ordered. Find
        // the tightest two anchors in logarithmic time even for a request
        // near the end of a 234,000-tick session. Keep the two-us margin
        // strict on each side, including clocks with different QPC rates.
        let (left, right) = t.paint_anchors(frame.source_us)?;
        let lo = paint
            .saturating_sub(us(right.c2, t.laptop_hz)?)
            .saturating_sub(2);
        let hi = paint
            .checked_sub(us(left.c3, t.laptop_hz)?)?
            .checked_add(2)?;
        (lo <= hi).then_some((lo, hi))
    }
}

impl Timing {
    fn paint_anchors(&self, source_us: u64) -> Option<(&Probe, &Probe)> {
        let lower = source_us.checked_sub(2)?;
        let upper = source_us.checked_add(2)?;
        let before = self
            .probes
            .partition_point(|p| us(p.h4, self.host_hz).is_some_and(|h4| h4 < lower));
        let after = self
            .probes
            .partition_point(|p| us(p.h1, self.host_hz).is_some_and(|h1| h1 <= upper));
        let left = self.probes.get(before.checked_sub(1)?)?;
        let right = self.probes.get(after)?;
        // An unrepresentable stamp can also stop the second search.
        // Validate the trailing probe, including its rounding margin.
        let end = us(right.h4, self.host_hz)?.checked_add(2)?;
        let start = us(right.h1, self.host_hz)?;
        if start <= upper || end < start {
            return None;
        }
        Some((left, right))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const ID: SessionId = [0x33; 16];

    #[test]
    fn clock_rate_failure_preserves_typed_diagnostic() {
        let error = verify_rate(&mut 1000, 900).unwrap_err();
        assert_eq!(error.to_string(), "clock discontinuity");
        assert_eq!(
            super::super::evidence::classify(error.as_ref()),
            (super::super::evidence::Cause::Clock, None)
        );
    }

    #[test]
    fn synthetic_header_and_packet_survive_short_vectored_writes() {
        use std::io;
        struct Sink {
            bytes: Vec<u8>,
            first: Option<usize>,
        }
        impl Write for Sink {
            fn write(&mut self, _: &[u8]) -> io::Result<usize> {
                panic!("unexpected separate header or packet write")
            }
            fn write_vectored(&mut self, parts: &[IoSlice<'_>]) -> io::Result<usize> {
                if let Some(limit) = self.first.take() {
                    assert_eq!(parts.len(), 2);
                    assert_eq!(parts[0].len(), MESSAGE_LEN);
                    assert_eq!(&*parts[1], b"picture");
                    self.bytes
                        .extend(parts.iter().flat_map(|p| p.iter()).take(limit));
                    return Ok(self.bytes.len());
                }
                self.bytes.write_vectored(parts)
            }
            fn flush(&mut self) -> io::Result<()> {
                Ok(())
            }
        }

        for limit in [0, 10, MESSAGE_LEN, MESSAGE_LEN + 1, MESSAGE_LEN + 7] {
            let mut out = Sink {
                bytes: Vec::new(),
                first: Some(limit),
            };
            let mut t = Timing::default();
            let mut pending = None;
            let result = t.send_pipelined(
                &mut out,
                &ID,
                PipelinedMessage {
                    packet: b"picture",
                    end: false,
                },
                &mut pending,
            );
            if limit == 0 {
                assert!(result.is_err());
                assert_eq!(pending, None);
            } else {
                assert_eq!(result.unwrap(), None);
                let expected = message(b"FRM2", &ID, [0, t.host_hz, pending.unwrap(), 0]);
                assert_eq!(out.bytes, [expected.as_slice(), b"picture"].concat());
            }
        }
    }

    #[test]
    fn delayed_acks_overlap_with_at_most_two_pictures_in_flight() {
        use std::collections::VecDeque;
        // A ready burst, no codec or send cost, independent 40 ms ACK
        // delays. Drive the real send/confirm path with a virtual clock.
        let mut host = Timing::default();
        let mut queue = VecDeque::new();
        let mut now_ms = 0;
        let mut pending = None;
        let confirm = |host: &mut Timing, h1, (ready, n), now: &mut u64| {
            *now = ready;
            let ack = message(b"RCV1", &ID, [n, 1_000_000, n * 2, n * 2 + 1]);
            host.confirm_pipelined(&mut ack.as_slice(), &ID, h1)
                .unwrap();
        };
        confirm(&mut host, 0, (0, 0), &mut now_ms); // PRE
        for n in 1..=900 {
            let mut wire = Vec::new();
            let wait = host
                .send_pipelined(
                    &mut wire,
                    &ID,
                    PipelinedMessage {
                        packet: b"picture",
                        end: false,
                    },
                    &mut pending,
                )
                .unwrap();
            assert_eq!(word(&mut &wire[20..]).unwrap(), n);
            queue.push_back((now_ms + 40, n));
            assert!(queue.len() <= 2);
            if let Some(h1) = wait {
                confirm(&mut host, h1, queue.pop_front().unwrap(), &mut now_ms);
            }
        }
        confirm(
            &mut host,
            pending.take().unwrap(),
            queue.pop_front().unwrap(),
            &mut now_ms,
        );
        assert!(queue.is_empty());
        assert_eq!(host.probes.len(), 901);
        assert_eq!(now_ms, 18_000);
        let serialized_ms = 900 * 40;
        let deadline = super::super::ShareLength::Trial.transfer().as_millis() as u64;
        assert!(now_ms < deadline && deadline < serialized_ms);
    }

    #[test]
    fn cancelled_or_timed_out_ack_stops_with_a_full_window() {
        use std::io::{self, ErrorKind};
        struct Stop(Option<ErrorKind>);
        impl Read for Stop {
            fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
                Err(self.0.take().expect("retried a failed read").into())
            }
        }

        for kind in [ErrorKind::ConnectionAborted, ErrorKind::TimedOut] {
            let mut host = Timing::default();
            let pre = message(b"RCV1", &ID, [0, 1000, 10, 11]);
            host.confirm_pipelined(&mut pre.as_slice(), &ID, 0).unwrap();
            let mut pending = None;
            let mut send = || {
                host.send_pipelined(
                    &mut io::sink(),
                    &ID,
                    PipelinedMessage {
                        packet: b"picture",
                        end: false,
                    },
                    &mut pending,
                )
                .unwrap()
            };
            assert!(send().is_none());
            let first = send().unwrap();
            assert!(pending.is_some());
            // Interrupt before the final byte of a valid reply. Neither
            // picture may contribute a completed probe after teardown.
            let ack = message(b"RCV1", &ID, [1, 1000, 15, 16]);
            let mut partial = ack[..ack.len() - 1].chain(Stop(Some(kind)));
            let error = host
                .confirm_pipelined(&mut partial, &ID, first)
                .unwrap_err();
            assert_eq!(error.downcast_ref::<io::Error>().unwrap().kind(), kind);
            assert_eq!(host.probes.len(), 1);
        }
    }

    #[test]
    fn truncated_wrong_session_stale_or_reordered_ack_never_completes_a_picture() {
        let mut host = Timing::default();
        let first = message(b"RCV1", &ID, [0, 1000, 10, 11]);
        host.confirm_pipelined(&mut first.as_slice(), &ID, 0)
            .unwrap();
        let good = message(b"RCV1", &ID, [1, 1000, 15, 16]);
        for n in 0..good.len() {
            assert!(host.confirm_pipelined(&mut &good[..n], &ID, 0).is_err());
        }
        for bad in [
            first,
            message(b"RCV1", &ID, [2, 1000, 15, 16]),
            message(b"RCV1", &[1; 16], [1, 1000, 15, 16]),
            message(b"RCV1", &ID, [1, 900, 15, 16]),
            message(b"RCV1", &ID, [1, 1000, 9, 10]),
            message(b"RCV1", &ID, [1, 1000, 16, 15]),
        ] {
            assert!(host.confirm_pipelined(&mut bad.as_slice(), &ID, 0).is_err());
        }
        assert_eq!(host.probes.len(), 1);
    }

    #[test]
    fn only_adjacent_synthetic_pictures_may_overlap() {
        let mut t = Timing::default();
        for (h1, h4) in [(0, 10), (10, 30), (20, 40), (30, 50), (50, 60), (60, 70)] {
            t.probes.push(Probe {
                h1,
                c2: h1,
                c3: h1 + 1,
                h4,
            });
        }
        assert!(t.ordered(true));
        assert!(!t.ordered(false));
        for (i, h4) in [(0, 11), (1, 31), (2, 25), (3, 51), (4, 61)] {
            let original = std::mem::replace(&mut t.probes[i].h4, h4);
            assert!(!t.ordered(true));
            t.probes[i].h4 = original;
        }
    }

    #[test]
    fn synthetic_header_rejects_legacy_frame_and_invalid_lagged_stamps() {
        let mut t = Timing::default();
        t.push(Probe {
            h1: 1,
            c2: 5,
            c3: 6,
            h4: 0,
        })
        .unwrap();
        for bad in [
            message(b"FRM1", &ID, [1, 1000, 10, 0]),
            message(b"FRM2", &ID, [1, 1000, 10, 1]),
            message(b"FRM2", &ID, [2, 1000, 10, 0]),
        ] {
            assert!(t.begin(&mut bad.as_slice(), &ID, b"FRM2", None).is_err());
        }
        t.push(Probe {
            h1: 10,
            c2: 7,
            c3: 8,
            h4: 0,
        })
        .unwrap();
        for lagged in [0, 11, 21] {
            let bad = message(b"FRM2", &ID, [2, 1000, 20, lagged]);
            assert!(t.begin(&mut bad.as_slice(), &ID, b"FRM2", None).is_err());
        }
    }
    #[test]
    fn reversed_and_overlapping_probes_fail() {
        let mut t = Timing::default();
        t.push(Probe {
            h1: 1,
            c2: 3,
            c3: 4,
            h4: 2,
        })
        .unwrap();
        for (h1, c2, c3) in [(1, 4, 5), (2, 3, 5), (2, 5, 4)] {
            assert!(t.push(Probe { h1, c2, c3, h4: 6 }).is_err());
        }
        assert!(
            t.previous(&mut 0u64.to_be_bytes().as_slice(), u64::MAX)
                .is_err()
        );
    }

    #[test]
    fn separate_qpc_rates_and_monotonic_brackets() {
        let t = Timing {
            host_hz: 2_000_000,
            laptop_hz: 1_000_000,
            probes: vec![
                Probe {
                    h1: 140,
                    c2: 90,
                    c3: 100,
                    h4: 180,
                },
                Probe {
                    h1: 240,
                    c2: 140,
                    c3: 150,
                    h4: 270,
                },
            ],
        };
        let mut frame = Frame {
            tick: 0,
            source_us: 100,
            encoded_us: 110,
            bytes: 1024,
            decoded_us: Some(145),
            paint_us: Some(160),
        };
        t.check_markers(&[frame], 165).unwrap();
        for bad in [
            Frame {
                source_us: 10,
                ..frame
            },
            Frame {
                encoded_us: 140,
                ..frame
            },
            Frame {
                decoded_us: Some(125),
                ..frame
            },
            Frame {
                paint_us: Some(190),
                ..frame
            },
        ] {
            assert!(t.check_markers(&[bad], 165).is_err());
        }
        let mut report = Report {
            presenter: crate::live::Presenter::Reference,
            gpu_misses: None,
            presentation_stats: None,
            engine_activity: None,
            tcp_rtt_us: None,
            retransmitted_bytes: None,
            preset: crate::live::Preset::Balanced,
            saved: false,
            frames: vec![frame],
            timing: t,
        };
        assert_eq!(report.source_to_paint_us(&frame), Some((18, 62)));
        // Exercise the raw bracket checks independently of frame lookup.
        frame.source_us = 92;
        assert_eq!(report.picture_to_paint_us(&frame), None);
        frame.source_us = u64::MAX;
        assert_eq!(report.picture_to_paint_us(&frame), None);
        frame.source_us = 200;
        report.timing.host_hz = 1_000_000;
        report.timing.probes[1].h4 = u64::MAX;
        assert_eq!(report.picture_to_paint_us(&frame), None);
    }
}
