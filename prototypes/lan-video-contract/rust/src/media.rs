use std::{io, time::Instant};

use subtle::ConstantTimeEq;

use crate::{
    replay::{self, END, MAX_BODY},
    transport::{Pin, TIMEOUT, Tls, digest, reject},
};

#[cfg(target_os = "linux")]
pub const FRAME_COUNT: usize = 60;
#[cfg(target_os = "linux")]
pub const DECODE_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(10);
const CHUNK: u8 = 4;
#[cfg(test)]
pub const WHOLE_SUBSCRIPTION: &[u8] = b"synthetic-h264-1080p60-v1";

#[derive(Clone, Copy)]
pub struct Profile {
    #[cfg(target_os = "linux")]
    pub filename: &'static str,
    pub size: usize,
    pub sha256: &'static str,
    pub subscription: &'static [u8],
}

pub const HD: Profile = Profile {
    #[cfg(target_os = "linux")]
    filename: "synthetic-60.h264",
    size: 21_243,
    sha256: "b554078b735527a66890672ec2c45586e2554646051d1698ccd8945099d7864a",
    subscription: b"synthetic-h264-1080p60-staged-v1",
};

#[cfg(test)]
pub const QHD: Profile = Profile {
    #[cfg(target_os = "linux")]
    filename: "synthetic-1440p60.h264",
    size: 42_738,
    sha256: "eeb04817eb98fcf91474746f2c96630a06c83723ad6e59cbde9d97f85f3b2371",
    subscription: b"synthetic-h264-1440p60-staged-v1",
};

impl Profile {
    pub fn prefix_len(self) -> usize {
        self.size / 2
    }

    pub fn verify(self, payload: &[u8]) -> io::Result<()> {
        if payload.len() != self.size {
            return Err(reject("synthetic replay fixture size or digest mismatch"));
        }
        let mut hash = [0; 64];
        let (pairs, _) = hash.as_chunks_mut::<2>();
        for (byte, output) in digest(payload).into_iter().zip(pairs) {
            const HEX: &[u8; 16] = b"0123456789abcdef";
            output[0] = HEX[usize::from(byte >> 4)];
            output[1] = HEX[usize::from(byte & 15)];
        }
        if !bool::from(hash.ct_eq(self.sha256.as_bytes())) {
            return Err(reject("synthetic replay fixture size or digest mismatch"));
        }
        Ok(())
    }

    #[cfg(target_os = "linux")]
    pub fn load(self, folder: &std::path::Path) -> io::Result<Vec<u8>> {
        use rustix::fs::{Mode, OFlags, open};
        use std::{fs::File, io::Read};

        let path = folder.join(self.filename);
        if !path.is_file() {
            return Err(reject("expected a regular pinned H.264 fixture"));
        }
        // Keep a raced FIFO replacement from blocking the worker during open.
        let descriptor = open(
            path,
            OFlags::RDONLY | OFlags::CLOEXEC | OFlags::NONBLOCK | OFlags::NOCTTY,
            Mode::empty(),
        )?;
        let source = File::from(descriptor);
        if !source.metadata()?.is_file() {
            return Err(reject("expected a regular pinned H.264 fixture"));
        }
        let mut bytes = Vec::with_capacity(self.size + 1);
        source.take(self.size as u64 + 1).read_to_end(&mut bytes)?;
        self.verify(&bytes)?;
        Ok(bytes)
    }

    #[cfg(target_os = "linux")]
    pub fn prefix_digest(self, fixture: &[u8]) -> io::Result<Pin> {
        self.verify(fixture)?;
        Ok(digest(&fixture[..self.prefix_len()]))
    }
}

pub fn send_chunks(tls: &mut Tls, bytes: &[u8]) -> io::Result<()> {
    for chunk in bytes.chunks(MAX_BODY) {
        replay::send_frame(tls, CHUNK, chunk)?;
    }
    Ok(())
}

