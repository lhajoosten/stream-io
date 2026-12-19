//! Opt-in synthetic tests only. A single pinned Annex B clip, pulled one access
//! unit at a time. No generic media input, decoder, retry or resynchronization.
use super::{
    ClientStream, HostStream, IO_TIMEOUT, Profile, Result, SessionId, close_client, close_host,
    open_client, open_host, policy, receive, record,
};
use std::{
    fs,
    io::{Read, Write},
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
};

#[cfg(feature = "setup-test")]
pub mod setup;

#[cfg(feature = "loopback-fixture")]
const OPEN: &[u8; 4] = b"V601";
#[cfg(feature = "loopback-fixture")]
const TRANSFER: std::time::Duration = std::time::Duration::from_secs(15);
const CLIP_BYTES: usize = 21_243;
const PICTURES: usize = 60;
const MAX_PICTURE: usize = 4_096;
const SHA256: [u8; 32] = [
    0xb5, 0x54, 0x07, 0x8b, 0x73, 0x55, 0x27, 0xa6, 0x68, 0x90, 0x67, 0x2e, 0xc2, 0xc4, 0x55, 0x86,
    0xe2, 0x55, 0x46, 0x46, 0x05, 0x1d, 0x16, 0x98, 0xcc, 0xd8, 0x94, 0x50, 0x99, 0xd7, 0x86, 0x4a,
];

struct Clip {
    bytes: Vec<u8>,
    boundaries: Vec<usize>,
}

fn pinned(path: &Path, size: usize, hash: [u8; 32]) -> Result<Vec<u8>> {
    if !path.symlink_metadata()?.is_file() {
        return Err("expected synthetic fixture file".into());
    }
    let mut bytes = Vec::with_capacity(size + 1);
    fs::File::open(path)?
        .take((size + 1) as u64)
        .read_to_end(&mut bytes)?;
    if bytes.len() != size || policy::sha256(&bytes) != hash {
        return Err("unexpected synthetic fixture".into());
    }
    Ok(bytes)
}

impl Clip {
    fn load(bundle: &Path) -> Result<Self> {
        let bytes = pinned(&bundle.join("synthetic-60.h264"), CLIP_BYTES, SHA256)?;
        // Only this exact generator output has been checked against the v1
        // index. Each picture starts with a four-byte start code and AUD.
        let mut boundaries: Vec<_> = bytes
            .windows(5)
            .enumerate()
            .filter_map(|(i, b)| (b == b"\0\0\0\x01\x09").then_some(i))
            .collect();
        boundaries.push(bytes.len());
        if boundaries.len() != PICTURES + 1
            || boundaries[0] != 0
            || boundaries.windows(2).any(|p| p[1] - p[0] > MAX_PICTURE)
        {
            return Err("unexpected synthetic picture boundaries".into());
        }
        Ok(Self { bytes, boundaries })
    }

    fn pictures(&self, count: usize) -> impl Iterator<Item = Picture<'_>> {
        self.boundaries
            .windows(2)
            .cycle()
            .take(count)
            .enumerate()
            .map(|(tick, p)| Picture {
                id: tick as u32 + 1,
                pts_100ns: tick as u64 * 10_000_000 / 60,
                bytes: &self.bytes[p[0]..p[1]],
            })
    }
}

/// A verified access unit. The timestamp is synthetic, not a measured clock.
pub struct Picture<'a> {
    pub id: u32,
    pub pts_100ns: u64,
    pub bytes: &'a [u8],
}

fn request(session: &SessionId, id: u32) -> [u8; 24] {
    let mut bytes = [0; 24];
    bytes[..20].copy_from_slice(&record(b"NEXT", session));
    bytes[20..].copy_from_slice(&id.to_be_bytes());
    bytes
}

impl Picture<'_> {
    fn header(&self, session: &SessionId) -> [u8; 36] {
        let mut bytes = [0; 36];
        bytes[..20].copy_from_slice(&record(b"AU01", session));
        bytes[20..24].copy_from_slice(&self.id.to_be_bytes());
        bytes[24..32].copy_from_slice(&self.pts_100ns.to_be_bytes());
        bytes[32..].copy_from_slice(&(self.bytes.len() as u32).to_be_bytes());
        bytes
    }

    fn read_verified<'a>(
        &self,
        source: &mut impl Read,
        session: &SessionId,
        storage: &'a mut [u8; MAX_PICTURE],
    ) -> Result<Picture<'a>> {
        // Compare the entire header before reading the body. Neither the
        // allocation nor the read size is derived from a peer-provided length.
        expect(source, self.header(session))?;
        let bytes = &mut storage[..self.bytes.len()];
        source.read_exact(bytes)?;
        if bytes != self.bytes {
            return Err("synthetic picture mismatch".into());
        }
        Ok(Picture {
            id: self.id,
            pts_100ns: self.pts_100ns,
            bytes,
        })
    }
}

fn expect<const N: usize>(source: &mut impl Read, expected: [u8; N]) -> Result<()> {
    let mut actual = [0; N];
    source.read_exact(&mut actual)?;
    if actual != expected {
        return Err("unexpected synthetic video record".into());
    }
    Ok(())
}

#[cfg(feature = "loopback-fixture")]
/// Serve only when both the host flag and the exact opening record opt in.
pub fn serve(dir: &Path, window: std::time::Duration, bundle: &Path) -> Result<()> {
    let clip = Clip::load(bundle)?;
    let (profile, mut tls, session) = open_host(dir, window, OPEN, &mut std::io::stdout())?;
    tls.sock.tcp.set_nodelay(true)?;
    tls.sock.phase(TRANSFER, IO_TIMEOUT);
    send(&profile, tls, session, clip.pictures(PICTURES))?;
    println!("disconnected");
    Ok(())
}

