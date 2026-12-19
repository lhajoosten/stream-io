//! Windows installer environments and hosted release smoke checks.

use std::collections::{BTreeMap, BTreeSet};
use std::env;
use std::ffi::{OsStr, OsString};
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::thread;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail, ensure};
use windows_packages::{digest, git};

use crate::{Hashes, INVENTORY, LAUNCHER, Role, build::entries, inventory, release, verify_pins};

#[cfg(windows)]
mod native;
#[cfg(test)]
mod tests;

pub(crate) const SILENT: [&str; 3] = ["/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART"];
pub(crate) const UNINSTALLER: &str = "unins000.exe";
const UNINSTALL_LOG: &str = "unins000.dat";
const SMOKE_MARKER: &str = "synthetic-unmanaged-file.txt";
const UNMANAGED: &[u8] = b"keep";

pub(crate) struct InstallerPaths {
    pub temp: PathBuf,
    pub local: PathBuf,
    roaming: PathBuf,
}

impl InstallerPaths {
    pub fn hosted(smoke_folder: Option<&Path>) -> Result<Self> {
        Self::checked(cfg!(target_os = "windows"), smoke_folder, |name| {
            env::var_os(name)
        })
    }

    fn checked(
        windows: bool,
        smoke_folder: Option<&Path>,
        value: impl Fn(&str) -> Option<OsString>,
    ) -> Result<Self> {
        let matches = |name, expected: &str| value(name).as_deref() == Some(OsStr::new(expected));
        ensure!(
            windows
                && matches("RUNNER_ENVIRONMENT", "github-hosted")
                && matches("RUNNER_OS", "Windows")
                && (smoke_folder.is_some() || matches("GITHUB_ACTIONS", "true")),
            "Use the disposable GitHub-hosted Windows installer job"
        );
        let path = |name| -> Result<PathBuf> {
            let path = PathBuf::from(value(name).with_context(|| format!("Missing {name}"))?);
            ensure!(path.is_absolute(), "Expected an absolute {name}");
            Ok(path)
        };
        let temp = path("RUNNER_TEMP")?;
        if let Some(folder) = smoke_folder {
            let expected = temp.join("windows-hardware");
            #[cfg(windows)]
            let allowed = native::same_folder(folder, &expected);
            #[cfg(not(windows))]
            let allowed = folder == expected;
            ensure!(allowed, "Unexpected hosted installer folder");
        }
        Ok(Self {
            temp,
            local: path("LOCALAPPDATA")?,
            roaming: path("APPDATA")?,
        })
    }

    pub fn profile(&self, role: Role) -> Profile {
        let name = format!("Stream IO {}", role.label());
        Profile {
            role,
            app: self.local.join("Programs").join(&name),
            menu: self
                .roaming
                .join("Microsoft/Windows/Start Menu/Programs")
                .join(name),
        }
    }
}

#[cfg(all(windows, target_arch = "x86_64"))]
pub(crate) mod isolated {
    use std::os::windows::ffi::{OsStrExt, OsStringExt};
    use std::os::windows::fs::MetadataExt;
    use std::path::{Component, Prefix};

    use windows::Win32::Storage::FileSystem::{FILE_ATTRIBUTE_REPARSE_POINT, GetDriveTypeW};
    use windows::Win32::System::Com::CoTaskMemFree;
    use windows::Win32::UI::Shell::{
        FOLDERID_LocalAppData, FOLDERID_Profile, FOLDERID_ProgramFiles, FOLDERID_ProgramFilesX86,
        FOLDERID_Programs, FOLDERID_RoamingAppData, IsUserAnAdmin, KF_FLAG_DEFAULT,
        SHGetKnownFolderPath,
    };
    use windows::core::{GUID, PCWSTR};

    use super::*;

    const DRIVE_FIXED: u32 = 3;