fn receive_chunks(tls: &mut Tls, count: usize, deadline: Instant) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::with_capacity(count);
    while bytes.len() < count {
        let (kind, chunk) = replay::recv_frame(tls, deadline)?;
        if kind != CHUNK || chunk.is_empty() || chunk.len() > count - bytes.len() {
            return Err(reject("unexpected chunk or incomplete synthetic replay"));
        }
        bytes.extend(chunk);
    }
    Ok(bytes)
}

fn require_end(tls: &mut Tls, deadline: Instant) -> io::Result<()> {
    let (kind, body) = replay::recv_frame(tls, deadline)?;
    if kind != END || !body.is_empty() {
        return Err(reject("expected END after the pinned synthetic replay"));
    }
    Ok(())
}

#[cfg(test)]
pub fn require_whole(tls: &mut Tls) -> io::Result<()> {
    replay::require_subscription(
        tls,
        WHOLE_SUBSCRIPTION,
        "only the pinned synthetic video subscription is allowed",
    )
}

#[cfg(all(test, target_os = "linux"))]
pub fn send_whole(
    tls: &mut Tls,
    bytes: &[u8],
    before_end: impl FnOnce() -> io::Result<()>,
) -> io::Result<()> {
    HD.verify(bytes)?;
    require_whole(tls)?;
    send_chunks(tls, bytes)?;
    before_end()?;
    replay::send_frame(tls, END, &[])
}

#[cfg(test)]
pub fn receive_whole<T>(
    tls: &mut Tls,
    decode: impl FnOnce(&[u8]) -> io::Result<T>,
) -> io::Result<T> {
    replay::subscribe(tls, WHOLE_SUBSCRIPTION)?;
    let bytes = receive_chunks(tls, HD.size, Instant::now() + TIMEOUT)?;
    HD.verify(&bytes)?;
    let result = decode(&bytes)?;
    require_end(tls, Instant::now() + TIMEOUT)?;
    Ok(result)
}

pub fn require_staged(tls: &mut Tls, profile: Profile) -> io::Result<()> {
    replay::require_subscription(
        tls,
        profile.subscription,
        "only the staged synthetic subscription is allowed",
    )
}

#[cfg(target_os = "linux")]
pub fn send_staged(
    tls: &mut Tls,
    profile: Profile,
    bytes: &[u8],
    gate: impl FnOnce() -> io::Result<()>,
) -> io::Result<()> {
    profile.verify(bytes)?;
    require_staged(tls, profile)?;
    let (prefix, tail) = bytes.split_at(profile.prefix_len());
    send_chunks(tls, prefix)?;
    gate()?;
    send_chunks(tls, tail)?;
    replay::send_frame(tls, END, &[])
}

pub fn receive_staged<T>(
    tls: &mut Tls,
    profile: Profile,
    prefix_digest: Pin,
    decode_prefix: impl FnOnce(&[u8], &mut dyn FnMut() -> io::Result<Vec<u8>>) -> io::Result<T>,
    release: impl FnOnce() -> io::Result<()>,
) -> io::Result<T> {
    replay::subscribe(tls, profile.subscription)?;
    let prefix = receive_chunks(tls, profile.prefix_len(), Instant::now() + TIMEOUT)?;
    if digest(&prefix) != prefix_digest {
        return Err(reject("synthetic replay prefix digest mismatch"));
    }

    let mut release = Some(release);
    let mut finished = false;
    let mut finish = || {
        let release = release
            .take()
            .ok_or_else(|| reject("synthetic staged replay tail was requested twice"))?;
        release()?;
        let deadline = Instant::now() + TIMEOUT;
        let tail = receive_chunks(tls, profile.size - prefix.len(), deadline)?;
        verify_joined(profile, &prefix, &tail)?;
        require_end(tls, deadline)?;
        finished = true;
        Ok(tail)
    };

    let receipt = decode_prefix(&prefix, &mut finish)?;
    if !finished {
        return Err(reject(
            "decoder did not complete the staged synthetic replay",
        ));
    }
    Ok(receipt)
}

pub fn verify_joined(profile: Profile, prefix: &[u8], tail: &[u8]) -> io::Result<()> {
    let mut full = Vec::with_capacity(prefix.len() + tail.len());
    full.extend_from_slice(prefix);
    full.extend_from_slice(tail);
    profile.verify(&full)
}
