//! Inert installer lifecycle fixtures for disposable Windows environments.

use std::collections::BTreeMap;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use anyhow::{Result, ensure};
use first_run_kit::{Output, build_environment};

use crate::build::{DESKTOP_HELPERS, build_launcher, path_argument};
use crate::notices::iscc;
use crate::windows_runner::{
    InstallerPaths, Profile, Real, Runner, SILENT, UNINSTALLER, checked, exists,
};
use crate::{FIRST_RUN, GUIDE, LAUNCHER, Role, SETUP_INPUTS, TOOLS, WINDOW, payload_script};

#[cfg(test)]
mod tests;

const LEGACY: &str = "installer-lifecycle-legacy.iss";
const PROBE_SOURCE: &str = "installer-lifecycle-ui.cpp";
const PROBE: &str = "probe.exe";
const MARKER: &str = "unmanaged.txt";
const KEEP: &[u8] = b"keep";
const TIMEOUT: Duration = Duration::from_secs(60);

type Payload = BTreeMap<&'static str, Vec<u8>>;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Version {
    Old,
    New,
}

impl Version {
    fn tag(self) -> &'static str {
        match self {
            Self::Old => "v0.0.1",
            Self::New => "hardware-preview-0123456789ab",
        }
    }
}

struct Fixture {
    installer: PathBuf,
    payload: Payload,
}

fn build_probe(
    source: &Path,
    work: &Path,
    compilers: Option<[&Path; 2]>,
    runner: &mut impl Runner,
) -> Result<()> {
    for name in ["icon.ico", "uninstall.cpp", "uninstall.rc", PROBE_SOURCE] {
        fs::copy(source.join(name), work.join(name))?;
    }
    let environment = build_environment(env::vars_os().collect(), false);
    build_launcher(work, &environment, &mut |command, output| {
        ensure!(
            output == Output::Inherit,
            "Unexpected fixture compiler output mode"
        );
        if let Some([cl, rc]) = compilers {
            let program = match command.get_program().to_str() {
                Some("cl.exe") => cl,
                Some("rc.exe") => rc,
                _ => anyhow::bail!("Unexpected fixture compiler"),
            };
            checked(
                runner,
                Command::new(program)
                    .current_dir(work)
                    .env_clear()
                    .envs(&environment)
                    .args(command.get_args()),
                TIMEOUT,
            )?;
        } else {
            checked(runner, command, TIMEOUT)?;
        }
        Ok(Vec::new())
    })?;
    checked(
        runner,
        Command::new(compilers.map_or_else(|| Path::new("cl.exe"), |[cl, _]| cl))
            .current_dir(work)
            .env_clear()
            .envs(environment)
            .args([
                "/nologo",
                "/std:c++17",
                "/utf-8",
                "/EHsc",
                "/O2",
                "/MT",
                "/W4",
                "/WX",
                "/DUNICODE",
                "/D_UNICODE",
                "/D_WIN32_WINNT=0x0A00",
                "/Feprobe.exe",
                PROBE_SOURCE,
                "/link",
                "/MACHINE:X64",
                "user32.lib",
            ]),
        TIMEOUT,
    )
}

fn payload(source: &Path, work: &Path, role: Role, version: Version) -> Result<Payload> {
    let label = role.label();
    let mut files = BTreeMap::from([
        (
            FIRST_RUN,
            format!("fixture {label} {}", version.tag()).into_bytes(),
        ),
        (GUIDE, fs::read(source.join(GUIDE))?),
    ]);
    if version == Version::New {
        files.insert(WINDOW, b"inert icon target".to_vec());
        for name in DESKTOP_HELPERS {
            if role.programs().any(|program| program == name) {
                files.insert(name, format!("inert {label} {name}").into_bytes());
            }
        }
        files.insert(LAUNCHER, fs::read(work.join("uninstall.exe"))?);
    }
    Ok(files)
}

struct SetupSources<'a> {
    source: &'a Path,
    work: &'a Path,
    compiler: &'a Path,
}

