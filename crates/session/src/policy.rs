//! One local pair per owner-only directory. The lock file is never replaced.
//! Hold its exclusive OS lock across each authorization and control write, but
//! never over an owner dialog or a network read. Drop releases the lock.
use super::{Profile, Result, Role};
mod saved_pc;
use ring::digest::{SHA256, digest};
#[cfg(all(windows, not(feature = "loopback-fixture")))]
pub(crate) use saved_pc::valid_name;
#[cfg(all(windows, feature = "setup-test", not(feature = "loopback-fixture")))]
pub(super) fn reserve_setup(dir: &Path) -> Result<File> {
    saved_pc::reserve(dir)
}

pub use saved_pc::{LaptopAttempt, LaptopPairing, SavedPc, laptop_pairing};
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
    pub(super) fn encode(&self) -> Vec<u8> {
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
        replace(dir, NEXT, RECORD, &self.encode())
    }
}

pub(super) fn replace(dir: &Path, stage: &str, record: &str, bytes: &[u8]) -> Result<()> {
    let path = dir.join(stage);
    let mut file = File::create_new(&path)?;
    let result = (|| {
        file.write_all(bytes)?;
        file.sync_all()?;
        drop(file);
        fs::rename(&path, dir.join(record))
    })();
    if result.is_err() {
        let _ = fs::remove_file(path);
    }
    Ok(result?)
}

// Pairing has a cancellable deadline. Do not leave its worker waiting on
// another process after the invitation closes. Existing sessions and
// blocking revocations retain their normal ordering.
pub(super) enum LockMode {
    Wait,
    Try,
}

fn lock(dir: &Path, create: bool, mode: LockMode) -> Result<File> {
    let file = File::options()
        .read(true)
        .write(true)
        .create_new(create)
        .open(dir.join(LOCK))?;
    match mode {
        LockMode::Wait => file.lock()?,
        LockMode::Try => file.try_lock()?,
    }
    Ok(file)
}

pub(super) fn snapshot(dir: &Path, role: Role) -> Result<Option<Policy>> {
    snapshot_with(dir, role, LockMode::Wait)
}

pub(super) fn snapshot_with(dir: &Path, role: Role, mode: LockMode) -> Result<Option<Policy>> {
    if !dir.join(LOCK).try_exists()? && !dir.join(RECORD).try_exists()? {
        return Ok(None);
    }
    let _guard = lock(dir, false, mode)?;
    Ok(Some(Policy::load(dir, role)?))
}

pub(super) fn commit(
    dir: &Path,
    role: Role,
    before: Option<Policy>,
    proposed: Option<&Profile>,
) -> Result<()> {
    commit_with(
        dir,
        CommitContext {
            role,
            mode: LockMode::Wait,
        },
        before,
        proposed,
        || Ok(()),
    )
}

// A newly prepared credential set may be installed only under the policy
// lock, after checking the exact prior state and key history. No prompts,
// processes or network operations inside the installer.
pub(super) struct CommitContext {
    pub role: Role,
    pub mode: LockMode,
}

pub(super) fn commit_with(
    dir: &Path,
    context: CommitContext,
    before: Option<Policy>,
    proposed: Option<&Profile>,
    install: impl FnOnce() -> Result<()>,
) -> Result<()> {
    let CommitContext { role, mode } = context;
    // Re-read under lock after the modal prompt. Never let a delayed approval
    // replace a newer record, or a stale revocation target a new pairing.
    // A native laptop worker reserves the approved PC before spawning.
    // Always take this separate lock before the short-lived policy lock.
    let _idle = if role == Role::Laptop && proposed.is_none() {
        Some(saved_pc::reserve(dir)?)
    } else {
        None
    };
    let mut guard = lock(dir, before.is_none(), mode)?;
    if let Some(expected) = &before {
        if &Policy::load(dir, role)? != expected {
            return Err("pairing changed".into());
        }
    } else if dir.join(RECORD).try_exists()? {
        return Err("unexpected enrollment".into());
    }
    if let Some(profile) = proposed {
        approve(
            dir,
            before,
            profile,
            ApprovalInstall {
                role,
                guard: &mut guard,
                install,
            },
        )
    } else {
        let current = before.filter(|p| p.active).ok_or("no current approval")?;
        revoke(dir, &guard, current)
    }
}

struct ApprovalInstall<'a, F> {
    role: Role,
    guard: &'a mut File,
    install: F,
}

fn approve(
    dir: &Path,
    before: Option<Policy>,
    profile: &Profile,
    approval: ApprovalInstall<impl FnOnce() -> Result<()>>,
) -> Result<()> {
    let ApprovalInstall {
        role,
        guard,
        install,
    } = approval;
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
    install()?;
    next.active = true;
    next.binding = profile.binding();
    next.keys.push(key);
    next.save(dir)?;
    // An interrupted approval remains disabled unless BOTH records match.
    guard.set_len(0)?;
    guard.write_all(&next.binding)?;
    guard.sync_all()?;
    Ok(())
}

fn revoke(dir: &Path, guard: &File, mut current: Policy) -> Result<()> {
    // Fence the generation before any cleanup or replacement. On failure
    // the empty permit denies admission and the owner can retry revocation.
    guard.set_len(0)?;
    guard.sync_all()?;
    if current.role == Role::Laptop {
        saved_pc::clear_name(dir)?;
    }
    current.active = false;
    current.save(dir)
}

impl Profile {
    pub(super) fn authorized<T>(&self, action: impl FnOnce() -> Result<T>) -> Result<T> {
        self.with_permit(lock(&self.dir, false, LockMode::Wait)?, action)
    }

    pub(super) fn try_authorized<T>(&self, action: impl FnOnce() -> Result<T>) -> Result<T> {
        self.with_permit(lock(&self.dir, false, LockMode::Try)?, action)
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
            return Err(Box::new(crate::SessionFailure::AuthorizationWithdrawn));
        }
        action()
    }
}
