//! A local display preference, never a connection target. The sidecar is
//! optional so damage to it cannot grant access or hide a valid revocation.
use super::{LOCK, NEXT, Policy, RECORD, Result, Role, replace, revoke, sha256};
use std::{
    fs::{self, File},
    io::{ErrorKind, Read},
    path::{Path, PathBuf},
    sync::atomic::AtomicBool,
};

const NAME: &str = "pc.name";
const STAGE: &str = "pc.name.next";
const SESSION: &str = "laptop.lock";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LaptopPairing {
    Missing,
    Approved,
    Revoked,
    Unreadable,
}

/// Only menu text and local status are public. Keep the enrollment snapshot
/// opaque and compare it again after each modal owner decision.
#[derive(Clone, PartialEq, Eq)]
pub struct SavedPc {
    status: LaptopPairing,
    approval: Option<Policy>,
    name: Option<String>,
}

pub fn laptop_pairing(dir: &Path) -> LaptopPairing {
    SavedPc::load(dir).status()
}

impl SavedPc {
    fn empty(status: LaptopPairing) -> Self {
        Self {
            status,
            approval: None,
            name: None,
        }
    }

    pub fn unreadable() -> Self {
        Self::empty(LaptopPairing::Unreadable)
    }

    pub fn status(&self) -> LaptopPairing {
        self.status
    }

    pub fn name(&self) -> Option<&str> {
        self.name.as_deref()
    }

    /// Read only saved local approval, never credentials or the peer. This
    /// is advisory. Only connect validates the profile and authenticates.
    pub fn load(dir: &Path) -> Self {
        Self::read(dir).unwrap_or_else(|_| Self::unreadable())
    }

    fn read(dir: &Path) -> Result<Self> {
        let missing = Self::empty(LaptopPairing::Missing);
        match dir.symlink_metadata() {
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(missing),
            Ok(meta) if meta.is_dir() => (),
            _ => return Ok(Self::unreadable()),
        }
        crate::check_storage(dir)?;
        if dir.join(NEXT).try_exists()? {
            return Ok(Self::unreadable());
        }
        let lock = dir.join(LOCK);
        match lock.symlink_metadata() {
            Err(e) if e.kind() == ErrorKind::NotFound && !dir.join(RECORD).try_exists()? => {
                return Ok(missing);
            }
            Ok(meta) if meta.is_file() => (),
            _ => return Ok(Self::unreadable()),
        }
        let guard = File::open(lock)?;
        guard.try_lock_shared()?;
        Self::under_lock(dir, &guard)
    }

    fn under_lock(dir: &Path, guard: &File) -> Result<Self> {
        if dir.join(NEXT).try_exists()? {
            return Err("interrupted enrollment".into());
        }
        let policy = Policy::load(dir, Role::Laptop)?;
        let mut permit = Vec::new();
        guard.take(33).read_to_end(&mut permit)?;
        Ok(match policy.active {
            true if permit == policy.binding => Self {
                status: LaptopPairing::Approved,
                name: Some(read_name(dir, &policy).unwrap_or_else(|_| "Gaming PC".into())),
                approval: Some(policy),
            },
            false if permit.is_empty() => Self::empty(LaptopPairing::Revoked),
            _ => Self::unreadable(),
        })
    }

    fn current(&self, dir: &Path) -> Result<(File, &Policy)> {
        let approval = self.approval.as_ref().ok_or("not approved")?;
        crate::check_storage(dir)?;
        if !dir.join(LOCK).symlink_metadata()?.is_file() {
            return Err("invalid policy lock".into());
        }
        let guard = File::options()
            .read(true)
            .write(true)
            .open(dir.join(LOCK))?;
        guard.try_lock()?;
        if self != &Self::under_lock(dir, &guard)? {
            return Err("pairing changed".into());
        }
        Ok((guard, approval))
    }

    /// The caller collects a local name without holding a lock. Cancellation
    /// and stale dialogs leave all records alone.
    pub fn rename(&self, dir: &Path, edit: impl FnOnce(&str) -> Option<String>) -> Result<bool> {
        let Some(old) = self.name() else {
            return Err("not approved".into());
        };
        let Some(name) = edit(old) else {
            return Ok(false);
        };
        let (guard, policy) = self.current(dir)?;
        let bytes = encode_name(policy, &name)?;
        replace(dir, STAGE, NAME, &bytes)?;
        drop(guard);
        Ok(true)
    }

