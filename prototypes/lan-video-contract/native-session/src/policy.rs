//! One local pair per owner-only directory. The lock file is never replaced.
//! Hold its exclusive OS lock across each authorization and control write, but
//! never over an owner dialog or a network read. Drop releases the lock.
use super::{Profile, Result, Role};
use ring::digest::{SHA256, digest};
use std::{
    fs::{self, File},
    io::{Read, Write},
    path::Path,
};

const LOCK: &str = "pair.lock";
const RECORD: &str = "pair.policy";
const NEXT: &str = "pair.next";
const VERSION: &[u8] = b"SIO1";
const MAX_KEYS: usize = 128;
type Hash = [u8; 32];

pub(super) fn sha256(bytes: &[u8]) -> Hash {
    digest(&SHA256, bytes).as_ref().try_into().unwrap()
}

#[derive(Clone, PartialEq, Eq)]
pub(super) struct Policy {
    pub active: bool,
    role: Role,
    binding: Hash,
    // Last key belongs to the current enrollment. Never reuse any earlier key,
    // even via a newly signed leaf or after several subsequent rotations.
    keys: Vec<Hash>,
}

impl Policy {
    fn encode(&self) -> Vec<u8> {
        let mut bytes = VERSION.to_vec();
        bytes.extend([self.role as u8, u8::from(self.active)]);
        bytes.extend(self.binding);
        bytes.extend(self.keys.iter().flatten());
        bytes.extend(sha256(&bytes));
        bytes
    }

    fn load(dir: &Path, role: Role) -> Result<Self> {
        let bytes = super::read(dir, RECORD)?;
        // Magic, role, status, profile binding, one or more key hashes, checksum.
        if !(102..=70 + 32 * MAX_KEYS).contains(&bytes.len())
            || !(bytes.len() - 70).is_multiple_of(32)
            || !bytes.starts_with(VERSION)
            || bytes[4] != role as u8
            || bytes[5] > 1
        {
            return Err("unsupported enrollment".into());
        }
        let (body, checksum) = bytes.split_at(bytes.len() - 32);
        if sha256(body) != checksum {
            return Err("damaged enrollment".into());
        }
        let mut keys = Vec::new();
        for &key in body[38..].as_chunks::<32>().0 {
            if keys.contains(&key) {
                return Err("duplicated enrollment".into());
            }
            keys.push(key);
        }
        Ok(Self {
            active: bytes[5] == 1,
            role,
            binding: body[6..38].try_into()?,
            keys,
        })
    }

    fn save(&self, dir: &Path) -> Result<()> {
        let path = dir.join(NEXT);
        let mut file = File::create_new(&path)?;
        let result = (|| {
            file.write_all(&self.encode())?;
            file.sync_all()?;
            drop(file);
            fs::rename(&path, dir.join(RECORD))
        })();
        if result.is_err() {
            let _ = fs::remove_file(path);
        }
        Ok(result?)
    }
}

fn lock(dir: &Path, create: bool) -> Result<File> {
    let file = File::options()
        .read(true)
        .write(true)
        .create_new(create)
        .open(dir.join(LOCK))?;
    file.lock()?;
    Ok(file)
}

pub(super) fn snapshot(dir: &Path, role: Role) -> Result<Option<Policy>> {
    if !dir.join(LOCK).try_exists()? && !dir.join(RECORD).try_exists()? {
        return Ok(None);
    }
    let _guard = lock(dir, false)?;
    Ok(Some(Policy::load(dir, role)?))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LaptopPairing {
    Missing,
    Approved,
    Revoked,
    Unreadable,
}

/// Read only saved local approval, never credentials or the peer. This is
/// advisory. Only connect() validates the current profile and authenticates.
pub fn laptop_pairing(dir: &Path) -> LaptopPairing {
    saved_pairing(dir).unwrap_or(LaptopPairing::Unreadable)
}

fn saved_pairing(dir: &Path) -> Result<LaptopPairing> {
    use LaptopPairing::*;
    match dir.symlink_metadata() {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Missing),
        Ok(meta) if meta.is_dir() => (),
        _ => return Ok(Unreadable),
    }
    super::check_storage(dir)?;
    if dir.join(NEXT).try_exists()? {
        return Ok(Unreadable);
    }
    let lock = dir.join(LOCK);
    match lock.symlink_metadata() {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound && !dir.join(RECORD).try_exists()? => {
            return Ok(Missing);
        }
        Ok(meta) if meta.is_file() => (),
        _ => return Ok(Unreadable),
    }
    // Never block the UI behind a policy update or session control write.
    let guard = File::open(lock)?;
    guard.try_lock_shared()?;
    let policy = Policy::load(dir, Role::Laptop)?;
    let mut permit = Vec::new();
    (&guard).take(33).read_to_end(&mut permit)?;
    Ok(match policy.active {
        true if permit == policy.binding => Approved,
        false if permit.is_empty() => Revoked,
        _ => Unreadable,
    })
}

pub(super) fn commit(
    dir: &Path,
    role: Role,
    before: Option<Policy>,
    proposed: Option<&Profile>,
) -> Result<()> {
    // Re-read under lock after the modal prompt. Never let a delayed approval
    // replace a newer record, or a stale revocation target a new pairing.
    let mut guard = lock(dir, before.is_none())?;
    if let Some(expected) = &before {
        if &Policy::load(dir, role)? != expected {
            return Err("pairing changed".into());
        }
    } else if dir.join(RECORD).try_exists()? {
        return Err("unexpected enrollment".into());
    }
    if let Some(profile) = proposed {
        let mut next = before.unwrap_or(Policy {
            active: false,
            role,
            binding: profile.binding(),
            keys: vec![],
        });
        let key = profile.peer_key()?;
        if next.active || next.keys.contains(&key) || next.keys.len() >= MAX_KEYS {
            return Err("replacement requires a new key".into());
        }
        next.active = true;
        next.binding = profile.binding();
        next.keys.push(key);
        next.save(dir)?;
        // An interrupted approval remains disabled unless BOTH records match.
        guard.set_len(0)?;
        guard.write_all(&next.binding)?;
        guard.sync_all()?;
        Ok(())
    } else {
        let mut current = before.filter(|p| p.active).ok_or("no current approval")?;
        // Fence the generation before replacing its policy. If replacement
        // fails, the empty permit denies admission even on a clean restart.
        // Leave the previous record intact so the owner can retry revocation.
        guard.set_len(0)?;
        guard.sync_all()?;
        current.active = false;
        current.save(dir)
    }
}

impl Profile {
    pub(super) fn authorized<T>(&self, action: impl FnOnce() -> Result<T>) -> Result<T> {
        self.with_permit(lock(&self.dir, false)?, action)
    }

    pub(super) fn try_authorized<T>(&self, action: impl FnOnce() -> Result<T>) -> Result<T> {
        let guard = File::options()
            .read(true)
            .write(true)
            .open(self.dir.join(LOCK))?;
        guard.try_lock()?;
        self.with_permit(guard, action)
    }

    fn with_permit<T>(&self, guard: File, action: impl FnOnce() -> Result<T>) -> Result<T> {
        let policy = Policy::load(&self.dir, self.role)?;
        let mut permit = Vec::new();
        (&guard).take(33).read_to_end(&mut permit)?;
        if !policy.active
            || policy.binding != self.binding()
            || permit != policy.binding
            || policy.keys.last() != Some(&self.peer_key()?)
        {
            return Err("authorization withdrawn".into());
        }
        action()
    }
}