    fn known_folder(id: &GUID) -> Result<PathBuf> {
        // SAFETY: id is a live known-folder GUID. A null token queries the current user.
        let path = unsafe { SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None) }?;
        ensure!(!path.is_null(), "Missing Windows known folder path");
        // SAFETY: on success the API supplies an owned, NUL-terminated UTF-16
        // allocation. Copy its contents before releasing it with CoTaskMemFree.
        let value = unsafe { OsString::from_wide(path.as_wide()) };
        // SAFETY: this is the original allocation returned by SHGetKnownFolderPath.
        unsafe { CoTaskMemFree(Some(path.0.cast())) };
        Ok(value.into())
    }

    fn plain_path(path: &Path) -> Result<fs::Metadata> {
        let metadata = fs::symlink_metadata(path)
            .with_context(|| format!("Inspect local path {}", path.display()))?;
        ensure!(
            metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 == 0,
            "Reparse point in local path {}",
            path.display()
        );
        Ok(metadata)
    }

    fn direct_local_path(path: &Path) -> Result<fs::Metadata> {
        let mut components = path.components();
        let Some(Component::Prefix(prefix)) = components.next() else {
            bail!("Expected an absolute drive-letter path: {}", path.display());
        };
        let Prefix::Disk(drive) = prefix.kind() else {
            bail!("Expected a local drive-letter path: {}", path.display());
        };
        ensure!(
            components.next() == Some(Component::RootDir)
                && components.all(|part| matches!(part, Component::Normal(_))),
            "Expected a direct absolute path: {}",
            path.display()
        );
        let root = [u16::from(drive), b':' as u16, b'\\' as u16, 0];
        // SAFETY: root is a NUL-terminated drive root, live until the call returns.
        ensure!(
            unsafe { GetDriveTypeW(PCWSTR(root.as_ptr())) } == DRIVE_FIXED,
            "Expected a fixed drive: {}",
            path.display()
        );
        let parents: Vec<_> = path
            .ancestors()
            .skip(1)
            .take_while(|parent| parent.is_absolute())
            .collect();
        for parent in parents.into_iter().rev() {
            ensure!(plain_path(parent)?.is_dir(), "Expected a directory");
        }
        let metadata = plain_path(path)?;
        let canonical = fs::canonicalize(path)?;
        let wide: Vec<_> = canonical.as_os_str().encode_wide().collect();
        let prefix: Vec<_> = OsStr::new(r"\\?\").encode_wide().collect();
        let direct = wide.strip_prefix(prefix.as_slice()).unwrap_or(&wide);
        ensure!(
            native::same_folder(path, Path::new(&OsString::from_wide(direct))),
            "Expected an unaliased local path: {}",
            path.display()
        );
        Ok(metadata)
    }

    pub fn paths(scratch: &Path) -> Result<InstallerPaths> {
        // SAFETY: IsUserAnAdmin inspects the current effective token and takes no inputs.
        ensure!(
            !unsafe { IsUserAnAdmin() }.as_bool(),
            "Run the local lifecycle proof from an unelevated disposable user"
        );
        empty_scratch(scratch, |path| Ok(direct_local_path(path)?.is_dir()))?;
        let profile = known_folder(&FOLDERID_Profile)?;
        let local = known_folder(&FOLDERID_LocalAppData)?;
        let roaming = known_folder(&FOLDERID_RoamingAppData)?;
        let programs = known_folder(&FOLDERID_Programs)?;
        let paths = isolated_profile(
            scratch,
            ProfileFolders {
                profile: &profile,
                local: &local,
                roaming: &roaming,
                programs: &programs,
            },
            |name| env::var_os(name),
            native::same_folder,
        )?;
        for path in [&profile, &local, &roaming, &programs] {
            ensure!(
                direct_local_path(path)?.is_dir(),
                "Expected a Windows profile directory"
            );
        }
        let install_parent = local.join("Programs");
        if exists(&install_parent)? {
            ensure!(
                direct_local_path(&install_parent)?.is_dir(),
                "Expected a local installer program directory"
            );
        }
        for role in Role::ALL {
            let profile = paths.profile(role);
            for hive in [Hive::User, Hive::Machine] {
                ensure!(
                    !native::registry_exists_32(&profile, hive)?,
                    "Unexpected 32-bit {} uninstall registration",
                    role.label()
                );
            }
        }
        Ok(paths)
    }

    pub fn compilers() -> Result<[PathBuf; 3]> {
        let program_files_x86 = known_folder(&FOLDERID_ProgramFilesX86)?;
        let program_files = known_folder(&FOLDERID_ProgramFiles)?;
        let from_prompt = |key| -> Result<PathBuf> {
            Ok(PathBuf::from(env::var_os(key).with_context(|| {
                format!("Use an x64 Visual Studio developer prompt with {key}")
            })?))
        };
        let cl = from_prompt("VCToolsInstallDir")?.join("bin/Hostx64/x64/cl.exe");
        let rc = from_prompt("WindowsSdkVerBinPath")?.join("x64/rc.exe");
        let iscc = program_files_x86.join("Inno Setup 6/ISCC.exe");
        for executable in [&cl, &rc, &iscc] {
            ensure!(
                executable.ancestors().skip(1).any(|parent| {
                    native::same_folder(parent, &program_files)
                        || native::same_folder(parent, &program_files_x86)
                }) && direct_local_path(executable)?.is_file(),
                "Expected an installed compiler in Program Files: {}",
                executable.display()
            );
        }
        Ok([cl, rc, iscc])
    }
}

