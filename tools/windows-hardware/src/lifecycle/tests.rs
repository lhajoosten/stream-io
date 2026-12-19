use std::ffi::OsString;

use super::*;
use crate::windows_runner::Hive;

mod theme;

struct Fake<'a> {
    hosted: &'a InstallerPaths,
    versions: BTreeMap<Role, Version>,
    actions: Vec<String>,
    machine_registration: Option<Role>,
}

impl Fake<'_> {
    fn role_for(&self, label: &str) -> Role {
        Role::ALL
            .into_iter()
            .find(|role| role.label() == label)
            .unwrap()
    }

    fn stage_shortcuts(&self, role: Role, version: Version) -> Result<()> {
        let profile = self.hosted.profile(role);
        let label = role.label();
        let (app, remove) = match version {
            Version::Old => (
                "First Run.lnk".to_owned(),
                format!("Uninstall Stream IO {label}.lnk"),
            ),
            Version::New => {
                fs::remove_file(profile.menu.join("First Run.lnk"))?;
                fs::remove_file(
                    profile
                        .menu
                        .join(format!("Uninstall Stream IO {label}.lnk")),
                )?;
                (
                    format!("Stream-IO {label}.lnk"),
                    "Stream-IO Uninstaller.lnk".to_owned(),
                )
            }
        };
        for name in [&app, &remove, "Start Here.lnk"] {
            fs::write(profile.menu.join(name), b"inert link")?;
        }
        Ok(())
    }

    fn check_compiler(command: &Command, timeout: Duration, args: &[&str]) -> Result<()> {
        assert_eq!(timeout, TIMEOUT);
        let folder = command.get_current_dir().unwrap();
        let label = folder
            .parent()
            .unwrap()
            .file_name()
            .unwrap()
            .to_str()
            .unwrap();
        let tag = folder.file_name().unwrap().to_str().unwrap();
        assert_eq!(args[0], format!("/DKitRole={label}"));
        assert_eq!(args[1], format!("/DKitTag={tag}"));
        assert_eq!(args[2], format!("/O{}", folder.display()));
        let selected = fs::read_to_string(folder.join(args[3]))?;
        assert!(
            selected
                .lines()
                .any(|line| line == "AppId=StreamIOHardware{#KitRole}")
        );
        Ok(())
    }

    fn probe(&mut self, timeout: Duration, args: &[&str]) {
        assert_eq!(timeout, TIMEOUT);
        let role = self.role_for(args[1]);
        if args[0] == "cancel" {
            assert_eq!(Path::new(args[2]).file_name().unwrap(), role.installer());
            assert!(!self.versions.contains_key(&role));
        } else {
            assert_eq!(args[0], "decline");
            assert_eq!(Path::new(args[2]), self.hosted.profile(role).launcher());
            assert!(self.versions[&role] == Version::New);
        }
        self.actions.push(format!("{} {}", args[1], args[0]));
    }

    fn remove_role(&mut self, role: Role, timeout: Duration, args: &[&str]) -> Result<()> {
        assert_eq!(timeout, Duration::from_secs(15));
        assert_eq!(args, SILENT);
        let profile = self.hosted.profile(role);
        for entry in fs::read_dir(&profile.app)? {
            let entry = entry?;
            if entry.file_name() != MARKER {
                fs::remove_file(entry.path())?;
            }
        }
        fs::remove_dir_all(&profile.menu)?;
        self.versions.remove(&role);
        self.actions.push(format!("{} remove", role.label()));
        Ok(())
    }

    fn stage_install(&mut self, role: Role, version: Version, staged: &Path) -> Result<()> {
        let profile = self.hosted.profile(role);
        fs::create_dir_all(&profile.app)?;
        fs::create_dir_all(&profile.menu)?;
        let script = fs::read_to_string(staged.join("payload.iss"))?;
        for entry in script.lines() {
            let name = entry.split('"').nth(1).unwrap();
            fs::copy(staged.join(name), profile.app.join(name))?;
        }
        fs::write(profile.app.join(UNINSTALLER), b"inert Inno")?;
        fs::write(profile.app.join("unins000.dat"), b"inert log")?;
        self.stage_shortcuts(role, version)?;
        let label = role.label();
        self.versions.insert(role, version);
        self.actions.push(format!("{label} {}", version.tag()));
        Ok(())
    }
}

