//! Verify and pin the two local media tools through process creation.
use super::Result;
use ring::digest::{Context, SHA256};
use std::{fs::File, io::Read, path::PathBuf};

pub(super) struct Pinned {
    pub path: PathBuf,
    // Keep write and delete sharing disabled through process creation.
    _guard: File,
}

impl Pinned {
    pub fn open(path: PathBuf, name: &str, digest: &str) -> Result<Self> {
        if digest.len() != 64 || !digest.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err("expected SHA-256".into());
        }
        let resolved = crate::local::checked(path.clone(), Some(name)).ok_or("invalid path")?;
        let mut file = stream_io_windows::codec::open_read_only(&resolved)?;
        let mut hash = Context::new(&SHA256);
        let mut buffer = [0; 16384];
        let mut remaining = 128 * 1024 * 1024usize;
        loop {
            let count = file.read(&mut buffer)?;
            if count == 0 {
                break;
            }
            remaining = remaining.checked_sub(count).ok_or("executable too large")?;
            hash.update(&buffer[..count]);
        }
        let actual: String = hash
            .finish()
            .as_ref()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        if !actual.eq_ignore_ascii_case(digest) {
            return Err("unexpected executable".into());
        }
        Ok(Self { path, _guard: file })
    }
}
