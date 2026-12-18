//! Separate, opt-in post-share exchange. No codec or media on this opening.
use super::{
    DesktopTrace, Events, IO_TIMEOUT, Profile, Result, Role, Route, open_client_while,
    open_host_while, receive,
};
use crate::{close_client_inner, close_host_inner, host::Control};
use ring::rand::{SecureRandom, SystemRandom};
use std::{
    io::{Read, Write},
    path::{Path, PathBuf},
};

pub type Id = [u8; 16];
pub const LIMIT: usize = 20;
pub const MAX_BYTES: usize = 2 * 1024 * 1024;
const OPEN: &[u8; 4] = b"DGN1";

pub struct Pair {
    dir: PathBuf,
    binding: [u8; 32],
    role: Role,
}

pub fn random_id() -> Result<Id> {
    let mut id = [0; 16];
    SystemRandom::new()
        .fill(&mut id)
        .map_err(|_| "diagnostic ID generation failed")?;
    Ok(id)
}

impl Pair {
    pub fn installed(role: Role) -> Result<Self> {
        #[cfg(all(windows, not(feature = "loopback-fixture")))]
        return Self::load(crate::desktop::directory()?, role);
        #[cfg(not(all(windows, not(feature = "loopback-fixture"))))]
        {
            let _ = role;
            Err("requires installed Windows pair".into())
        }
    }

    #[cfg(any(test, all(windows, not(feature = "loopback-fixture"))))]
    pub(crate) fn load(dir: PathBuf, role: Role) -> Result<Self> {
        let profile = Profile::load(&dir, role)?;
        profile.try_authorized(|| Ok(()))?;
        Ok(Self {
            dir,
            binding: profile.binding(),
            role,
        })
    }

    pub fn attempt(&self, trace: &DesktopTrace) -> Result<Option<Id>> {
        match trace.attempt {
            Some((id, binding)) if binding == self.binding => Ok(Some(id)),
            None => Ok(None),
            _ => Err("pair changed".into()),
        }
    }

    /// Keep pair-specific state separate from enrollment and exported data.
    pub fn directories(&self) -> Result<(PathBuf, PathBuf)> {
        let root = self.dir.parent().ok_or("missing app directory")?;
        let exports = subdirectory(root, "Diagnostics")?;
        let name: String = self.binding[..16]
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        let cache = subdirectory(&exports, &name)?;
        Ok((cache, exports))
    }

    pub fn sync(
        &self,
        reports: &mut impl Reports,
        stopped: impl Fn() -> bool + Sync,
    ) -> Result<()> {
        let owner = Control::new();
        // Forward Stop to the same nonblocking I/O control used for streaming,
        // including while a peer is silent in the handshake or close.
        std::thread::scope(|scope| {
            let (done, wait) = std::sync::mpsc::channel::<()>();
            let monitor = owner.clone();
            let cancelled = &stopped;
            std::thread::Builder::new().spawn_scoped(scope, move || {
                while let Err(std::sync::mpsc::RecvTimeoutError::Timeout) =
                    wait.recv_timeout(std::time::Duration::from_millis(25))
                {
                    if cancelled() {
                        monitor.stop();
                        break;
                    }
                }
            })?;
            let result = self.exchange(reports, &stopped, Events::Window(owner));
            drop(done);
            result
        })
    }

