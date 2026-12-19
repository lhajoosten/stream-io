//! Single-pass pipe framing. Validate independently at both ends of TLS.
use super::{Result, ShareLength};
use std::io::Read;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum FrameError {
    InvalidTick,
    InvalidTotal,
    WrongBitrate,
    InvalidTimestamp,
    InvalidSize,
    InvalidPicture,
    SourceOverrun,
}

impl std::fmt::Display for FrameError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::InvalidTick => "invalid tick",
            Self::InvalidTotal => "invalid total",
            Self::WrongBitrate => "wrong live bitrate",
            Self::InvalidTimestamp => "invalid live timestamp",
            Self::InvalidSize => "invalid live size",
            Self::InvalidPicture => "unexpected Annex B unit",
            Self::SourceOverrun => "display source overrun",
        })
    }
}

impl std::error::Error for FrameError {}

const HEADER: usize = 32;
const MAX_BODY: usize = 1 << 20;

#[derive(Clone, Copy, Debug)]
pub struct Frame {
    pub tick: u32,
    pub source_us: u64,
    pub encoded_us: u64,
    pub bytes: u32,
    /// Available on the laptop only.
    pub decoded_us: Option<u64>,
    /// First credited GDI paint or DXGI submission accepted for this picture,
    /// according to Report::presenter. Neither confirms scanout.
    pub paint_us: Option<u64>,
}

pub(super) struct Stream {
    pub frames: Vec<Frame>,
    pub packet: Vec<u8>,
    bitrate: u32,
    pub ticks: u32,
    source_span_us: Option<u64>,
}

impl Stream {
    pub fn new(bitrate: u32, length: ShareLength, high_rate: bool) -> Self {
        Self {
            frames: Vec::new(),
            packet: Vec::with_capacity(MAX_BODY + HEADER),
            bitrate,
            ticks: if high_rate {
                length.ticks_120()
            } else {
                length.ticks()
            },
            source_span_us: (high_rate || length != ShareLength::Trial)
                .then_some(u64::from(length.seconds()) * 1_000_000),
        }
    }

    /// True only for a matching END1. No read-ahead or resynchronization.
    pub fn next(&mut self, input: &mut impl Read) -> Result<bool> {
        let Some(tick) = self.read_prefix(input)? else {
            return Ok(true);
        };
        let packet = &mut self.packet;
        packet.resize(HEADER, 0);
        input.read_exact(&mut packet[8..])?;
        let bitrate = u32::from_be_bytes(packet[8..12].try_into()?);
        let source_us = u64::from_be_bytes(packet[12..20].try_into()?);
        let encoded_us = u64::from_be_bytes(packet[20..28].try_into()?);
        let bytes = u32::from_be_bytes(packet[28..32].try_into()?);
        self.validate_header(bitrate, source_us, encoded_us, bytes)?;
        let packet = &mut self.packet;
        packet.resize(HEADER + bytes as usize, 0);
        input.read_exact(&mut packet[HEADER..])?;
        if !picture(&packet[HEADER..], tick == 0) {
            return Err(FrameError::InvalidPicture.into());
        }
        self.frames.push(Frame {
            tick,
            source_us,
            encoded_us,
            bytes,
            decoded_us: None,
            paint_us: None,
        });
        Ok(false)
    }
    fn read_prefix(&mut self, input: &mut impl Read) -> Result<Option<u32>> {
        let packet = &mut self.packet;
        packet.resize(8, 0);
        input.read_exact(packet)?;
        let tick = u32::from_be_bytes(packet[4..8].try_into()?);
        if &packet[..4] == b"END1" {
            if tick == 0 || tick as usize != self.frames.len() {
                return Err(FrameError::InvalidTotal.into());
            }
            return Ok(None);
        }
        if &packet[..4] != b"SIO1"
            || tick >= self.ticks
            || self.frames.last().map_or(tick != 0, |f| tick <= f.tick)
        {
            return Err(FrameError::InvalidTick.into());
        }
        Ok(Some(tick))
    }