fn compile_setup(
    sources: &SetupSources<'_>,
    role: Role,
    version: Version,
    runner: &mut impl Runner,
) -> Result<Fixture> {
    let SetupSources {
        source,
        work,
        compiler,
    } = *sources;
    let label = role.label();
    let tag = version.tag();
    let folder = work.join(label).join(tag);
    fs::create_dir_all(&folder)?;
    for name in SETUP_INPUTS {
        fs::copy(source.join(name), folder.join(name))?;
    }
    let (script, filename) = match version {
        Version::Old => {
            fs::copy(source.join(LEGACY), folder.join(LEGACY))?;
            (LEGACY, format!("Stream-IO-{label}-{tag}-windows-x64.exe"))
        }
        Version::New => ("installer.iss", role.installer().to_owned()),
    };
    let payload = payload(source, work, role, version)?;
    for (name, data) in &payload {
        fs::write(folder.join(name), data)?;
    }
    fs::write(
        folder.join("payload.iss"),
        payload_script(payload.keys().copied()),
    )?;
    checked(
        runner,
        Command::new(compiler)
            .current_dir(&folder)
            .args([format!("/DKitRole={label}"), format!("/DKitTag={tag}")])
            .arg(path_argument("/O", &folder))
            .arg(script),
        TIMEOUT,
    )?;
    Ok(Fixture {
        installer: folder.join(filename),
        payload,
    })
}

struct Installation {
    profile: Profile,
    old: Fixture,
    new: Fixture,
}

impl Installation {
    fn new(
        source: &Path,
        work: &Path,
        profile: Profile,
        compiler: &Path,
        runner: &mut impl Runner,
    ) -> Result<Self> {
        let sources = SetupSources {
            source,
            work,
            compiler,
        };
        let old = compile_setup(&sources, profile.role, Version::Old, runner)?;
        let new = compile_setup(&sources, profile.role, Version::New, runner)?;
        Ok(Self { profile, old, new })
    }

    fn fixture(&self, version: Version) -> &Fixture {
        match version {
            Version::Old => &self.old,
            Version::New => &self.new,
        }
    }

    fn verify(&self, version: Version, runner: &mut impl Runner) -> Result<()> {
        let profile = &self.profile;
        let label = profile.role.label();
        ensure!(profile.registered(runner)?, "Missing {label} registration");
        profile.check_registered_uninstaller(runner)?;
        let tag = version.tag();
        ensure!(
            runner.registry_value(profile, "DisplayVersion")? == tag,
            "Wrong {label} version"
        );
        let (app_link, removal, target) = match version {
            Version::Old => (
                "First Run.lnk".to_owned(),
                format!("Uninstall Stream IO {label}.lnk"),
                profile.app.join(UNINSTALLER),
            ),
            Version::New => {
                let expected_name = format!("Stream-IO {label} {tag} (unsigned hardware preview)");
                ensure!(
                    runner.registry_value(profile, "DisplayName")? == expected_name.as_str()
                        && runner.registry_value(profile, "DisplayIcon")?
                            == profile.launcher().as_os_str(),
                    "Wrong {label} display name or icon in Windows Apps"
                );
                (
                    format!("Stream-IO {label}.lnk"),
                    "Stream-IO Uninstaller.lnk".to_owned(),
                    profile.launcher(),
                )
            }
        };
        let files = &self.fixture(version).payload;
        profile.check_entries(
            files.keys().copied().chain([MARKER]),
            &[&app_link, "Start Here.lnk", &removal],
        )?;
        for (name, data) in files {
            ensure!(
                fs::read(profile.app.join(name))? == *data,
                "Wrong installed {name}"
            );
        }
        ensure!(
            fs::read(profile.app.join(MARKER))? == KEEP,
            "Changed unmanaged file"
        );
        runner.check_link(&profile.menu.join(removal), &target, None)?;
        let icon = profile.app.join(WINDOW);
        runner.check_link(
            &profile.menu.join(app_link),
            &profile.app.join(FIRST_RUN),
            (version == Version::New).then_some((icon.as_path(), profile.app.as_path())),
        )
    }

    fn cancel(&self, probe: &Path, runner: &mut impl Runner) -> Result<()> {
        println!("{} cancel", self.profile.role.label());
        checked(
            runner,
            Command::new(probe)
                .arg("cancel")
                .arg(self.profile.role.label())
                .arg(&self.new.installer),
            TIMEOUT,
        )?;
        self.profile.clean(runner)
    }