    fn exchange(
        &self,
        reports: &mut impl Reports,
        stopped: impl Fn() -> bool,
        mut control: Events<'_>,
    ) -> Result<()> {
        let current = |p: &Profile| !stopped() && p.binding() == self.binding;
        match self.role {
            Role::Host => {
                let (profile, mut stream, id) = open_host_while(
                    &self.dir,
                    IO_TIMEOUT,
                    OPEN,
                    Route::Discovery,
                    &mut control,
                    None,
                    current,
                )?;
                stream.sock.phase(IO_TIMEOUT, IO_TIMEOUT);
                respond(&mut stream, reports, |stream, bytes| {
                    profile.try_authorized(|| {
                        if !current(&profile) {
                            return Err("diagnostic transfer stopped".into());
                        }
                        stream.write_all(bytes)?;
                        stream.flush()?;
                        Ok(())
                    })
                })?;
                receive(&mut stream, b"CLOS", &id)?;
                close_host_inner(&profile, stream, id, &control)
            }
            Role::Laptop => {
                let profile = Profile::load(&self.dir, Role::Laptop)?;
                if !current(&profile) {
                    return Err("diagnostic transfer stopped".into());
                }
                let (profile, mut stream, id) = open_client_while(
                    profile,
                    &stopped,
                    OPEN,
                    true,
                    Route::Discovery,
                    Some(&control),
                )?;
                stream.sock.phase(IO_TIMEOUT, IO_TIMEOUT);
                let request = request(reports.missing()?)?;
                profile.try_authorized(|| {
                    if stopped() {
                        return Err("diagnostic transfer stopped".into());
                    }
                    stream.write_all(&request)?;
                    stream.flush()?;
                    Ok(())
                })?;
                for raw in request[1..].as_chunks::<16>().0 {
                    let bytes = read_report(&mut stream)?;
                    if !bytes.is_empty() {
                        profile.try_authorized(|| {
                            if stopped() {
                                return Err("diagnostic transfer stopped".into());
                            }
                            reports.accept(*raw, &bytes)
                        })?;
                    }
                }
                close_client_inner(&profile, stream, id, &control)
            }
        }
    }
}

fn subdirectory(root: &Path, name: &str) -> Result<PathBuf> {
    #[cfg(windows)]
    if !crate::local::local(root) {
        return Err("expected local app directory".into());
    }
    let path = root.join(name);
    match std::fs::create_dir(&path) {
        Ok(()) => (),
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => (),
        Err(e) => return Err(e.into()),
    }
    if !path.symlink_metadata()?.is_dir() {
        return Err("expected diagnostics directory".into());
    }
    #[cfg(windows)]
    if !crate::local::local(&path) {
        return Err("expected local diagnostics directory".into());
    }
    Ok(path)
}

pub trait Reports {
    fn missing(&self) -> Result<Vec<Id>>;
    fn host_report(&self, id: Id) -> Result<Option<Vec<u8>>>;
    fn accept(&mut self, id: Id, bytes: &[u8]) -> Result<()>;
}

fn request(ids: Vec<Id>) -> Result<Vec<u8>> {
    if ids.len() > LIMIT {
        return Err("too many diagnostic requests".into());
    }
    let mut bytes = vec![ids.len() as u8];
    bytes.extend(ids.into_iter().flatten());
    Ok(bytes)
}

fn respond<S: Read>(
    stream: &mut S,
    reports: &impl Reports,
    mut send: impl FnMut(&mut S, &[u8]) -> Result<()>,
) -> Result<()> {
    let mut count = [0];
    stream.read_exact(&mut count)?;
    if count[0] as usize > LIMIT {
        return Err("too many diagnostic requests".into());
    }
    let mut seen = std::collections::BTreeSet::new();
    for _ in 0..count[0] {
        let mut id = [0; 16];
        stream.read_exact(&mut id)?;
        if !seen.insert(id) {
            return Err("duplicate diagnostic request".into());
        }
        let data = reports.host_report(id)?.unwrap_or_default();
        if data.len() > MAX_BYTES {
            return Err("oversized diagnostic report".into());
        }
        send(stream, &(data.len() as u32).to_be_bytes())?;
        for chunk in data.chunks(65536) {
            send(stream, chunk)?;
        }
    }
    Ok(())
}

fn read_report(stream: &mut impl Read) -> Result<Vec<u8>> {
    let mut size = [0; 4];
    stream.read_exact(&mut size)?;
    let len = u32::from_be_bytes(size) as usize;
    if len > MAX_BYTES {
        return Err("oversized diagnostic report".into());
    }
    let mut bytes = vec![0; len];
    stream.read_exact(&mut bytes)?;
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bounded_framing_rejects_truncation_and_excess_before_allocation() {
        assert!(request(vec![[0; 16]; LIMIT + 1]).is_err());
        assert!(read_report(&mut &[0, 0, 0, 2, 1][..]).is_err());
        assert!(read_report(&mut &[255; 4][..]).is_err());
    }
}
