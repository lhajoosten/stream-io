use std::ffi::{OsStr, OsString};
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::Path;
use std::ptr::null_mut;
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use anyhow::{Context, Result, ensure};
use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS};
use windows::Win32::Globalization::{CSTR_EQUAL, CompareStringOrdinal};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
    CoUninitialize, IPersistFile, STGM_READ,
};
use windows::Win32::System::Environment::ExpandEnvironmentStringsW;
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, REG_SAM_FLAGS, RRF_RT_REG_SZ,
    RegCloseKey, RegGetValueW, RegOpenKeyExW,
};
use windows::Win32::UI::Shell::{IShellLinkW, SLGP_RAWPATH, ShellLink};
use windows::core::{Interface, PCWSTR};

use super::{Hive, Profile};

const MAX_WIDE: usize = 32768;

fn terminated(value: &OsStr) -> Vec<u16> {
    value.encode_wide().chain([0]).collect()
}

fn text(buffer: &[u16]) -> Result<&[u16]> {
    let end = buffer
        .iter()
        .position(|unit| *unit == 0)
        .context("Missing UTF-16 terminator")?;
    Ok(&buffer[..end])
}

struct RegistryKey(HKEY);

impl RegistryKey {
    fn open(profile: &Profile, hive: Hive, access: REG_SAM_FLAGS) -> Result<Option<Self>> {
        let parent = match hive {
            Hive::User => HKEY_CURRENT_USER,
            Hive::Machine => HKEY_LOCAL_MACHINE,
        };
        let path = terminated(OsStr::new(&profile.registry_key()));
        let mut key = HKEY::default();
        // SAFETY: parent is a predefined handle; path is NUL-terminated for the call.
        // On success the API initializes `key` and transfers ownership to this caller.
        let result =
            unsafe { RegOpenKeyExW(parent, PCWSTR(path.as_ptr()), None, access, &mut key) };
        match result {
            ERROR_SUCCESS => Ok(Some(Self(key))),
            ERROR_FILE_NOT_FOUND => Ok(None),
            error => Err(std::io::Error::from_raw_os_error(error.0 as i32).into()),
        }
    }

    fn string(&self, name: &str) -> Result<OsString> {
        let name = terminated(OsStr::new(name));
        let mut data = vec![0u16; MAX_WIDE];
        let mut bytes = (data.len() * size_of::<u16>()) as u32;
        // SAFETY: the owned registry handle stays live, name is NUL-terminated, and
        // `bytes` describes the allocated, aligned writable output buffer.
        let result = unsafe {
            RegGetValueW(
                self.0,
                PCWSTR::null(),
                PCWSTR(name.as_ptr()),
                RRF_RT_REG_SZ,
                None,
                Some(data.as_mut_ptr().cast()),
                Some(&mut bytes),
            )
        };
        ensure!(
            result == ERROR_SUCCESS,
            "Read registry string failed: {result:?}"
        );
        let bytes = bytes as usize;
        ensure!(
            bytes <= data.len() * size_of::<u16>() && bytes.is_multiple_of(size_of::<u16>()),
            "Wrong registry string length"
        );
        let data = &data[..bytes / size_of::<u16>()];
        let contents = text(data)?;
        ensure!(
            contents.len() + 1 == data.len(),
            "Unexpected embedded registry string NUL"
        );
        Ok(OsString::from_wide(contents))
    }
}

impl Drop for RegistryKey {
    fn drop(&mut self) {
        // SAFETY: successful open returned this unique owned handle, and Drop closes it once.
        let _ = unsafe { RegCloseKey(self.0) };
    }
}

pub(super) fn registry_exists(profile: &Profile, hive: Hive) -> Result<bool> {
    Ok(RegistryKey::open(profile, hive, KEY_READ)?.is_some())
}

#[cfg(target_arch = "x86_64")]
pub(super) fn registry_exists_32(profile: &Profile, hive: Hive) -> Result<bool> {
    use windows::Win32::System::Registry::KEY_WOW64_32KEY;
    Ok(RegistryKey::open(profile, hive, KEY_READ | KEY_WOW64_32KEY)?.is_some())
}

pub(super) fn registry_value(profile: &Profile, name: &str) -> Result<OsString> {
    RegistryKey::open(profile, Hive::User, KEY_READ)?
        .context("Missing per-user uninstall key")?
        .string(name)
        .with_context(|| format!("Read {name}"))
}

struct Apartment;

impl Apartment {
    fn initialize() -> Result<Self> {
        // SAFETY: the shortcut worker is a fresh thread and uses this apartment only
        // until its thread-local `Apartment` drops. None supplies the reserved null pointer.
        unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.ok()?;
        Ok(Self)
    }
}

