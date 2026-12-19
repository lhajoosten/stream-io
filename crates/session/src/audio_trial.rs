//! Single-use audio grants for the separate owner-approved output trial.
//! No default listener, multiplexing, address override or generic byte stream.
#![forbid(unsafe_code)]

use super::{
    ClientStream, HostStream, Profile, Result, Role, SessionId, close_client, close_host,
    open_client_inner, open_host, receive, record,
};
use std::{
    io::{Read, Write},
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};

mod preferences;
pub use preferences::Preferences;

pub const BLOCKS: usize = 80;
pub const CONTENT: std::ops::Range<usize> = 10..70;
pub type Mono = [i16; 480];

/// First sample position in 48 kHz media ticks, relative to this grant only.
/// Never carry this clock or any queued samples across a connection boundary.
#[derive(Debug, PartialEq, Eq)]
pub struct TimedBlock {
    pub pts: u64,
    pub pcm: Mono,
}

const TRANSFER: Duration = Duration::from_secs(3);
const STALL: Duration = Duration::from_millis(250);
// Allow one second to initialize both endpoints. Subsequent requests
// each have an absolute stall limit, including fragmented TLS records.
fn block_deadline(end: Instant, index: usize) -> Instant {
    let cap = if index == 0 {
        Duration::from_secs(1)
    } else {
        STALL
    };
    end.min(Instant::now() + cap)
}

const HEADER: usize = 24;
const FRAME: usize = HEADER + size_of::<Mono>();

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Source {
    Tone,
    SystemPlayback,
}

impl Source {
    fn opening(self) -> &'static [u8; 4] {
        match self {
            Self::Tone => b"AT01",
            Self::SystemPlayback => b"AS01",
        }
    }
}

/// Snapshot the authorized peer before the owner confirms this one trial.
/// A replacement enrollment cannot inherit confirmation.
pub struct Host(Profile);
pub struct Laptop(Profile);

fn enrolled(dir: &Path, role: Role) -> Result<Profile> {
    let profile = Profile::load(dir, role)?;
    profile.try_authorized(|| Ok(()))?;
    Ok(profile)
}

fn active(cancel: &AtomicBool) -> Result<()> {
    if cancel.load(Ordering::Acquire) {
        return Err("audio trial cancelled".into());
    }
    Ok(())
}

fn header(tag: &[u8; 4], id: &SessionId, index: usize) -> [u8; HEADER] {
    let mut bytes = [0; HEADER];
    bytes[..20].copy_from_slice(&record(tag, id));
    bytes[20..].copy_from_slice(&((index * 480) as u32).to_be_bytes());
    bytes
}

// Integer table for one quarter of a 500 Hz sine at 48 kHz. Both peers
// reproduce the exact same PCM, independently of platform math libraries.
pub fn tone(index: usize) -> Mono {
    const QUARTER: [i16; 25] = [
        0, 654, 1305, 1951, 2588, 3214, 3827, 4423, 5000, 5556, 6088, 6593, 7071, 7518, 7934, 8315,
        8660, 8969, 9239, 9469, 9659, 9808, 9914, 9979, 10000,
    ];
    shape(
        index,
        std::array::from_fn(|i| match i % 96 {
            p @ 0..=24 => QUARTER[p],
            p @ 25..=48 => QUARTER[48 - p],
            p @ 49..=72 => -QUARTER[p - 48],
            p => -QUARTER[96 - p],
        }),
    )
}

fn shape(index: usize, mut pcm: Mono) -> Mono {
    if !CONTENT.contains(&index) {
        return [0; 480];
    }
    for (i, sample) in pcm.iter_mut().enumerate() {
        let factor = if index == CONTENT.start {
            i
        } else if index == CONTENT.end - 1 {
            479 - i
        } else {
            480
        };
        *sample = (i32::from(*sample) * factor as i32 / 480) as i16;
    }
    pcm
}

fn frame(id: &SessionId, index: usize, pcm: Mono) -> [u8; FRAME] {
    let mut bytes = [0; FRAME];
    bytes[..HEADER].copy_from_slice(&header(b"PCM1", id, index));
    for (pair, sample) in bytes[HEADER..].as_chunks_mut::<2>().0.iter_mut().zip(pcm) {
        pair.copy_from_slice(&sample.to_le_bytes());
    }
    bytes
}

