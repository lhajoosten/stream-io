//! Runtime preconditions shared by the separate layout, media and audit fixtures.

use std::{
    env,
    error::Error,
    ffi::c_void,
    fs,
    io::ErrorKind,
    os::windows::fs::MetadataExt,
    path::{Path, PathBuf},
    ptr,
};

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetCurrentProcess() -> *mut c_void;
    fn IsProcessInJob(process: *mut c_void, job: *mut c_void, result: *mut i32) -> i32;
}

fn plain_directory(path: &Path) -> bool {
    const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
    fs::symlink_metadata(path).is_ok_and(|metadata| {
        metadata.is_dir() && metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT == 0
    })
}

fn points_into(key: &str, root: &Path, name: &str) -> bool {
    let Some(path) = env::var_os(key).map(PathBuf::from) else {
        return false;
    };
    path.is_absolute()
        && path.file_name().is_some_and(|part| part == name)
        && path
            .parent()
            .and_then(|part| part.canonicalize().ok())
            .as_deref()
            == Some(root)
}

fn valid_directories(
    parent: &Path,
    root: &Path,
    canonical_root: &Path,
) -> Result<bool, Box<dyn Error>> {
    Ok(parent.is_absolute()
        && plain_directory(parent)
        && plain_directory(root)
        && canonical_root.parent() == Some(parent.canonicalize()?.as_path()))
}

fn proof_suffix(root: &Path) -> &str {
    root.file_name()
        .and_then(|part| part.to_str())
        .and_then(|name| name.strip_prefix("stream-io-shell-smoke-"))
        .unwrap_or_default()
}

fn valid_suffix(suffix: &str) -> bool {
    suffix.len() == 32 && suffix.bytes().all(|byte| byte.is_ascii_hexdigit())
}

fn valid_profile(root: &Path, canonical_root: &Path) -> bool {
    points_into("WEBVIEW2_USER_DATA_FOLDER", canonical_root, "profile")
        && points_into("LOCALAPPDATA", canonical_root, "local-app-data")
        && plain_directory(&root.join("local-app-data"))
        && fs::symlink_metadata(root.join("profile"))
            .is_err_and(|error| error.kind() == ErrorKind::NotFound)
}

pub(super) fn scratch() -> Result<PathBuf, Box<dyn Error>> {
    let parent = PathBuf::from(
        env::var_os("STREAM_IO_SHELL_PROOF_PARENT")
            .ok_or("missing disposable shell proof parent")?,
    );
    let root = env::current_dir()?;
    let suffix = proof_suffix(&root);
    let canonical_root = root.canonicalize()?;
    if env::args_os().count() != 1
        || !valid_directories(&parent, &root, &canonical_root)?
        || !valid_suffix(suffix)
        || !valid_profile(&root, &canonical_root)
    {
        return Err("invalid disposable shell proof directory or profile".into());
    }

    let mut confined = 0;
    // The current-process pseudo handle is valid for this query. The null Job
    // handle asks whether it belongs to any Job, and the BOOL output is writable.
    if unsafe { IsProcessInJob(GetCurrentProcess(), ptr::null_mut(), &mut confined) } == 0
        || confined == 0
    {
        return Err("the local shell proof requires an owned Job".into());
    }
    Ok(root)
}