impl Drop for Apartment {
    fn drop(&mut self) {
        // SAFETY: this runs on the initializing thread after its COM objects are released.
        unsafe { CoUninitialize() };
    }
}

fn path_matches(path: &[u16], expected: &Path) -> bool {
    let expected: Vec<_> = expected.as_os_str().encode_wide().collect();
    // SAFETY: both slices are valid for their explicit lengths during the comparison.
    let comparison = unsafe { CompareStringOrdinal(path, &expected, true) };
    comparison == CSTR_EQUAL
}

pub(super) fn same_folder(folder: &Path, expected: &Path) -> bool {
    let mut expected = expected.components();
    folder.components().all(|component| {
        expected.next().is_some_and(|other| {
            let name: Vec<_> = component.as_os_str().encode_wide().collect();
            path_matches(&name, Path::new(other.as_os_str()))
        })
    }) && expected.next().is_none()
}

fn expanded_matches(buffer: &[u16], expected: &Path) -> Result<bool> {
    text(buffer)?;
    let mut expanded = vec![0u16; MAX_WIDE];
    // SAFETY: text verified termination inside the source buffer. The API receives
    // separate allocated, non-aliasing slices and writes within the supplied length.
    let len = unsafe { ExpandEnvironmentStringsW(PCWSTR(buffer.as_ptr()), Some(&mut expanded)) };
    ensure!(
        (1..=expanded.len()).contains(&(len as usize)),
        "Could not expand shortcut path"
    );
    Ok(path_matches(text(&expanded[..len as usize])?, expected))
}

fn read_link(link: &Path, target: &Path, icon: Option<(&Path, &Path)>) -> Result<()> {
    let _apartment = Apartment::initialize()?;
    // SAFETY: ShellLink is a system in-process COM class. The apartment is live
    // and both local interface references are released before it is uninitialized.
    let shell: IShellLinkW = unsafe { CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER) }?;
    let file: IPersistFile = shell.cast()?;
    let link = terminated(link.as_os_str());
    // SAFETY: the UTF-16 path is NUL-terminated and remains allocated during Load.
    // The link is loaded read-only and we never call Resolve or execute the target.
    unsafe { file.Load(PCWSTR(link.as_ptr()), STGM_READ) }?;
    let mut buffer = vec![0u16; MAX_WIDE];
    // SAFETY: each call receives an allocated output slice and its length. The
    // optional find-data pointer is null and the icon index is a writable i32.
    unsafe { shell.GetPath(&mut buffer, null_mut(), SLGP_RAWPATH.0 as u32) }?;
    ensure!(expanded_matches(&buffer, target)?, "Wrong shortcut target");
    buffer.fill(0);
    // SAFETY: the initialized interface is thread-local and the output slice is writable.
    unsafe { shell.GetArguments(&mut buffer) }?;
    ensure!(text(&buffer)?.is_empty(), "Unexpected shortcut arguments");
    if let Some((icon, folder)) = icon {
        buffer.fill(0);
        let mut index = -1;
        // SAFETY: the output buffer and index are uniquely borrowed and live for the call.
        unsafe { shell.GetIconLocation(&mut buffer, &mut index) }?;
        ensure!(
            index == 0 && expanded_matches(&buffer, icon)?,
            "Wrong shortcut icon"
        );
        buffer.fill(0);
        // SAFETY: the initialized interface is thread-local and the output slice is writable.
        unsafe { shell.GetWorkingDirectory(&mut buffer) }?;
        ensure!(
            path_matches(text(&buffer)?, folder),
            "Wrong shortcut working folder"
        );
    }
    Ok(())
}

pub(super) fn check_link(link: &Path, target: &Path, icon: Option<(&Path, &Path)>) -> Result<()> {
    let link = link.to_owned();
    let target = target.to_owned();
    let icon = icon.map(|(icon, folder)| (icon.to_owned(), folder.to_owned()));
    // Bound a local COM query independently of the hosted job's overall timeout.
    let (sender, receiver) = mpsc::sync_channel(1);
    thread::Builder::new().spawn(move || {
        let result = read_link(
            &link,
            &target,
            icon.as_ref()
                .map(|(icon, folder)| (icon.as_path(), folder.as_path())),
        )
        .with_context(|| format!("Check shortcut {}", link.display()));
        let _ = sender.send(result);
    })?;
    receiver
        .recv_timeout(Duration::from_secs(20))
        .context("Shortcut inspection did not complete")?
}