    fn validate_header(
        &self,
        bitrate: u32,
        source_us: u64,
        encoded_us: u64,
        bytes: u32,
    ) -> Result<()> {
        // The transfer deadline allows drain time, never more acquisition
        // time. Both peers also reject a source span over the session limit.
        if let Some(limit) = self.source_span_us
            && self
                .frames
                .first()
                .is_some_and(|first| source_us.saturating_sub(first.source_us) > limit)
        {
            return Err(FrameError::SourceOverrun.into());
        }
        if bitrate != self.bitrate {
            return Err(FrameError::WrongBitrate.into());
        }
        if encoded_us < source_us
            || self
                .frames
                .last()
                .is_some_and(|f| f.source_us > source_us || f.encoded_us > encoded_us)
        {
            return Err(FrameError::InvalidTimestamp.into());
        }
        if !(1..=MAX_BODY as u32).contains(&bytes) {
            return Err(FrameError::InvalidSize.into());
        }
        Ok(())
    }
}

// Screen NAL framing and require in-band parameter sets before the first
// IDR. Resolution, reference structure and decoded ticks belong to the codec.
fn picture(body: &[u8], first: bool) -> bool {
    if !body.starts_with(&[0, 0, 1]) && !body.starts_with(&[0, 0, 0, 1]) {
        return false;
    }
    let mut state = PictureState::default();
    for (i, _) in body.windows(3).enumerate().filter(|(_, b)| *b == [0, 0, 1]) {
        let Some(&header) = body.get(i + 3) else {
            return false;
        };
        if !state.accept(header, first) {
            return false;
        }
    }
    state.slice
}

#[derive(Default)]
struct PictureState {
    sps: bool,
    pps: bool,
    slice: bool,
}