    fn install(&self, version: Version, runner: &mut impl Runner) -> Result<()> {
        println!("{} install {}", self.profile.role.label(), version.tag());
        checked(
            runner,
            Command::new(&self.fixture(version).installer)
                .arg("/SP-")
                .args(SILENT),
            TIMEOUT,
        )?;
        if version == Version::Old {
            fs::write(self.profile.app.join(MARKER), KEEP)?;
        }
        self.verify(version, runner)
    }

    fn remove(&self, probe: &Path, runner: &mut impl Runner) -> Result<()> {
        let label = self.profile.role.label();
        println!("{label} decline");
        checked(
            runner,
            Command::new(probe)
                .args(["decline", label])
                .arg(self.profile.launcher()),
            TIMEOUT,
        )?;
        self.verify(Version::New, runner)?;
        self.profile.uninstall(runner, MARKER, TIMEOUT)?;
        println!("{label} removal OK");
        Ok(())
    }
}

fn prepare_pairing_data(data: &Path) -> Result<PathBuf> {
    let pair = data.join("Pair");
    let marker = pair.join("synthetic.txt");
    fs::create_dir(data)?;
    fs::create_dir(&pair)?;
    fs::write(&marker, KEEP)?;
    Ok(marker)
}

fn upgrade_and_remove(
    host: &Installation,
    laptop: &Installation,
    probe: &Path,
    runner: &mut impl Runner,
) -> Result<()> {
    host.install(Version::New, runner)?;
    laptop.verify(Version::Old, runner)?;
    laptop.install(Version::New, runner)?;
    host.remove(probe, runner)?;
    laptop.verify(Version::New, runner)?;
    laptop.remove(probe, runner)?;
    Ok(())
}

fn exercise(
    host: &Installation,
    laptop: &Installation,
    probe: &Path,
    data: &Path,
    runner: &mut impl Runner,
) -> Result<()> {
    for item in [host, laptop] {
        item.profile.clean(runner)?;
    }
    let marker = prepare_pairing_data(data)?;
    for item in [host, laptop] {
        item.cancel(probe, runner)?;
        item.install(Version::Old, runner)?;
    }
    upgrade_and_remove(host, laptop, probe, runner)?;
    ensure!(fs::read(&marker)? == KEEP, "Pairing data changed");
    fs::remove_file(marker)?;
    fs::remove_dir(data.join("Pair"))?;
    fs::remove_dir(data)?;
    Ok(())
}

fn clean_profile(paths: &InstallerPaths, data: &Path, runner: &mut impl Runner) -> Result<()> {
    ensure!(!exists(data)?, "Expected no existing user data");
    for role in Role::ALL {
        paths.profile(role).clean(runner)?;
    }
    Ok(())
}

fn run_fixture(
    root: &Path,
    paths: InstallerPaths,
    compiler: &Path,
    native_compilers: Option<[&Path; 2]>,
) -> Result<()> {
    let data = paths.local.join("StreamIO");
    let mut runner = Real;
    clean_profile(&paths, &data, &mut runner)?;
    let source = root.join(TOOLS);
    let work = tempfile::tempdir_in(&paths.temp)?;
    build_probe(&source, work.path(), native_compilers, &mut runner)?;
    let host = Installation::new(
        &source,
        work.path(),
        paths.profile(Role::Host),
        compiler,
        &mut runner,
    )?;
    let laptop = Installation::new(
        &source,
        work.path(),
        paths.profile(Role::Laptop),
        compiler,
        &mut runner,
    )?;
    exercise(&host, &laptop, &work.path().join(PROBE), &data, &mut runner)?;
    work.close()?;
    println!(
        "Both roles cancelled, upgraded, declined removal and uninstalled. User files preserved."
    );
    Ok(())
}

pub fn run(root: &Path) -> Result<()> {
    let hosted = InstallerPaths::hosted(None)?;
    run_fixture(root, hosted, &iscc()?, None)
}

pub fn run_isolated_vm(_root: &Path, _scratch: &Path) -> Result<()> {
    #[cfg(all(windows, target_arch = "x86_64"))]
    {
        use crate::windows_runner::isolated;
        let paths = isolated::paths(_scratch)?;
        let [cl, rc, iscc] = isolated::compilers()?;
        run_fixture(_root, paths, &iscc, Some([&cl, &rc]))
    }
    #[cfg(not(all(windows, target_arch = "x86_64")))]
    anyhow::bail!("Use --isolated-vm from a disposable x64 Windows VM")
}