fn send<'a>(
    profile: &Profile,
    mut tls: HostStream,
    session: SessionId,
    pictures: impl Iterator<Item = Picture<'a>>,
) -> Result<()> {
    for picture in pictures {
        expect(&mut tls, request(&session, picture.id))?;
        profile.authorized(|| {
            tls.sock.remaining(IO_TIMEOUT)?;
            tls.write_all(&picture.header(&session))?;
            tls.write_all(picture.bytes)?;
            tls.flush()?;
            Ok(())
        })?;
    }
    receive(&mut tls, b"CLOS", &session)?;
    tls.sock.remaining(IO_TIMEOUT)?;
    close_host(profile, tls, session)
}

#[cfg(feature = "loopback-fixture")]
/// Pull one verified picture at a time. The test sink must bound its own
/// work. It runs outside the policy lock and can cancel or revoke before
/// the next request. Any failure tears down the entire dependent sequence.
pub fn subscribe(
    dir: &Path,
    cancel: &AtomicBool,
    bundle: &Path,
    consume: impl FnMut(Picture<'_>) -> Result<()>,
) -> Result<()> {
    let clip = Clip::load(bundle)?;
    let (profile, mut tls, session) = open_client(dir, cancel, OPEN)?;
    tls.sock.tcp.set_nodelay(true)?;
    tls.sock.phase(TRANSFER, IO_TIMEOUT);
    pull(
        PullConnection {
            profile: &profile,
            tls,
            session,
        },
        clip.pictures(PICTURES),
        cancel,
        consume,
    )
}

struct PullConnection<'a> {
    profile: &'a Profile,
    tls: ClientStream,
    session: SessionId,
}

fn pull<'a>(
    connection: PullConnection<'_>,
    pictures: impl Iterator<Item = Picture<'a>>,
    cancel: &AtomicBool,
    mut consume: impl FnMut(Picture<'_>) -> Result<()>,
) -> Result<()> {
    let PullConnection {
        profile,
        mut tls,
        session,
    } = connection;
    let mut storage = [0; MAX_PICTURE];
    let active = || -> Result<()> {
        if cancel.load(Ordering::Acquire) {
            return Err("cancelled".into());
        }
        Ok(())
    };
    for expected in pictures {
        profile.authorized(|| {
            active()?;
            tls.sock.remaining(IO_TIMEOUT)?;
            tls.write_all(&request(&session, expected.id))?;
            tls.flush()?;
            Ok(())
        })?;
        let picture = expected.read_verified(&mut tls, &session, &mut storage)?;
        profile.authorized(active)?;
        tls.sock.remaining(IO_TIMEOUT)?;
        consume(picture)?;
    }
    active()?;
    tls.sock.remaining(IO_TIMEOUT)?;
    close_client(profile, tls, session)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    const SESSION: SessionId = [42; 16];
    const EXPECTED: Picture = Picture {
        id: 2,
        pts_100ns: 166_666,
        bytes: &[1, 2, 3],
    };

    #[test]
    fn exact_record_required_including_session_id_order_pts_and_bytes() {
        let wire = [EXPECTED.header(&SESSION).as_slice(), EXPECTED.bytes].concat();
        let mut storage = [0; MAX_PICTURE];
        let frame = EXPECTED
            .read_verified(&mut wire.as_slice(), &SESSION, &mut storage)
            .unwrap();
        assert_eq!(frame.bytes, EXPECTED.bytes);
        assert!(std::ptr::eq(frame.bytes.as_ptr(), storage.as_ptr()));
        for end in 0..wire.len() {
            assert!(
                EXPECTED
                    .read_verified(&mut &wire[..end], &SESSION, &mut storage)
                    .is_err()
            );
        }
        for i in 0..wire.len() {
            let mut bad = wire.clone();
            bad[i] ^= 1;
            assert!(
                EXPECTED
                    .read_verified(&mut bad.as_slice(), &SESSION, &mut storage)
                    .is_err()
            );
        }
    }

    #[test]
    fn unsupported_lengths_and_obsolete_work_never_consume_a_body() {
        for length in [0_u32, 1, 4097, u32::MAX] {
            let mut wire = [EXPECTED.header(&SESSION).as_slice(), EXPECTED.bytes].concat();
            wire[32..36].copy_from_slice(&length.to_be_bytes());
            let mut reader = Cursor::new(wire);
            assert!(
                EXPECTED
                    .read_verified(&mut reader, &SESSION, &mut [0; MAX_PICTURE])
                    .is_err()
            );
            assert_eq!(reader.position(), 36);
        }
        for id in [0, 1, 3, 61, u32::MAX] {
            let mut wire = [EXPECTED.header(&SESSION).as_slice(), EXPECTED.bytes].concat();
            wire[20..24].copy_from_slice(&id.to_be_bytes());
            let mut reader = Cursor::new(wire);
            assert!(
                EXPECTED
                    .read_verified(&mut reader, &SESSION, &mut [0; MAX_PICTURE])
                    .is_err()
            );
            assert_eq!(reader.position(), 36);
            assert!(expect(&mut request(&SESSION, id).as_slice(), request(&SESSION, 2)).is_err());
        }
        assert!(expect(&mut request(&[0; 16], 2).as_slice(), request(&SESSION, 2)).is_err());
    }
}
