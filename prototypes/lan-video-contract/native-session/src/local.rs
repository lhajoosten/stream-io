//! Validate local paths shared by the two opt-in synthetic launchers.
use std::path::PathBuf;

#[cfg(windows)]
pub(super) fn local(path: &std::path::Path) -> bool {
    use std::{
        os::windows::fs::MetadataExt,
        path::{Component, Prefix},
    };
    use windows_sys::Win32::Storage::FileSystem::{FILE_ATTRIBUTE_REPARSE_POINT, GetDriveTypeW};

    let Some(Component::Prefix(prefix)) = path.components().next() else {
        return false;
    };
    let Prefix::Disk(letter) = prefix.kind() else {
        return false;
    };
    let root = [letter as u16, b':' as u16, b'\\' as u16, 0];
    const DRIVE_FIXED: u32 = 3;
    // SAFETY: root is a NUL-terminated UTF-16 drive root. This synchronous
    // query neither retains nor mutates the pointer.
    if unsafe { GetDriveTypeW(root.as_ptr()) } != DRIVE_FIXED {
        return false;
    }
    // Walk outward from the root. Reject links and junctions before crossing
    // them, as well as parent traversal, device paths and alternate streams.
    let mut current = PathBuf::new();
    for component in path.components() {
        current.push(component);
        match component {
            Component::Prefix(_) | Component::RootDir => continue,
            Component::Normal(name) if !name.as_encoded_bytes().contains(&b':') => (),
            _ => return false,
        }
        if !current
            .symlink_metadata()
            .is_ok_and(|m| m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT == 0)
        {
            return false;
        }
    }
    true
}

pub(super) fn checked(path: PathBuf, expected: Option<&str>) -> Option<PathBuf> {
    if !path.is_absolute() {
        return None;
    }
    #[cfg(windows)]
    if !local(&path) {
        return None;
    }
    let resolved = path.canonicalize().ok()?;
    #[cfg(windows)]
    {
        use std::path::{Component, Prefix};
        let Some(Component::Prefix(prefix)) = resolved.components().next() else {
            return None;
        };
        if !matches!(prefix.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_)) {
            return None;
        }
    }
    match expected {
        Some(name) => {
            for p in [&path, &resolved] {
                if !p.file_name()?.eq_ignore_ascii_case(name) {
                    return None;
                }
            }
            resolved.is_file().then_some(resolved)
        }
        None => resolved.is_dir().then_some(resolved),
    }
}