#[cfg(any(all(windows, target_arch = "x86_64"), test))]
fn empty_scratch(scratch: &Path, is_local_dir: impl FnOnce(&Path) -> Result<bool>) -> Result<()> {
    ensure!(
        scratch.is_absolute()
            && scratch.file_name().is_some()
            && is_local_dir(scratch)?
            && fs::read_dir(scratch)?.next().is_none(),
        "Use an existing empty directory on the VM's local fixed drive"
    );
    Ok(())
}

#[cfg(any(all(windows, target_arch = "x86_64"), test))]
struct ProfileFolders<'a> {
    profile: &'a Path,
    local: &'a Path,
    roaming: &'a Path,
    programs: &'a Path,
}

#[cfg(any(all(windows, target_arch = "x86_64"), test))]
fn isolated_profile(
    scratch: &Path,
    folders: ProfileFolders<'_>,
    value: impl Fn(&str) -> Option<OsString>,
    same_path: impl Fn(&Path, &Path) -> bool,
) -> Result<InstallerPaths> {
    let ProfileFolders {
        profile,
        local,
        roaming,
        programs,
    } = folders;
    for (name, path) in [
        ("USERPROFILE", profile),
        ("LOCALAPPDATA", local),
        ("APPDATA", roaming),
    ] {
        let supplied = PathBuf::from(value(name).with_context(|| format!("Missing {name}"))?);
        ensure!(same_path(&supplied, path), "Unexpected {name} override");
    }
    ensure!(
        same_path(local, &profile.join("AppData/Local"))
            && same_path(roaming, &profile.join("AppData/Roaming"))
            && same_path(
                programs,
                &roaming.join("Microsoft/Windows/Start Menu/Programs")
            ),
        "Expected unredirected profile folders for the current disposable Windows user"
    );
    Ok(InstallerPaths {
        temp: scratch.to_owned(),
        local: local.to_owned(),
        roaming: roaming.to_owned(),
    })
}

pub(crate) struct Profile {
    pub role: Role,
    pub app: PathBuf,
    pub menu: PathBuf,
}

impl Profile {
    #[cfg(windows)]
    fn registry_key(&self) -> String {
        format!(
            r"Software\Microsoft\Windows\CurrentVersion\Uninstall\StreamIOHardware{}_is1",
            self.role.label()
        )
    }

    pub fn launcher(&self) -> PathBuf {
        self.app.join(LAUNCHER)
    }

    pub fn registered(&self, runner: &mut impl Runner) -> Result<bool> {
        ensure!(
            !runner.registry_exists(self, Hive::Machine)?,
            "Unexpected machine-wide {} registration",
            self.role.label()
        );
        runner.registry_exists(self, Hive::User)
    }

    pub fn clean(&self, runner: &mut impl Runner) -> Result<()> {
        ensure!(
            !exists(&self.app)? && !exists(&self.menu)? && !self.registered(runner)?,
            "Expected a clean {} profile",
            self.role.label()
        );
        Ok(())
    }

    pub fn check_registered_uninstaller(&self, runner: &mut impl Runner) -> Result<()> {
        let mut expected = OsString::from("\"");
        expected.push(self.app.join(UNINSTALLER));
        expected.push("\"");
        ensure!(
            runner.registry_value(self, "UninstallString")? == expected,
            "Unexpected registered {} uninstaller",
            self.role.label()
        );
        Ok(())
    }