impl Runner for Fake<'_> {
    fn run(&mut self, command: &mut Command, timeout: Duration) -> Result<i32> {
        let exe = Path::new(command.get_program());
        let args: Vec<_> = command
            .get_args()
            .map(|value| value.to_str().unwrap())
            .collect();
        if exe == Path::new("iscc-test") {
            Self::check_compiler(command, timeout, &args)?;
            return Ok(0);
        }
        if exe.file_name().unwrap() == PROBE {
            self.probe(timeout, &args);
            return Ok(0);
        }
        if let Some(role) = Role::ALL
            .into_iter()
            .find(|role| exe == self.hosted.profile(*role).launcher())
        {
            self.remove_role(role, timeout, &args)?;
            return Ok(0);
        }
        assert_eq!(timeout, TIMEOUT);
        assert_eq!(args[0], "/SP-");
        assert_eq!(args[1..], SILENT);
        let staged = exe.parent().unwrap();
        let version = match staged.file_name().unwrap().to_str().unwrap() {
            "v0.0.1" => Version::Old,
            "hardware-preview-0123456789ab" => Version::New,
            _ => panic!("Unexpected setup {exe:?}"),
        };
        let role = self.role_for(
            staged
                .parent()
                .unwrap()
                .file_name()
                .unwrap()
                .to_str()
                .unwrap(),
        );
        self.stage_install(role, version, staged)?;
        Ok(0)
    }

    fn registry_exists(&mut self, profile: &Profile, hive: Hive) -> Result<bool> {
        Ok(match hive {
            Hive::User => self.versions.contains_key(&profile.role),
            Hive::Machine => self.machine_registration == Some(profile.role),
        })
    }

    fn registry_value(&mut self, profile: &Profile, name: &str) -> Result<OsString> {
        let tag = self.versions[&profile.role].tag();
        let value = match name {
            "UninstallString" => format!("\"{}\"", profile.app.join(UNINSTALLER).display()).into(),
            "DisplayVersion" => tag.into(),
            "DisplayName" => format!(
                "Stream-IO {} {tag} (unsigned hardware preview)",
                profile.role.label()
            )
            .into(),
            "DisplayIcon" => profile.launcher().into_os_string(),
            _ => panic!("Unexpected key {name}"),
        };
        Ok(value)
    }

    fn check_link(
        &mut self,
        link: &Path,
        target: &Path,
        icon: Option<(&Path, &Path)>,
    ) -> Result<()> {
        assert!(link.is_file());
        let name = link.file_name().unwrap().to_str().unwrap();
        let role = Role::ALL
            .into_iter()
            .find(|role| link.parent() == Some(&self.hosted.profile(*role).menu))
            .unwrap();
        let profile = self.hosted.profile(role);
        let version = self.versions[&role];
        if name.starts_with("Uninstall ") || name == "Stream-IO Uninstaller.lnk" {
            let expected = if version == Version::New {
                LAUNCHER
            } else {
                UNINSTALLER
            };
            assert_eq!(target, profile.app.join(expected));
            assert!(icon.is_none());
        } else {
            assert_eq!(target, profile.app.join(FIRST_RUN));
            assert_eq!(
                icon,
                (version == Version::New)
                    .then_some((profile.app.join(WINDOW).as_path(), profile.app.as_path()))
            );
        }
        Ok(())
    }
}