impl PictureState {
    fn accept(&mut self, header: u8, first: bool) -> bool {
        if header & 128 != 0 {
            return false;
        }
        match header & 31 {
            7 => self.sps = true,
            8 => self.pps = self.sps,
            5 if !first || self.pps => self.slice = true,
            1 if !first => self.slice = true,
            6 | 9 | 10 | 11 | 12 => (),
            _ => return false,
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn packet(tick: u32) -> Vec<u8> {
        let au = b"\0\0\0\x01\x67x\0\0\x01\x68y\0\0\x01\x65z";
        [
            b"SIO1".as_slice(),
            &tick.to_be_bytes(),
            &8_000_000u32.to_be_bytes(),
            &1u64.to_be_bytes(),
            &2u64.to_be_bytes(),
            &(au.len() as u32).to_be_bytes(),
            au,
        ]
        .concat()
    }
    #[test]
    fn frame_failures_preserve_typed_evidence_and_transport_errors() {
        use super::super::evidence::{Cause, classify};
        let fresh = || Stream::new(8_000_000, ShareLength::Trial, false);
        let mut cases = Vec::new();
        let mut bad = packet(1);
        cases.push((bad.clone(), Cause::InvalidTick));
        cases.push((b"END1\0\0\0\0".to_vec(), Cause::InvalidTotal));
        bad = packet(0);
        bad[8..12].copy_from_slice(&1u32.to_be_bytes());
        cases.push((bad.clone(), Cause::WrongBitrate));
        bad = packet(0);
        bad[20..28].copy_from_slice(&0u64.to_be_bytes());
        cases.push((bad.clone(), Cause::InvalidTimestamp));
        bad = packet(0);
        bad[28..32].copy_from_slice(&0u32.to_be_bytes());
        cases.push((bad.clone(), Cause::InvalidSize));
        bad = packet(0);
        bad[32] = 42;
        cases.push((bad, Cause::InvalidPicture));
        cases.push((packet(0)[..10].to_vec(), Cause::UnexpectedEof));
        for (bytes, cause) in cases {
            let error = fresh().next(&mut bytes.as_slice()).unwrap_err();
            assert_eq!(classify(error.as_ref()), (cause, None));
        }
        let mut stream = Stream::new(8_000_000, ShareLength::UpTo65Minutes, false);
        stream.next(&mut packet(0).as_slice()).unwrap();
        let mut late = packet(1);
        late[12..20].copy_from_slice(&3_900_000_002u64.to_be_bytes());
        late[20..28].copy_from_slice(&3_900_000_003u64.to_be_bytes());
        let error = stream.next(&mut late.as_slice()).unwrap_err();
        assert_eq!(classify(error.as_ref()), (Cause::SourceOverrun, None));
    }

    #[test]
    fn minute_choices_enforce_tick_and_source_span_bounds() {
        for length in [
            ShareLength::OneMinute,
            ShareLength::FiveMinutes,
            ShareLength::FifteenMinutes,
            ShareLength::SixtyMinutes,
        ] {
            for fast in [false, true] {
                let rate = if fast { 60_000_000u32 } else { 8_000_000 };
                let mut stream = Stream::new(rate, length, fast);
                assert_eq!(stream.ticks, length.seconds() * if fast { 120 } else { 60 });
                let mut first = packet(0);
                first[8..12].copy_from_slice(&rate.to_be_bytes());
                assert!(!stream.next(&mut first.as_slice()).unwrap());
                let mut late = first.clone();
                late[4..8].copy_from_slice(&1u32.to_be_bytes());
                let timestamp = u64::from(length.seconds()) * 1_000_000 + 2;
                late[12..20].copy_from_slice(&timestamp.to_be_bytes());
                late[20..28].copy_from_slice(&timestamp.to_be_bytes());
                assert!(stream.next(&mut late.as_slice()).is_err());
                let mut over = first;
                over[4..8].copy_from_slice(&stream.ticks.to_be_bytes());
                assert!(stream.next(&mut over.as_slice()).is_err());
            }
        }
    }

    #[test]
    fn full_session_preserves_all_ids_with_one_bounded_packet() {
        full_session(false, 60, 234_000);
        full_session(true, 120, 468_000);
    }

    fn full_session(high_rate: bool, fps: u64, ticks: u32) {
        use std::fmt::Write;
        let length = ShareLength::UpTo65Minutes;
        let mut stream = Stream::new(
            if high_rate { 60_000_000 } else { 8_000_000 },
            length,
            high_rate,
        );
        assert_eq!(stream.ticks, ticks);
        let capacity = stream.packet.capacity();
        let mut frame = packet(0);
        if high_rate {
            frame[8..12].copy_from_slice(&60_000_000u32.to_be_bytes());
        }
        let mut receipts = String::new();
        for tick in 0..ticks {
            let time = u64::from(tick) * 1_000_000 / fps;
            frame[4..8].copy_from_slice(&tick.to_be_bytes());
            frame[12..20].copy_from_slice(&time.to_be_bytes());
            frame[20..28].copy_from_slice(&(time + 1).to_be_bytes());
            assert!(!stream.next(&mut frame.as_slice()).unwrap());
            assert_eq!(stream.packet.capacity(), capacity);
            writeln!(receipts, "FRAME {tick} {} {}", time + 2, time + 3).unwrap();
        }
        assert_eq!(stream.frames.len(), ticks as usize);
        frame[4..8].copy_from_slice(&ticks.to_be_bytes());
        assert!(stream.next(&mut frame.as_slice()).is_err());
        let end = [b"END1".as_slice(), &ticks.to_be_bytes()].concat();
        assert!(stream.next(&mut end.as_slice()).unwrap());
        writeln!(receipts, "DONE {ticks}").unwrap();
        super::super::Receipt::read(
            receipts.as_bytes(),
            ticks,
            crate::live::Presenter::Reference,
            None,
        )
        .unwrap()
        .verify(&mut stream.frames)
        .unwrap();
        assert_eq!(stream.frames.last().unwrap().tick, ticks - 1);
    }

    #[test]
    fn overrides_reject_midstream_rate_changes_before_reading_the_body() {
        for fast in [false, true] {
            for rate in [120_000_000u32, 240_000_000] {
                let mut stream = Stream::new(rate, ShareLength::Trial, fast);
                let mut first = packet(0);
                first[8..12].copy_from_slice(&rate.to_be_bytes());
                assert!(!stream.next(&mut first.as_slice()).unwrap());
                for other in [8_000_000u32, 60_000_000, 360_000_000 - rate] {
                    let mut second = packet(1);
                    second[8..12].copy_from_slice(&other.to_be_bytes());
                    let mut input = second.as_slice();
                    assert!(stream.next(&mut input).is_err());
                    assert_eq!(input.len(), second.len() - HEADER);
                    assert_eq!(stream.frames.len(), 1);
                }
            }
        }
    }

    #[test]
    fn fast_display_rejects_wrong_bitrate_oversize_and_duration_overruns() {
        for (length, ticks) in [
            (ShareLength::Trial, 1800),
            (ShareLength::UpTo65Minutes, 468_000),
        ] {
            let mut stream = Stream::new(60_000_000, length, true);
            assert_eq!(stream.ticks, ticks);
            let mut first = packet(0);
            assert!(stream.next(&mut first.as_slice()).is_err());
            first[8..12].copy_from_slice(&60_000_000u32.to_be_bytes());
            let mut normal = Stream::new(8_000_000, length, false);
            assert!(normal.next(&mut first.as_slice()).is_err());
            let mut huge = first.clone();
            huge[28..32].copy_from_slice(&1_048_577u32.to_be_bytes());
            let mut input = huge.as_slice();
            assert!(stream.next(&mut input).is_err());
            assert_eq!(input.len(), huge.len() - HEADER);
            assert!(!stream.next(&mut first.as_slice()).unwrap());
            first[4..8].copy_from_slice(&ticks.to_be_bytes());
            assert!(stream.next(&mut first.as_slice()).is_err());
            first[4..8].copy_from_slice(&(ticks - 1).to_be_bytes());
            let late = u64::from(length.seconds()) * 1_000_000 + 2;
            first[12..20].copy_from_slice(&late.to_be_bytes());
            first[20..28].copy_from_slice(&late.to_be_bytes());
            assert!(stream.next(&mut first.as_slice()).is_err());
            let receipt = format!("FRAME {ticks} 1 2\nDONE 1\n");
            assert!(
                super::super::Receipt::read(
                    receipt.as_bytes(),
                    ticks,
                    crate::live::Presenter::Reference,
                    None
                )
                .is_err()
            );
        }
    }

    #[test]
    fn delayed_acquisition_cannot_consume_the_drain_allowance() {
        let mut stream = Stream::new(8_000_000, ShareLength::UpTo65Minutes, false);
        assert!(!stream.next(&mut packet(0).as_slice()).unwrap());
        let mut late = packet(233_999);
        late[12..20].copy_from_slice(&3_900_000_002u64.to_be_bytes());
        late[20..28].copy_from_slice(&3_900_000_003u64.to_be_bytes());
        assert!(stream.next(&mut late.as_slice()).is_err());
        assert_eq!(stream.frames.len(), 1);
    }

    #[test]
    fn exact_header_body_sequence_and_end() {
        let fresh = || Stream::new(8_000_000, ShareLength::Trial, false);
        let first = packet(0);
        for i in 0..first.len() {
            assert!(fresh().next(&mut &first[..i]).is_err());
        }
        for i in [0, 7, 10, 19, 30, 32, 36, 41, 46] {
            let mut bad = first.clone();
            bad[i] ^= 128;
            assert!(fresh().next(&mut bad.as_slice()).is_err());
        }
        for length in [0, 1_048_577, u32::MAX] {
            let mut bad = first.clone();
            bad[28..32].copy_from_slice(&length.to_be_bytes());
            let mut source = bad.as_slice();
            assert!(fresh().next(&mut source).is_err());
            assert_eq!(source.len(), bad.len() - 32);
        }
        let mut s = fresh();
        assert!(s.next(&mut b"END1\0\0\0\0".as_slice()).is_err());
        assert!(!s.next(&mut first.as_slice()).unwrap());
        assert!(!s.next(&mut packet(898).as_slice()).unwrap());
        for tick in [0, 1, 898, 900, u32::MAX] {
            assert!(s.next(&mut packet(tick).as_slice()).is_err());
        }
        assert!(!s.next(&mut packet(899).as_slice()).unwrap());
        assert!(s.next(&mut b"END1\0\0\0\x02".as_slice()).is_err());
        assert!(s.next(&mut b"END1\0\0\0\x03".as_slice()).unwrap());
    }
}

#[cfg(test)]
mod shared_examples;
