//! PRE1, each packet (including END1), and POST are numbered four-stamp
//! exchanges on the authenticated stream. Keep raw counters in both reports.
use super::{
    Frame, Profile, Report, Result, SessionId,
    gameplay::{Packet, Session},
};
use crate::{receive, record};
use std::io::{Read, Write};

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
        return Err("clock unavailable".into());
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
        return Err("clock discontinuity".into());
    }
    *hz = rate;
    Ok(())
}

fn word(tls: &mut impl Read) -> Result<u64> {
    let mut bytes = [0; 8];
    tls.read_exact(&mut bytes)?;
    Ok(u64::from_be_bytes(bytes))
}

fn message(tag: &[u8; 4], id: &SessionId, fields: [u64; 4]) -> [u8; 52] {
    let mut bytes = [0; 52];
    bytes[..20].copy_from_slice(&record(tag, id));
    for (slot, value) in bytes[20..].as_chunks_mut::<8>().0.iter_mut().zip(fields) {
        slot.copy_from_slice(&value.to_be_bytes());
    }
    bytes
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
        tag: &[u8; 4],
        packet: &[u8],
        channels: Option<(&Session, Frame)>,
    ) -> Result<()> {
        let n = self.probes.len() as u64;
        let previous = self.probes.last().map_or(0, |p| p.h4);
        let (h1, offer) = profile.try_authorized(|| {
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
            Ok((h1, offer))
        })?;
        receive(tls, b"RCV1", id)?;
        if word(tls)? != n {
            return Err("unexpected acknowledgment".into());
        }
        verify_rate(&mut self.laptop_hz, word(tls)?)?;
        let (c2, c3) = (word(tls)?, word(tls)?);
        let reply = offer
            .map(|(session, challenge)| challenge.answer(tls).map(|answer| (session, answer)))
            .transpose()?;
        let h4 = stamp(&mut self.host_hz)?;
        self.push(Probe { h1, c2, c3, h4 })?;
        if h4 < h1 {
            return Err("reversed host clock".into());
        }
        if let Some((session, answer)) = reply {
            profile.try_authorized(|| session.apply(answer, self.roundtrip_us()))?;
        }
        Ok(())
    }

    pub(super) fn begin(
        &mut self,
        tls: &mut impl Read,
        id: &SessionId,
        tag: &[u8; 4],
        channels: Option<&Session>,
    ) -> Result<u64> {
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
            return Err("unexpected session record".into());
        }
        if word(tls)? != self.probes.len() as u64 {
            return Err("unexpected probe".into());
        }
        verify_rate(&mut self.host_hz, word(tls)?)?;
        let h1 = word(tls)?;
        self.previous(tls)?;
        Ok(h1)
    }

    pub(super) fn previous(&mut self, tls: &mut impl Read) -> Result<()> {
        let h4 = word(tls)?;
        match self.probes.last_mut() {
            Some(p) if h4 >= p.h1 => p.h4 = h4,
            None if h4 == 0 => (),
            _ => return Err("invalid closing stamp".into()),
        }
        Ok(())
    }

    pub(super) fn received(&mut self) -> Result<u64> {
        stamp(&mut self.laptop_hz)
    }

    pub(super) fn ack(
        &mut self,
        profile: &Profile,
        tls: &mut impl Write,
        id: &SessionId,
        h1: u64,
        c2: u64,
        channels: Option<(&Session, Packet)>,
    ) -> Result<()> {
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
            return Err("probe count".into());
        }
        let start = us(first.h4, self.host_hz).ok_or("invalid host stamp")?;
        let finish = us(drained, self.laptop_hz).ok_or("invalid drain stamp")?;
        for (frame, probe) in frames.iter().zip(&self.probes[1..]) {
            let sent = us(probe.h1, self.host_hz).ok_or("invalid send stamp")?;
            let received = us(probe.c2, self.laptop_hz).ok_or("invalid receive stamp")?;
            let decoded = frame.decoded_us.ok_or("no decode stamp")?;
            if frame.source_us.saturating_add(2) < start
                || frame.encoded_us > sent.saturating_add(2)
                || decoded.saturating_add(2) < received
                || frame.paint_us.unwrap_or(decoded) > finish.saturating_add(2)
            {
                return Err("codec outside clock probes".into());
            }
        }
        Ok(())
    }

    fn push(&mut self, next: Probe) -> Result<()> {
        if next.c3 < next.c2
            || self
                .probes
                .last()
                .is_some_and(|p| next.c2 < p.c3 || next.h1 < p.h4)
        {
            return Err("unordered probe".into());
        }
        self.probes.push(next);
        Ok(())
    }
}

fn us(ticks: u64, hz: u64) -> Option<u64> {
    (u128::from(ticks) * 1_000_000)
        .checked_div(hz.into())?
        .try_into()
        .ok()
}

impl Report {
    /// Diagnostic monotonic brackets, conditional on continuous counters
    /// and microsecond quantization only. No rate or display qualification.
    pub fn source_to_paint_us(&self, frame: &Frame) -> Option<(u64, u64)> {
        let paint = frame.paint_us?;
        let t = &self.timing;
        // A completed exchange has ordered, non-overlapping probes. Find
        // the tightest two anchors in logarithmic time even for a request
        // near the end of a 234,000-tick session. Keep the two-us margin
        // strict on each side, including clocks with different QPC rates.
        let lower = frame.source_us.checked_sub(2)?;
        let upper = frame.source_us.checked_add(2)?;
        let before = t
            .probes
            .partition_point(|p| us(p.h4, t.host_hz).is_some_and(|h4| h4 < lower));
        let after = t
            .probes
            .partition_point(|p| us(p.h1, t.host_hz).is_some_and(|h1| h1 <= upper));
        let left = t.probes.get(before.checked_sub(1)?)?;
        let right = t.probes.get(after)?;
        // An unrepresentable stamp can also stop the second search.
        // Validate the trailing probe, including its rounding margin.
        let end = us(right.h4, t.host_hz)?.checked_add(2)?;
        let start = us(right.h1, t.host_hz)?;
        if start <= upper || end < start {
            return None;
        }
        let lo = paint
            .saturating_sub(us(right.c2, t.laptop_hz)?)
            .saturating_sub(2);
        let hi = paint
            .checked_sub(us(left.c3, t.laptop_hz)?)?
            .checked_add(2)?;
        (lo <= hi).then_some((lo, hi))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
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
        assert!(t.previous(&mut 0u64.to_be_bytes().as_slice()).is_err());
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
            preset: crate::live::Preset::Balanced,
            saved: false,
            frames: vec![frame],
            timing: t,
        };
        assert_eq!(report.source_to_paint_us(&frame), Some((18, 62)));
        frame.source_us = 92;
        assert_eq!(report.source_to_paint_us(&frame), None);
        frame.source_us = u64::MAX;
        assert_eq!(report.source_to_paint_us(&frame), None);
        frame.source_us = 200;
        report.timing.host_hz = 1_000_000;
        report.timing.probes[1].h4 = u64::MAX;
        assert_eq!(report.source_to_paint_us(&frame), None);
    }
}