    pub fn check_entries(
        &self,
        files: impl IntoIterator<Item = impl Into<String>>,
        links: &[&str],
    ) -> Result<()> {
        let installed: BTreeSet<_> = files
            .into_iter()
            .map(Into::into)
            .chain([UNINSTALLER, UNINSTALL_LOG].map(String::from))
            .collect();
        ensure!(
            entries(&self.app)? == installed,
            "Unexpected {} installed files",
            self.role.label()
        );
        ensure!(
            entries(&self.menu)? == links.iter().map(|name| (*name).to_owned()).collect(),
            "Unexpected {} shortcuts",
            self.role.label()
        );
        Ok(())
    }

    pub fn uninstall(&self, runner: &mut impl Runner, marker: &str, wait: Duration) -> Result<()> {
        checked(
            runner,
            Command::new(self.launcher()).args(SILENT),
            Duration::from_secs(15),
        )?;
        // Inno removes the managed entries after the launcher itself exits.
        let deadline = Instant::now() + wait;
        let expected = BTreeSet::from([marker.to_owned()]);
        loop {
            if !exists(&self.menu)?
                && entries(&self.app)? == expected
                && !self.registered(runner)?
            {
                break;
            }
            ensure!(
                Instant::now() < deadline,
                "{} removal timed out",
                self.role.label()
            );
            thread::sleep(Duration::from_millis(250));
        }
        let marker = self.app.join(marker);
        ensure!(fs::read(&marker)? == UNMANAGED, "Unmanaged data changed");
        fs::remove_file(marker)?;
        fs::remove_dir(&self.app)?;
        self.clean(runner)
    }
}

#[derive(Clone, Copy)]
pub(crate) enum Hive {
    User,
    Machine,
}

pub(crate) trait Runner {
    fn run(&mut self, command: &mut Command, timeout: Duration) -> Result<i32>;
    fn registry_exists(&mut self, profile: &Profile, hive: Hive) -> Result<bool>;
    fn registry_value(&mut self, profile: &Profile, name: &str) -> Result<OsString>;
    fn check_link(
        &mut self,
        link: &Path,
        target: &Path,
        icon: Option<(&Path, &Path)>,
    ) -> Result<()>;
}

pub(crate) fn checked(
    runner: &mut impl Runner,
    command: &mut Command,
    timeout: Duration,
) -> Result<()> {
    let status = runner.run(command, timeout)?;
    ensure!(
        status == 0,
        "{:?} failed with status {status}",
        command.get_program()
    );
    Ok(())
}

pub(crate) fn exists(path: &Path) -> Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(_) => Ok(true),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error).with_context(|| format!("Could not inspect {}", path.display())),
    }
}

pub(crate) struct Real;

impl Runner for Real {
    fn run(&mut self, command: &mut Command, timeout: Duration) -> Result<i32> {
        let program = command.get_program().to_owned();
        let mut child = command
            .spawn()
            .with_context(|| format!("Could not start {program:?}"))?;
        let deadline = Instant::now() + timeout;
        loop {
            match child.try_wait() {
                Ok(Some(status)) => {
                    return status
                        .code()
                        .with_context(|| format!("{program:?} had no exit code"));
                }
                Ok(None) if Instant::now() < deadline => thread::sleep(Duration::from_millis(50)),
                result => {
                    // The explicit UI probe owns a kill-on-close job for its installer tree.
                    let _ = child.kill();
                    let _ = child.wait();
                    result.with_context(|| format!("Could not wait for {program:?}"))?;
                    bail!("{program:?} timed out after {timeout:?}");
                }
            }
        }
    }

    fn registry_exists(&mut self, _profile: &Profile, _hive: Hive) -> Result<bool> {
        #[cfg(windows)]
        return native::registry_exists(_profile, _hive);
        #[cfg(not(windows))]
        bail!("Expected Windows registry");
    }

    fn registry_value(&mut self, _profile: &Profile, _name: &str) -> Result<OsString> {
        #[cfg(windows)]
        return native::registry_value(_profile, _name);
        #[cfg(not(windows))]
        bail!("Expected Windows registry");
    }

    fn check_link(
        &mut self,
        _link: &Path,
        _target: &Path,
        _icon: Option<(&Path, &Path)>,
    ) -> Result<()> {
        #[cfg(windows)]
        return native::check_link(_link, _target, _icon);
        #[cfg(not(windows))]
        bail!("Expected Windows shortcuts");
    }
}