fn assert_fixture(source: &Path, fixture: &Fixture, role: Role, version: Version) -> Result<()> {
    let folder = fixture.installer.parent().unwrap();
    let files = &fixture.payload;
    assert!(!files[FIRST_RUN].starts_with(b"MZ"));
    let entries = fs::read_to_string(folder.join("payload.iss"))?;
    for name in DESKTOP_HELPERS {
        let included = version == Version::New && role.programs().any(|program| program == name);
        assert_eq!(entries.contains(name), included, "{name}");
        if included {
            assert!(!files[name].starts_with(b"MZ"));
        }
    }
    if version == Version::New {
        assert_eq!(fixture.installer.file_name().unwrap(), role.installer());
        assert_eq!(
            fs::read(folder.join("installer.iss"))?,
            fs::read(source.join("installer.iss"))?
        );
        assert!(entries.contains(LAUNCHER));
        assert_eq!(files[LAUNCHER], b"fixture launcher");
        assert!(entries.contains(WINDOW));
        assert!(!files[WINDOW].starts_with(b"MZ"));
    } else {
        let legacy = fs::read_to_string(folder.join(LEGACY))?;
        assert!(legacy.contains(r#"Uninstall Stream IO {#KitRole}"; Filename: "{uninstallexe}""#));
        assert!(!entries.contains(LAUNCHER));
        assert!(!entries.contains(WINDOW));
    }
    Ok(())
}

#[test]
fn lifecycle_stages_inert_apps_and_preserves_role_and_profile_boundaries() -> Result<()> {
    let source = Path::new(env!("CARGO_MANIFEST_DIR"));
    let work = tempfile::tempdir()?;
    let hosted = InstallerPaths::test_profile(work.path());
    let mut runner = Fake {
        hosted: &hosted,
        versions: BTreeMap::new(),
        actions: Vec::new(),
        machine_registration: None,
    };
    fs::write(work.path().join("uninstall.exe"), b"fixture launcher")?;
    let compiler = Path::new("iscc-test");
    let host = Installation::new(
        source,
        work.path(),
        hosted.profile(Role::Host),
        compiler,
        &mut runner,
    )?;
    let laptop = Installation::new(
        source,
        work.path(),
        hosted.profile(Role::Laptop),
        compiler,
        &mut runner,
    )?;
    for item in [&host, &laptop] {
        for version in [Version::Old, Version::New] {
            assert_fixture(source, item.fixture(version), item.profile.role, version)?;
        }
    }
    fs::create_dir(&hosted.local)?;
    let pair_data = hosted.local.join("StreamIO");
    exercise(
        &host,
        &laptop,
        &work.path().join(PROBE),
        &pair_data,
        &mut runner,
    )?;
    assert_eq!(
        runner.actions,
        [
            "Host cancel",
            "Host v0.0.1",
            "Laptop cancel",
            "Laptop v0.0.1",
            "Host hardware-preview-0123456789ab",
            "Laptop hardware-preview-0123456789ab",
            "Host decline",
            "Host remove",
            "Laptop decline",
            "Laptop remove",
        ]
    );
    assert!(runner.versions.is_empty());
    assert!(!exists(&pair_data)?);
    Ok(())
}

#[test]
fn lifecycle_preflight_preserves_existing_data_paths_and_registrations() -> Result<()> {
    let root = tempfile::tempdir()?;
    let paths = InstallerPaths::test_profile(root.path());
    let data = paths.local.join("StreamIO");
    let mut runner = Fake {
        hosted: &paths,
        versions: BTreeMap::new(),
        actions: Vec::new(),
        machine_registration: None,
    };
    clean_profile(&paths, &data, &mut runner)?;
    for path in [
        data.clone(),
        paths.profile(Role::Host).app,
        paths.profile(Role::Laptop).menu,
    ] {
        fs::create_dir_all(&path)?;
        let user_file = path.join("existing.txt");
        fs::write(&user_file, b"keep")?;
        assert!(clean_profile(&paths, &data, &mut runner).is_err());
        assert_eq!(fs::read(&user_file)?, b"keep");
        fs::remove_file(user_file)?;
        fs::remove_dir(path)?;
    }
    runner.versions.insert(Role::Laptop, Version::Old);
    assert!(clean_profile(&paths, &data, &mut runner).is_err());
    assert_eq!(runner.versions.len(), 1);
    runner.versions.clear();
    runner.machine_registration = Some(Role::Host);
    assert!(clean_profile(&paths, &data, &mut runner).is_err());
    assert!(runner.actions.is_empty());
    Ok(())
}
