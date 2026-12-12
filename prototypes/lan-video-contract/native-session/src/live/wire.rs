//! Single-pass pipe framing. Validate independently at both ends of TLS.
use super::{Preset, Result};
use std::io::Read;

const HEADER: usize = 32;
const MAX_BODY: usize = 1 << 20;
pub(super) const TICKS: u32 = 900;

#[derive(Clone, Copy, Debug)]
pub struct Frame {
    pub tick: u32,
    pub source_us: u64,
    pub encoded_us: u64,
    pub bytes: u32,
    /// Available on the laptop only.
    pub decoded_us: Option<u64>,
    /// Successful software paint only. No display feedback.
    pub paint_us: Option<u64>,
}

pub(super) struct Stream {
    pub frames: Vec<Frame>,
    pub packet: Vec<u8>,
    preset: Preset,
}

impl Stream {
    pub fn new(preset: Preset) -> Self {
        Self {
            frames: Vec::new(),
            packet: Vec::with_capacity(MAX_BODY + HEADER),
            preset,
        }
    }

    /// True only for a matching END1. No read-ahead or resynchronization.
    pub fn next(&mut self, input: &mut impl Read) -> Result<bool> {
        let packet = &mut self.packet;
        packet.resize(8, 0);
        input.read_exact(packet)?;
        let tick = u32::from_be_bytes(packet[4..8].try_into()?);
        if &packet[..4] == b"END1" {
            if tick == 0 || tick as usize != self.frames.len() {
                return Err("invalid total".into());
            }
            return Ok(true);
        }
        if &packet[..4] != b"SIO1"
            || tick >= TICKS
            || self.frames.last().map_or(tick != 0, |f| tick <= f.tick)
        {
            return Err("invalid tick".into());
        }
        packet.resize(HEADER, 0);
        input.read_exact(&mut packet[8..])?;
        let bitrate = u32::from_be_bytes(packet[8..12].try_into()?);
        let source_us = u64::from_be_bytes(packet[12..20].try_into()?);
        let encoded_us = u64::from_be_bytes(packet[20..28].try_into()?);
        let bytes = u32::from_be_bytes(packet[28..32].try_into()?);
        if bitrate != self.preset.bps()
            || encoded_us < source_us
            || self
                .frames
                .last()
                .is_some_and(|f| f.source_us > source_us || f.encoded_us > encoded_us)
            || !(1..=MAX_BODY as u32).contains(&bytes)
        {
            return Err("invalid live header".into());
        }
        packet.resize(HEADER + bytes as usize, 0);
        input.read_exact(&mut packet[HEADER..])?;
        if !picture(&packet[HEADER..], tick == 0) {
            return Err("unexpected Annex B unit".into());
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
}

// Screen NAL framing and require in-band parameter sets before the first
// IDR. Resolution, reference structure and decoded ticks belong to the codec.
fn picture(body: &[u8], first: bool) -> bool {
    if !body.starts_with(&[0, 0, 1]) && !body.starts_with(&[0, 0, 0, 1]) {
        return false;
    }
    let (mut sps, mut pps, mut slice) = (false, false, false);
    for (i, _) in body.windows(3).enumerate().filter(|(_, b)| *b == [0, 0, 1]) {
        let Some(&header) = body.get(i + 3) else {
            return false;
        };
        if header & 128 != 0 {
            return false;
        }
        match header & 31 {
            7 => sps = true,
            8 => pps = sps,
            5 if !first || pps => slice = true,
            1 if !first => slice = true,
            6 | 9 | 10 | 11 | 12 => (),
            _ => return false,
        }
    }
    slice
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
    fn exact_header_body_sequence_and_end() {
        let fresh = || Stream::new(Preset::Balanced);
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
