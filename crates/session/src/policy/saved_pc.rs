//! A local display preference, never a connection target. The sidecar is
//! optional so damage to it cannot grant access or hide a valid revocation.
use super::{LOCK, NEXT, Policy, RECORD, Result, Role, replace, revoke, sha256};
use crate::{Preset, playback};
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
        Self::for_role(dir, Role::Laptop)
    }

    /// Advisory history only. Keep it out of SavedPc equality so saving a
    /// request cannot change connection identity or invalidate a retry.
    pub fn saved_playback(&self, dir: &Path) -> Option<Preset> {
        let approval = self.approval.as_ref()?;
        let guard = Self::shared_guard(dir).ok()??;
        if Self::under_lock(dir, &guard, Role::Laptop).ok()? != *self {
            return None;
        }
        Preset::restore(dir, &approval.binding).ok()
    }

    pub(crate) fn for_role(dir: &Path, role: Role) -> Self {
        Self::read(dir, role).unwrap_or_else(|_| Self::unreadable())
    }

    /// Explicit local setup check. Never open a socket, reserve a session,
    /// or infer remote approval from this result. The host uses this same
    /// check behind its private desktop wrapper.
    pub fn checked_here(&self, dir: &Path) -> bool {
        let Some(policy) = &self.approval else {
            return false;
        };
        if Self::for_role(dir, policy.role) != *self {
            return false;
        }
        let Ok(profile) = crate::Profile::load(dir, policy.role) else {
            return false;
        };
        profile.binding() == policy.binding
            && profile
                .try_authorized(|| {
                    if dir.join(NEXT).try_exists()? {
                        return Err("interrupted enrollment".into());
                    }
                    Ok(())
                })
                .is_ok()
    }

    /// Re-read both approval and credentials around every modal decision.
    /// The caller can only offer a local guide. No reservation is created.
    #[cfg(any(
        all(windows, not(feature = "loopback-fixture")),
        all(test, feature = "loopback-fixture")
    ))]
    pub(crate) fn setup_choice(
        &self,
        dir: &Path,
        choose: impl FnOnce() -> bool,
        instructions: impl FnOnce(),
    ) -> Option<bool> {
        if !self.checked_here(dir) {
            return None;
        }
        let test = choose();
        if !self.checked_here(dir) {
            return None;
        }
        if test {
            instructions();
            if !self.checked_here(dir) {
                return None;
            }
        }
        Some(test)
    }

    fn read(dir: &Path, role: Role) -> Result<Self> {
        match Self::shared_guard(dir)? {
            Some(guard) => Self::under_lock(dir, &guard, role),
            None => Ok(Self::empty(LaptopPairing::Missing)),
        }
    }

    fn shared_guard(dir: &Path) -> Result<Option<File>> {
        match dir.symlink_metadata() {
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
            Ok(meta) if meta.is_dir() => (),
            _ => return Err("invalid profile directory".into()),
        }
        crate::check_storage(dir)?;
        if dir.join(NEXT).try_exists()? {
            return Err("interrupted enrollment".into());
        }
        Self::open_shared_lock(dir)
    }

    fn open_shared_lock(dir: &Path) -> Result<Option<File>> {
        let lock = dir.join(LOCK);
        match lock.symlink_metadata() {
            Err(e) if e.kind() == ErrorKind::NotFound && !dir.join(RECORD).try_exists()? => {
                return Ok(None);
            }
            Ok(meta) if meta.is_file() => (),
            _ => return Err("invalid policy lock".into()),
        }
        let guard = File::open(lock)?;
        guard.try_lock_shared()?;
        Ok(Some(guard))
    }

    fn under_lock(dir: &Path, guard: &File, role: Role) -> Result<Self> {
        if dir.join(NEXT).try_exists()? {
            return Err("interrupted enrollment".into());
        }
        let policy = Policy::load(dir, role)?;
        let mut permit = Vec::new();
        guard.take(33).read_to_end(&mut permit)?;
        Ok(match policy.active {
            true if permit == policy.binding => Self {
                status: LaptopPairing::Approved,
                name: Some(match role {
                    Role::Laptop => read_name(dir, &policy).unwrap_or_else(|_| "Gaming PC".into()),
                    Role::Host => "Laptop".into(),
                }),
                approval: Some(policy),
            },
            false if permit.is_empty() => Self::empty(LaptopPairing::Revoked),
            _ => Self::unreadable(),
        })
    }

    // Called under the worker's existing host authorization lock. The
    // approved peer must still be the one reviewed before dispatch.
    pub(crate) fn matches_host(&self, profile: &crate::Profile) -> bool {
        profile.role == Role::Host
            && self.approval.as_ref().is_some_and(|policy| {
                policy.role == Role::Host && policy.active && policy.binding == profile.binding()
            })
            && matches!(profile.dir.join(NEXT).try_exists(), Ok(false))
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
        if self != &Self::under_lock(dir, &guard, Role::Laptop)? {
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
            "Forget “{name}” on this laptop?\n\nThis revokes local approval and removes the local name and saved playback preference. \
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
        if self != &Self::read(dir, Role::Laptop)? {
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
    if !stream_io_windows::private_storage::owner_only(&path) {
        return Err("private session lock required".into());
    }
    guard.try_lock()?;
    Ok(guard)
}

pub(super) fn clear_name(dir: &Path) -> Result<()> {
    for record in [NAME, STAGE, playback::QUALITY, playback::STAGE] {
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
    if !stream_io_windows::private_storage::owner_only(&dir.join(NAME)) {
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

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::os::unix::fs::DirBuilderExt;

    struct Scratch(PathBuf);
    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn only_a_current_confirmed_forget_removes_the_playback_preference() {
        // A forked fixture can inherit a policy lock until its child execs.
        #[cfg(any(feature = "live-test", feature = "setup-test"))]
        let _fork_guard = crate::TEST_FORK_ISOLATION
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let path = std::env::temp_dir().join(format!("sio-forget-{}", std::process::id()));
        fs::DirBuilder::new().mode(0o700).create(&path).unwrap();
        let scratch = Scratch(path);
        let dir = &scratch.0;
        let mut policy = Policy {
            active: true,
            role: Role::Laptop,
            binding: [1; 32],
            keys: vec![[2; 32]],
        };
        policy.save(dir).unwrap();
        fs::write(dir.join(LOCK), policy.binding).unwrap();
        let records = [NAME, STAGE, "live.quality", "live.quality.next"].map(|name| dir.join(name));
        for file in &records {
            fs::write(file, b"damaged").unwrap();
        }
        let pc = SavedPc::load(dir);
        assert_eq!(pc.status(), LaptopPairing::Approved);
        assert!(!pc.checked_here(dir)); // missing credentials
        assert!(!pc.forget(dir, |_| false).unwrap());
        assert!(records.iter().all(|p| p.exists()));
        policy.binding = [3; 32];
        policy.save(dir).unwrap();
        fs::write(dir.join(LOCK), policy.binding).unwrap();
        assert!(pc.forget(dir, |_| true).is_err());
        assert!(records.iter().all(|p| p.exists()));
        assert!(SavedPc::load(dir).forget(dir, |_| true).unwrap());
        assert!(records.iter().all(|p| !p.exists()));
        assert_eq!(SavedPc::load(dir).status(), LaptopPairing::Revoked);

        policy.role = Role::Host;
        policy.save(dir).unwrap();
        assert_eq!(
            SavedPc::for_role(dir, Role::Host).status(),
            LaptopPairing::Unreadable
        );
        fs::write(dir.join(LOCK), policy.binding).unwrap();
        let laptop = SavedPc::for_role(dir, Role::Host);
        assert_eq!(laptop.status(), LaptopPairing::Approved);
        assert_eq!(laptop.name(), Some("Laptop"));
        assert_eq!(SavedPc::load(dir).status(), LaptopPairing::Unreadable);
        fs::write(dir.join(NEXT), b"interrupted").unwrap();
        assert_eq!(
            SavedPc::for_role(dir, Role::Host).status(),
            LaptopPairing::Unreadable
        );
    }
}

#[cfg(all(test, feature = "loopback-fixture"))]
#[test]
#[ignore = "run through the disposable fixture runner with --setup-handoff"]
fn setup_handoff_rechecks_only_the_current_local_pair() {
    use crate::{Change, ReviewError, guided_review};
    let root = PathBuf::from(std::env::var_os("STREAM_IO_FIXTURE_ROOT").unwrap());
    for (role, local, peer) in [
        (Role::Laptop, "laptop", "host"),
        (Role::Host, "host", "laptop"),
    ] {
        let dir = root.join(format!("handoff-{local}"));
        fs::create_dir(&dir).unwrap();
        for (src, dest) in [
            ("root", "root"),
            (local, "identity"),
            (&format!("{local}-key"), "identity-key"),
            (peer, "peer"),
        ] {
            fs::copy(
                root.join(format!("{src}.der")),
                dir.join(format!("{dest}.der")),
            )
            .unwrap();
        }
        let address = dir.join("host-address.txt");
        fs::write(&address, "127.0.0.1:23456").unwrap();
        fs::write(dir.join("client-ip.txt"), "127.0.0.1").unwrap();
        let load = || SavedPc::for_role(&dir, role);
        assert_eq!(
            guided_review(&dir, role, |_| false, |_| panic!()).unwrap(),
            Change::Declined
        );
        assert_eq!(load().status(), LaptopPairing::Missing);
        assert_eq!(
            guided_review(
                &dir,
                role,
                |_| true,
                |_| {
                    fs::write(&address, "127.0.0.1:23457").unwrap();
                    true
                }
            ),
            Err(ReviewError::Failed)
        );
        assert_eq!(load().status(), LaptopPairing::Missing);
        fs::write(&address, "127.0.0.1:23456").unwrap();
        assert_eq!(
            guided_review(&dir, role, |_| true, |_| false).unwrap(),
            Change::Declined
        );
        assert_eq!(load().setup_choice(&dir, || panic!(), || panic!()), None);
        assert_eq!(
            guided_review(&dir, role, |_| true, |_| true).unwrap(),
            Change::Approved
        );
        let saved = load();
        assert_eq!(
            guided_review(&dir, role, |_| false, |_| panic!()).unwrap(),
            Change::Declined
        );
        assert!(saved == load());
        assert_eq!(saved.setup_choice(&dir, || false, || panic!()), Some(false));
        let mut shown = false;
        assert_eq!(
            load().setup_choice(&dir, || true, || shown = true),
            Some(true)
        );
        assert!(shown);
        assert!(!dir.join(SESSION).exists());
        assert_eq!(
            saved.setup_choice(
                &dir,
                || {
                    fs::write(&address, "127.0.0.1:23457").unwrap();
                    true
                },
                || panic!()
            ),
            None
        );
        fs::write(&address, "127.0.0.1:23456").unwrap();
        assert_eq!(
            saved.setup_choice(
                &dir,
                || true,
                || {
                    let target = if role == Role::Host {
                        "peer.der"
                    } else {
                        "identity.der"
                    };
                    fs::copy(root.join("expired.der"), dir.join(target)).unwrap();
                    if role == Role::Laptop {
                        fs::copy(root.join("expired-key.der"), dir.join("identity-key.der"))
                            .unwrap();
                    }
                }
            ),
            None
        );
        assert_eq!(load().setup_choice(&dir, || panic!(), || panic!()), None);
        assert_eq!(
            guided_review(&dir, role, |_| true, |_| true).unwrap(),
            Change::Revoked
        );
        assert_eq!(saved.setup_choice(&dir, || panic!(), || panic!()), None);
    }
}