    pub fn forget(&self, dir: &Path, confirm: impl FnOnce(&str) -> bool) -> Result<bool> {
        let name = self.name().ok_or("not approved")?;
        // An existing reservation can belong to another window. Check
        // without creating a file on cancellation or holding a lock over UI.
        if dir.join(SESSION).try_exists()? {
            drop(reserve(dir)?);
        }
        if !confirm(&format!(
            "Forget “{name}” on this laptop?\n\nThis revokes local approval and removes the local name. \
             The PC’s approval is unchanged. Reconnecting requires a new PC key, certificate and approval. \
             Previous keys stay blocked.\n\nChoose No to keep this PC."
        )) {
            return Ok(false);
        }
        let _idle = reserve(dir)?;
        let (guard, policy) = self.current(dir)?;
        revoke(dir, &guard, policy.clone())?;
        Ok(true)
    }

    /// Reserve before dispatch so even another laptop window cannot remove
    /// or replace this approval while connecting, connected or disconnecting.
    pub fn begin_connection(&self, dir: &Path) -> Result<LaptopAttempt> {
        self.approval.as_ref().ok_or("not approved")?;
        let reservation = reserve(dir)?;
        if self != &Self::read(dir)? {
            return Err("pairing changed".into());
        }
        Ok(LaptopAttempt {
            dir: dir.to_owned(),
            _reservation: reservation,
        })
    }
}

/// A distinct OS lock lives through worker cleanup. No policy lock is held
/// across network reads. Existing policy and TLS checks still run in full.
pub struct LaptopAttempt {
    dir: PathBuf,
    _reservation: File,
}

impl LaptopAttempt {
    pub fn connect(self, cancel: &AtomicBool, connected: impl FnOnce()) -> Result<()> {
        crate::connect(&self.dir, cancel, connected)
    }
}

pub(super) fn reserve(dir: &Path) -> Result<File> {
    crate::check_storage(dir)?;
    let path = dir.join(SESSION);
    match path.symlink_metadata() {
        Err(e) if e.kind() == ErrorKind::NotFound => (),
        Ok(meta) if meta.is_file() => (),
        _ => return Err("invalid session lock".into()),
    }
    let guard = File::options()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(&path)?;
    #[cfg(windows)]
    if !crate::private_storage::owner_only(&path) {
        return Err("private session lock required".into());
    }
    guard.try_lock()?;
    Ok(guard)
}

pub(super) fn clear_name(dir: &Path) -> Result<()> {
    for record in [NAME, STAGE] {
        match fs::remove_file(dir.join(record)) {
            Err(e) if e.kind() == ErrorKind::NotFound => (),
            result => result?,
        }
    }
    Ok(())
}

pub(crate) fn valid_name(name: &str) -> bool {
    (1..=24).contains(&name.len())
        && name.trim() == name
        && name.bytes().any(|b| b.is_ascii_alphanumeric())
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b' ' | b'-'))
}

fn encode_name(policy: &Policy, name: &str) -> Result<Vec<u8>> {
    if !valid_name(name) {
        return Err("invalid PC name".into());
    }
    let mut bytes = b"PC01".to_vec();
    bytes.extend(policy.binding);
    bytes.extend(name.as_bytes());
    bytes.extend(sha256(&bytes));
    Ok(bytes)
}

fn read_name(dir: &Path, policy: &Policy) -> Result<String> {
    #[cfg(windows)]
    if !crate::private_storage::owner_only(&dir.join(NAME)) {
        return Err("private preference required".into());
    }
    let bytes = crate::read(dir, NAME)?;
    if !(69..=92).contains(&bytes.len()) {
        return Err("invalid PC name record".into());
    }
    let name = std::str::from_utf8(&bytes[36..bytes.len() - 32])?;
    if encode_name(policy, name)? != bytes {
        return Err("damaged or stale PC name".into());
    }
    Ok(name.to_owned())
}
