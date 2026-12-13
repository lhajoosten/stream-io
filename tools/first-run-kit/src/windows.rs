use std::ffi::OsStr;
use std::fs;
use std::io;
use std::os::windows::ffi::OsStrExt;
use std::path::{Component, Path, Prefix};

use anyhow::{Context, Result, ensure};
use windows_sys::Win32::Globalization::{CSTR_EQUAL, CompareStringOrdinal};
use windows_sys::Win32::Storage::FileSystem::{GetDriveTypeW, MoveFileW};

const DRIVE_FIXED: u32 = 3;
const DESTINATION_ERROR: &str = "Use a new folder on a fixed drive outside the checkout";

pub fn validate_destination(root: &Path, destination: &Path) -> Result<()> {
    let Some(Component::Prefix(prefix)) = destination.components().next() else {
        anyhow::bail!(DESTINATION_ERROR);
    };
    let Prefix::Disk(drive) = prefix.kind() else {
        anyhow::bail!(DESTINATION_ERROR);
    };
    ensure!(
        destination.is_absolute() && destination.file_name().is_some(),
        DESTINATION_ERROR
    );
    let drive_root = [u16::from(drive), b':' as u16, b'\\' as u16, 0];
    // SAFETY: drive_root is a live NUL-terminated drive root, borrowed only during this call.
    ensure!(
        unsafe { GetDriveTypeW(drive_root.as_ptr()) } == DRIVE_FIXED,
        DESTINATION_ERROR
    );

    let parent = destination.parent().context(DESTINATION_ERROR)?;
    let canonical_parent = fs::canonicalize(parent).context(DESTINATION_ERROR)?;
    ensure!(canonical_parent.is_dir(), DESTINATION_ERROR);
    let actual = disk_components(&canonical_parent).context(DESTINATION_ERROR)?;
    let requested = disk_components(parent).context(DESTINATION_ERROR)?;
    ensure!(
        actual.len() == requested.len() && starts_with(&actual, &requested),
        DESTINATION_ERROR
    );
    let canonical_root = fs::canonicalize(root).context("Could not resolve the checkout")?;
    if let Some(root) = disk_components(&canonical_root) {
        ensure!(!starts_with(&actual, &root), DESTINATION_ERROR);
    }
    Ok(())
}

fn disk_components(path: &Path) -> Option<Vec<Vec<u16>>> {
    let mut parts = path.components();
    let Component::Prefix(prefix) = parts.next()? else {
        return None;
    };
    // canonicalize returns a verbatim prefix, while the input requires a drive-letter path.
    let drive = match prefix.kind() {
        Prefix::Disk(drive) | Prefix::VerbatimDisk(drive) => drive,
        _ => return None,
    };
    if parts.next()? != Component::RootDir {
        return None;
    }
    let mut components = vec![vec![u16::from(drive)]];
    for part in parts {
        let Component::Normal(name) = part else {
            return None;
        };
        components.push(name.encode_wide().collect());
    }
    Some(components)
}

fn starts_with(path: &[Vec<u16>], prefix: &[Vec<u16>]) -> bool {
    path.len() >= prefix.len()
        && path.iter().zip(prefix).all(|(left, right)| {
            let (Ok(left_len), Ok(right_len)) =
                (i32::try_from(left.len()), i32::try_from(right.len()))
            else {
                return false;
            };
            // SAFETY: Both slices are live and their explicit lengths fit in i32.
            (unsafe { CompareStringOrdinal(left.as_ptr(), left_len, right.as_ptr(), right_len, 1) })
                == CSTR_EQUAL
        })
}

fn wide(path: &OsStr) -> Result<Vec<u16>> {
    let mut units: Vec<_> = path.encode_wide().collect();
    ensure!(!units.contains(&0), "Path contains a NUL");
    units.push(0);
    Ok(units)
}

pub fn publish(source: &Path, destination: &Path) -> Result<()> {
    let source = wide(source.as_os_str())?;
    let destination = wide(destination.as_os_str())?;
    // SAFETY: Both path buffers are NUL-terminated and live throughout the call.
    // MoveFileW fails if a destination appeared since the last path check.
    if unsafe { MoveFileW(source.as_ptr(), destination.as_ptr()) } == 0 {
        return Err(io::Error::last_os_error())
            .context("Could not move the kits to the destination");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn rejects_destinations_inside_checkout_or_with_no_parent() {
        let temp = tempfile::tempdir().unwrap();
        let canonical = fs::canonicalize(temp.path()).unwrap();
        let mut components = canonical.components();
        let Some(Component::Prefix(prefix)) = components.next() else {
            panic!("Expected an absolute temp directory");
        };
        let Prefix::VerbatimDisk(drive) = prefix.kind() else {
            panic!("Expected a temp directory on a drive-letter volume");
        };
        assert_eq!(components.next(), Some(Component::RootDir));
        // The temporary directory may use an extended or aliased spelling.
        // Build a direct drive-letter path for the acceptance case.
        let mut direct = PathBuf::from(format!("{}:\\", char::from(drive)));
        direct.extend(components);

        let checkout = direct.join("checkout");
        fs::create_dir(&checkout).unwrap();
        validate_destination(&checkout, &direct.join("kit")).unwrap();
        assert!(validate_destination(&checkout, &checkout.join("kit")).is_err());
        assert!(validate_destination(&checkout, &direct.join("missing/kit")).is_err());
        assert!(validate_destination(&checkout, &canonical.join("kit")).is_err());
        assert!(validate_destination(&checkout, Path::new("relative-kit")).is_err());
    }

    #[test]
    fn move_preserves_an_existing_empty_destination() {
        let temp = tempfile::tempdir().unwrap();
        let source = temp.path().join("built");
        let destination = temp.path().join("existing");
        fs::create_dir(&source).unwrap();
        fs::write(source.join("INVENTORY.txt"), b"inventory").unwrap();
        fs::create_dir(&destination).unwrap();
        assert!(publish(&source, &destination).is_err());
        assert!(source.join("INVENTORY.txt").is_file());
        assert!(fs::read_dir(&destination).unwrap().next().is_none());
    }
}