fn decode(bytes: &[u8; FRAME], id: &SessionId, index: usize, source: Source) -> Result<TimedBlock> {
    if index >= BLOCKS || bytes[..HEADER] != header(b"PCM1", id, index) {
        return Err("unexpected audio header".into());
    }
    let pcm = std::array::from_fn(|i| {
        let offset = HEADER + 2 * i;
        i16::from_le_bytes([bytes[offset], bytes[offset + 1]])
    });
    if (source == Source::Tone || !CONTENT.contains(&index)) && pcm != tone(index)
        || pcm.iter().any(|s| s.unsigned_abs() > 10_000)
    {
        return Err("unexpected audio samples".into());
    }
    Ok(TimedBlock {
        pts: u64::from(u32::from_be_bytes(bytes[20..HEADER].try_into()?)),
        pcm,
    })
}

impl Host {
    pub fn enrolled(dir: &Path) -> Result<Self> {
        enrolled(dir, Role::Host).map(Self)
    }

    pub fn serve_tone(self, cancel: &AtomicBool, status: &mut impl Write) -> Result<()> {
        self.serve(cancel, status, None::<fn() -> Result<fn() -> Result<Mono>>>)
    }

    /// The caller must own approval for the specific render endpoint.
    /// Capture lazily, only in this bounded callback. Drop releases the
    /// source before trailing silence, or immediately on transfer failure.
    pub fn serve_system_playback<F: FnMut() -> Result<Mono>>(
        self,
        cancel: &AtomicBool,
        status: &mut impl Write,
        prepare: impl FnOnce() -> Result<F>,
    ) -> Result<()> {
        self.serve(cancel, status, Some(prepare))
    }

    fn serve<F: FnMut() -> Result<Mono>>(
        self,
        cancel: &AtomicBool,
        status: &mut impl Write,
        prepare: Option<impl FnOnce() -> Result<F>>,
    ) -> Result<()> {
        let source = if prepare.is_some() {
            Source::SystemPlayback
        } else {
            Source::Tone
        };
        active(cancel)?;
        self.0.try_authorized(|| Ok(()))?;
        let (profile, tls, id) = open_host(
            &self.0.dir,
            Duration::from_secs(30),
            source.opening(),
            status,
        )?;
        if self.0.binding() != profile.binding() {
            return Err("audio grant expired".into());
        }
        tls.sock.tcp.set_nodelay(true)?;
        HostTransfer {
            profile,
            tls,
            id,
            cancel,
        }
        .run(prepare)
    }
}

struct HostTransfer<'a> {
    profile: Profile,
    tls: HostStream,
    id: SessionId,
    cancel: &'a AtomicBool,
}

impl HostTransfer<'_> {
    fn run<F: FnMut() -> Result<Mono>>(
        mut self,
        mut prepare: Option<impl FnOnce() -> Result<F>>,
    ) -> Result<()> {
        let end = Instant::now() + TRANSFER;
        let mut capture = None;
        for index in 0..BLOCKS {
            active(self.cancel)?;
            self.tls.sock.deadline = block_deadline(end, index);
            self.read_request(index)?;
            // Never hold the policy lock over a device call or network read.
            // Recheck after capture, under the same lock as the bounded write.
            if let Some(open) = prepare.take() {
                self.profile.try_authorized(|| active(self.cancel))?;
                self.tls.sock.remaining(STALL)?;
                capture = Some(open()?);
            }
            let pcm = self.samples(index, &mut capture)?;
            self.write_block(index, pcm)?;
        }
        self.finish()
    }

    fn finish(mut self) -> Result<()> {
        receive(&mut self.tls, b"CLOS", &self.id)?;
        active(self.cancel)?;
        self.tls.sock.remaining(STALL)?;
        close_host(&self.profile, self.tls, self.id)
    }

    fn write_block(&mut self, index: usize, pcm: Mono) -> Result<()> {
        self.profile.try_authorized(|| {
            active(self.cancel)?;
            self.tls.sock.remaining(STALL)?;
            self.tls.write_all(&frame(&self.id, index, pcm))?;
            self.tls.flush()?;
            Ok(())
        })
    }

    fn read_request(&mut self, index: usize) -> Result<()> {
        let mut request = [0; HEADER];
        self.tls.read_exact(&mut request)?;
        if request != header(b"PULL", &self.id, index) {
            return Err("unexpected audio request".into());
        }
        Ok(())
    }

    fn samples<F: FnMut() -> Result<Mono>>(
        &mut self,
        index: usize,
        capture: &mut Option<F>,
    ) -> Result<Mono> {
        if CONTENT.contains(&index)
            && let Some(read) = capture
        {
            self.profile.try_authorized(|| active(self.cancel))?;
            self.tls.sock.remaining(STALL)?;
            let pcm = read()?.map(|s| (i32::from(s) * 10_000 / 32768) as i16);
            if index + 1 == CONTENT.end {
                capture.take();
            }
            Ok(shape(index, pcm))
        } else {
            Ok(tone(index))
        }
    }
}