pub fn smoke(root: &Path, folder: &Path, tag: &str) -> Result<()> {
    let hosted = InstallerPaths::hosted(Some(folder))?;
    let revision = String::from_utf8(git(root, &["rev-parse", "HEAD"])?)?;
    let revision = revision.trim();
    ensure!(revision == env::var("SOURCE_SHA")?, "Wrong source checkout");
    let manifest = release::verify(folder, tag, revision)?
        .into_iter()
        .find_map(|(name, bytes)| (name == INVENTORY).then_some(bytes))
        .context("Missing verified inventory")?;
    check_installers(
        &InstallerCheck {
            hosted: &hosted,
            folder,
            tag,
            revision,
            manifest: &manifest,
        },
        &mut Real,
    )
}

struct InstallerCheck<'a> {
    hosted: &'a InstallerPaths,
    folder: &'a Path,
    tag: &'a str,
    revision: &'a str,
    manifest: &'a [u8],
}

fn check_installed_role(
    check: &InstallerCheck<'_>,
    role: Role,
    runner: &mut impl Runner,
) -> Result<Hashes> {
    let InstallerCheck {
        hosted,
        folder,
        manifest,
        ..
    } = *check;
    let profile = hosted.profile(role);
    profile.clean(runner)?;
    let installer = folder.join(crate::SETUP);
    checked(
        runner,
        Command::new(installer).arg(format!("/silent-{}", role.id())),
        Duration::from_secs(180),
    )?;
    ensure!(
        profile.registered(runner)?,
        "Expected a per-user uninstall entry"
    );
    profile.check_registered_uninstaller(runner)?;
    let app_link = format!("Stream-IO {}.lnk", role.label());
    let files = role.payload();
    profile.check_entries(
        files.iter().copied().chain([INVENTORY]),
        &[&app_link, "Start Here.lnk", "Stream-IO Uninstaller.lnk"],
    )?;
    ensure!(
        fs::read(profile.app.join(INVENTORY))? == manifest,
        "Wrong installed inventory"
    );
    let installed = files
        .into_iter()
        .map(|name| Ok((name.to_owned(), digest(&fs::read(profile.app.join(name))?))))
        .collect::<Result<Hashes>>()?;
    verify_pins(&profile.app, role, &installed)?;
    let expected = format!("{}  {}/{LAUNCHER}", installed[LAUNCHER], role.id());
    ensure!(
        manifest
            .split(|byte| *byte == b'\n')
            .any(|line| line == expected.as_bytes()),
        "Wrong installed removal launcher"
    );
    let invalid = runner.run(
        Command::new(profile.launcher()).arg("/SILENT"),
        Duration::from_secs(15),
    )?;
    ensure!(invalid == 2, "Launcher accepted arbitrary arguments");
    let log = profile.app.join(UNINSTALL_LOG);
    let backup = profile.app.join("test-uninstall-log.dat");
    fs::rename(&log, &backup)?;
    let missing = runner.run(
        Command::new(profile.launcher()).args(SILENT),
        Duration::from_secs(15),
    );
    fs::rename(backup, log).context("Could not restore the uninstall log")?;
    ensure!(missing? == 1, "Launcher accepted a missing uninstall log");
    fs::write(profile.app.join(SMOKE_MARKER), UNMANAGED)?;
    profile.uninstall(runner, SMOKE_MARKER, Duration::from_secs(180))?;
    println!(
        "Checked {} per-user install, shortcuts, file list and removal",
        role.id()
    );
    Ok(installed)
}

fn check_installers(check: &InstallerCheck<'_>, runner: &mut impl Runner) -> Result<()> {
    let InstallerCheck {
        hosted,
        tag,
        revision,
        manifest,
        ..
    } = *check;
    // Check both roles before mutating either one.
    for role in Role::ALL {
        hosted.profile(role).clean(runner)?;
    }
    let mut hashes = BTreeMap::new();
    for role in Role::ALL {
        hashes.insert(role, check_installed_role(check, role, runner)?);
    }
    ensure!(
        inventory(revision, tag, &hashes)? == manifest,
        "Installed file digest mismatch"
    );
    println!("Both installed payloads match {INVENTORY}");
    Ok(())
}