impl Laptop {
    pub fn enrolled(dir: &Path) -> Result<Self> {
        enrolled(dir, Role::Laptop).map(Self)
    }

    /// Connect only after explicit endpoint selection and local confirmation.
    /// An enrollment is not a grant. Each call needs a fresh matching host
    /// and full handshake, including after explicit local output reselection.
    pub fn connect<'a>(&self, source: Source, cancel: &'a AtomicBool) -> Result<Receiver<'a>> {
        self.0.try_authorized(|| active(cancel))?;
        let profile = Profile::load(&self.0.dir, Role::Laptop)?;
        if self.0.binding() != profile.binding() {
            return Err("audio grant expired".into());
        }
        let (profile, tls, id) = open_client_inner(profile, cancel, source.opening(), true)?;
        profile.try_authorized(|| active(cancel))?;
        tls.sock.tcp.set_nodelay(true)?;
        Ok(Receiver {
            end: Instant::now() + TRANSFER,
            profile,
            tls,
            id,
            source,
            cancel,
            next: Some(0),
        })
    }
}

/// A single owner pulls at most one block at a time. Any failure poisons
/// this sequence. Drop aborts the connection, with no retry or reconnection.
pub struct Receiver<'a> {
    profile: Profile,
    tls: ClientStream,
    id: SessionId,
    source: Source,
    cancel: &'a AtomicBool,
    next: Option<usize>,
    end: Instant,
}

impl Receiver<'_> {
    pub fn pull(&mut self) -> Result<Mono> {
        self.pull_timed().map(|block| block.pcm)
    }

    /// Preserves the validated session timestamp for presentation.
    pub fn pull_timed(&mut self) -> Result<TimedBlock> {
        let index = self
            .next
            .take()
            .filter(|n| *n < BLOCKS)
            .ok_or("audio trial ended")?;
        self.tls.sock.deadline = block_deadline(self.end, index);
        self.profile.try_authorized(|| {
            active(self.cancel)?;
            self.tls.sock.remaining(STALL)?;
            self.tls.write_all(&header(b"PULL", &self.id, index))?;
            self.tls.flush()?;
            Ok(())
        })?;
        let mut bytes = [0; FRAME];
        self.tls.read_exact(&mut bytes)?;
        let block = decode(&bytes, &self.id, index, self.source)?;
        self.profile.try_authorized(|| {
            active(self.cancel)?;
            self.tls.sock.remaining(STALL)?;
            Ok(())
        })?;
        self.next = Some(index + 1);
        Ok(block)
    }

    pub fn finish(self) -> Result<()> {
        if self.next != Some(BLOCKS) {
            return Err("incomplete audio trial".into());
        }
        active(self.cancel)?;
        self.tls.sock.remaining(STALL)?;
        close_client(&self.profile, self.tls, self.id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_wrong_session_replay_tone_corruption_and_unsafe_samples() {
        let id = [1; 16];
        let packet = frame(&id, 15, tone(15));
        assert_eq!(
            decode(&packet, &id, 15, Source::Tone).unwrap(),
            TimedBlock {
                pts: 15 * 480,
                pcm: tone(15)
            }
        );
        for index in 0..BLOCKS {
            let samples = tone(index);
            let block = decode(&frame(&id, index, samples), &id, index, Source::Tone).unwrap();
            assert_eq!(block.pts, index as u64 * 480);
            assert_eq!(block.pcm, samples);
        }
        let mut shifted = packet;
        shifted[HEADER - 1] ^= 1;
        assert!(decode(&shifted, &id, 15, Source::SystemPlayback).is_err());
        assert!(decode(&packet, &[2; 16], 15, Source::Tone).is_err());
        assert!(decode(&packet, &id, 16, Source::Tone).is_err());
        let mut damaged = packet;
        damaged[HEADER] ^= 1;
        assert!(decode(&damaged, &id, 15, Source::Tone).is_err());
        for (index, sample) in [(0, 1), (79, 1), (20, 10_001), (20, i16::MIN)] {
            let pcm = frame(&id, index, [sample; 480]);
            assert!(decode(&pcm, &id, index, Source::SystemPlayback).is_err());
        }
    }
}
