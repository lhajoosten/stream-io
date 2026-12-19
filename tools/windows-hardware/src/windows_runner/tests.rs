use first_run_kit::MOTION_PINS;

use super::*;
use crate::{FIRST_RUN, WINDOW, build::DESKTOP_HELPERS};

impl InstallerPaths {
    pub(crate) fn test_profile(root: &Path) -> Self {
        Self {
            temp: root.join("temp"),
            local: root.join("local"),
            roaming: root.join("roaming"),
        }
    }
}

#[test]
fn lifecycle_and_smoke_require_disposable_hosted_job_boundaries() -> Result<()> {
    let root = tempfile::tempdir()?;
    let folder = root.path().join("windows-hardware");
    let good = |name: &str| match name {
        "RUNNER_OS" => Some("Windows".into()),
        "RUNNER_ENVIRONMENT" => Some("github-hosted".into()),
        "GITHUB_ACTIONS" => Some("true".into()),
        _ => Some(root.path().as_os_str().to_owned()),
    };
    assert!(InstallerPaths::checked(true, None, good).is_ok());
    assert!(InstallerPaths::checked(true, Some(&folder), good).is_ok());
    #[cfg(windows)]
    assert!(
        InstallerPaths::checked(true, Some(&root.path().join("Windows-Hardware")), good).is_ok()
    );
    assert!(InstallerPaths::checked(false, None, good).is_err());
    assert!(InstallerPaths::checked(false, Some(&folder), good).is_err());
    assert!(InstallerPaths::checked(true, Some(root.path()), good).is_err());
    for (name, value) in [
        ("RUNNER_OS", "Linux"),
        ("RUNNER_ENVIRONMENT", "self-hosted"),
        ("GITHUB_ACTIONS", "false"),
        ("LOCALAPPDATA", "relative"),
    ] {
        let override_one = |key: &str| {
            if name == key {
                Some(value.into())
            } else {
                good(key)
            }
        };
        assert!(
            InstallerPaths::checked(true, None, override_one).is_err(),
            "{name}"
        );
        if name != "GITHUB_ACTIONS" {
            assert!(
                InstallerPaths::checked(true, Some(&folder), override_one).is_err(),
                "{name}"
            );
        }
    }
    Ok(())
}

#[test]
fn isolated_vm_accepts_only_an_empty_existing_local_scratch() -> Result<()> {
    let root = tempfile::tempdir()?;
    let scratch = root.path().join("scratch");
    fs::create_dir(&scratch)?;
    let local_dir = |path: &Path| Ok(path.is_dir());
    empty_scratch(&scratch, local_dir)?;
    assert!(empty_scratch(&scratch, |_| Ok(false)).is_err());
    assert!(empty_scratch(Path::new("relative"), local_dir).is_err());
    assert!(empty_scratch(&scratch.join("missing"), local_dir).is_err());
    fs::write(scratch.join("existing.txt"), b"keep")?;
    assert!(empty_scratch(&scratch, local_dir).is_err());
    assert_eq!(fs::read(scratch.join("existing.txt"))?, b"keep");
    assert!(empty_scratch(&scratch.join("existing.txt"), local_dir).is_err());
    Ok(())
}

#[test]
fn isolated_vm_requires_the_current_unredirected_profile_and_no_overrides() -> Result<()> {
    let root = tempfile::tempdir()?;
    let scratch = root.path().join("scratch");
    let user = root.path().join("disposable-user");
    let local = user.join("AppData/Local");
    let roaming = user.join("AppData/Roaming");
    let programs = roaming.join("Microsoft/Windows/Start Menu/Programs");
    let value = |name: &str| match name {
        "USERPROFILE" => Some(user.as_os_str().to_owned()),
        "LOCALAPPDATA" => Some(local.as_os_str().to_owned()),
        "APPDATA" => Some(roaming.as_os_str().to_owned()),
        _ => None,
    };
    let same_path = |a: &Path, b: &Path| a == b;
    let paths = isolated_profile(
        &scratch,
        ProfileFolders {
            profile: &user,
            local: &local,
            roaming: &roaming,
            programs: &programs,
        },
        value,
        same_path,
    )?;
    assert_eq!(paths.temp, scratch);
    assert_eq!(
        paths.profile(Role::Host).app,
        local.join("Programs/Stream IO Host")
    );
    assert_eq!(
        paths.profile(Role::Laptop).menu,
        programs.join("Stream IO Laptop")
    );
    assert!(InstallerPaths::checked(true, None, value).is_err());

    let redirected = root.path().join("redirected");
    for changed in ["USERPROFILE", "LOCALAPPDATA", "APPDATA"] {
        let override_one = |key: &str| {
            if key == changed {
                Some(redirected.as_os_str().to_owned())
            } else {
                value(key)
            }
        };
        assert!(
            isolated_profile(
                &scratch,
                ProfileFolders {
                    profile: &user,
                    local: &local,
                    roaming: &roaming,
                    programs: &programs
                },
                override_one,
                same_path
            )
            .is_err(),
            "{changed}"
        );
    }
    let redirected_local = |key: &str| {
        if key == "LOCALAPPDATA" {
            Some(redirected.as_os_str().to_owned())
        } else {
            value(key)
        }
    };
    assert!(
        isolated_profile(
            &scratch,
            ProfileFolders {
                profile: &user,
                local: &redirected,
                roaming: &roaming,
                programs: &programs
            },
            redirected_local,
            same_path
        )
        .is_err()
    );
    assert!(
        isolated_profile(
            &scratch,
            ProfileFolders {
                profile: &user,
                local: &local,
                roaming: &roaming,
                programs: &redirected
            },
            value,
            same_path
        )
        .is_err()
    );
    Ok(())
}

type Payload = BTreeMap<&'static str, Vec<u8>>;

fn files(role: Role) -> Payload {
    let mut files: Payload = role
        .payload()
        .into_iter()
        .map(|name| (name, name.as_bytes().to_vec()))
        .collect();
    let desktop_pins = DESKTOP_HELPERS
        .iter()
        .filter_map(|name| files.get(name))
        .map(|data| digest(data).to_ascii_uppercase())
        .collect::<String>()
        .into_bytes();
    files.insert(WINDOW, desktop_pins);
    let motion_pins = MOTION_PINS
        .iter()
        .filter_map(|(_, name)| files.get(name))
        .map(|data| digest(data))
        .collect::<String>()
        .into_bytes();
    files.insert(FIRST_RUN, motion_pins);
    files
}

struct Fake<'a> {
    hosted: &'a InstallerPaths,
    folder: &'a Path,
    manifest: &'a [u8],
    install: BTreeSet<Role>,
    calls: Vec<(Role, &'static str)>,
    wrong_launcher_status: Option<i32>,
    machine_registration: Option<Role>,
}

impl Fake<'_> {
    fn install_role(&mut self, role: Role, timeout: Duration) -> Result<()> {
        let profile = self.hosted.profile(role);
        assert_eq!(timeout, Duration::from_secs(180));
        fs::create_dir_all(&profile.app)?;
        fs::create_dir_all(&profile.menu)?;
        for (file, data) in files(role) {
            fs::write(profile.app.join(file), data)?;
        }
        for file in [UNINSTALLER, UNINSTALL_LOG] {
            fs::write(profile.app.join(file), b"inert")?;
        }
        fs::write(profile.app.join(INVENTORY), self.manifest)?;
        for link in [
            format!("Stream-IO {}.lnk", role.label()),
            "Start Here.lnk".into(),
            "Stream-IO Uninstaller.lnk".into(),
        ] {
            fs::write(profile.menu.join(link), b"inert")?;
        }
        self.install.insert(role);
        self.calls.push((role, "install"));
        Ok(())
    }
}

impl Runner for Fake<'_> {
    fn run(&mut self, command: &mut Command, timeout: Duration) -> Result<i32> {
        let exe = Path::new(command.get_program());
        let args: Vec<_> = command
            .get_args()
            .map(|item| item.to_str().unwrap())
            .collect();
        for role in Role::ALL {
            let profile = self.hosted.profile(role);
            let payload = files(role);
            if exe == self.folder.join(crate::SETUP) && args == [format!("/silent-{}", role.id())] {
                self.install_role(role, timeout)?;
                return Ok(0);
            }
            if exe == profile.launcher() {
                assert_eq!(timeout, Duration::from_secs(15));
                if args == ["/SILENT"] {
                    self.calls.push((role, "reject unexpected arguments"));
                    return Ok(2);
                }
                assert_eq!(args, SILENT);
                if !profile.app.join(UNINSTALL_LOG).exists() {
                    assert!(profile.app.join("test-uninstall-log.dat").is_file());
                    self.calls.push((role, "reject missing log"));
                    return Ok(self.wrong_launcher_status.unwrap_or(1));
                }
                assert!(!profile.app.join("test-uninstall-log.dat").exists());
                for file in payload
                    .keys()
                    .copied()
                    .chain([INVENTORY, UNINSTALLER, UNINSTALL_LOG])
                {
                    fs::remove_file(profile.app.join(file))?;
                }
                fs::remove_dir_all(&profile.menu)?;
                self.install.remove(&role);
                self.calls.push((role, "uninstall"));
                return Ok(0);
            }
        }
        panic!("Unexpected executable {exe:?}");
    }

    fn registry_exists(&mut self, profile: &Profile, hive: Hive) -> Result<bool> {
        Ok(match hive {
            Hive::User => self.install.contains(&profile.role),
            Hive::Machine => self.machine_registration == Some(profile.role),
        })
    }

    fn registry_value(&mut self, profile: &Profile, name: &str) -> Result<OsString> {
        assert_eq!(name, "UninstallString");
        Ok(format!("\"{}\"", profile.app.join(UNINSTALLER).display()).into())
    }

    fn check_link(
        &mut self,
        _link: &Path,
        _target: &Path,
        _icon: Option<(&Path, &Path)>,
    ) -> Result<()> {
        panic!("Unexpected shortcut inspection");
    }
}

fn mock_manifest() -> Result<Vec<u8>> {
    let hashes = Role::ALL
        .into_iter()
        .map(|role| {
            let hash = files(role)
                .into_iter()
                .map(|(name, data)| (name.to_owned(), digest(&data)))
                .collect();
            (role, hash)
        })
        .collect();
    inventory("test-revision", "v1.2.3", &hashes)
}

#[test]
fn smoke_installs_and_removes_both_payloads_without_running_apps() -> Result<()> {
    let root = tempfile::tempdir()?;
    let hosted = InstallerPaths::test_profile(root.path());
    let folder = hosted.temp.join("windows-hardware");
    let manifest = mock_manifest()?;
    let mut runner = Fake {
        hosted: &hosted,
        folder: &folder,
        manifest: &manifest,
        install: BTreeSet::new(),
        calls: Vec::new(),
        wrong_launcher_status: None,
        machine_registration: None,
    };
    check_installers(
        &InstallerCheck {
            hosted: &hosted,
            folder: &folder,
            tag: "v1.2.3",
            revision: "test-revision",
            manifest: &manifest,
        },
        &mut runner,
    )?;
    let expected: Vec<_> = Role::ALL
        .into_iter()
        .flat_map(|role| {
            [
                "install",
                "reject unexpected arguments",
                "reject missing log",
                "uninstall",
            ]
            .map(|action| (role, action))
        })
        .collect();
    assert_eq!(runner.calls, expected);
    assert!(runner.install.is_empty());
    for role in Role::ALL {
        hosted.profile(role).clean(&mut runner)?;
    }
    Ok(())
}

#[test]
fn smoke_rejects_machine_registration_before_install_and_restores_log_after_probe_failure()
-> Result<()> {
    let root = tempfile::tempdir()?;
    let hosted = InstallerPaths::test_profile(root.path());
    let folder = hosted.temp.join("windows-hardware");
    let manifest = mock_manifest()?;
    let mut runner = Fake {
        hosted: &hosted,
        folder: &folder,
        manifest: &manifest,
        install: BTreeSet::new(),
        calls: Vec::new(),
        wrong_launcher_status: Some(0),
        machine_registration: Some(Role::Laptop),
    };
    let run = |runner: &mut Fake| {
        check_installers(
            &InstallerCheck {
                hosted: &hosted,
                folder: &folder,
                tag: "v1.2.3",
                revision: "test-revision",
                manifest: &manifest,
            },
            runner,
        )
    };
    assert!(
        run(&mut runner)
            .unwrap_err()
            .to_string()
            .contains("machine-wide")
    );
    assert!(runner.calls.is_empty());
    runner.machine_registration = None;
    assert!(
        run(&mut runner)
            .unwrap_err()
            .to_string()
            .contains("missing uninstall log")
    );
    let host = hosted.profile(Role::Host);
    assert!(host.app.join(UNINSTALL_LOG).is_file());
    assert!(!host.app.join("test-uninstall-log.dat").exists());
    assert!(!host.app.join(SMOKE_MARKER).exists());
    Ok(())
}

#[test]
fn desktop_profile_fixture_matches_pins_and_role_payloads() -> Result<()> {
    use first_run_kit::{DESKTOP_PINS, MOTION_PINS};
    use std::collections::BTreeSet;

    let rows: Vec<serde_json::Value> = serde_json::from_str(include_str!(
        "../../../../tests/fixtures/desktop-profiles.json"
    ))?;
    assert_eq!(rows.len(), 5);
    let mut expected = BTreeSet::from([("STREAM_IO_HOME_ENCODE_SHA256", "video-encode.exe")]);
    for row in &rows {
        let field = |name| row[name].as_str().expect("profile fixture string");
        let (host, laptop) = (field("host"), field("laptop"));
        assert!(Role::Host.payload().contains(host));
        assert!(!Role::Laptop.payload().contains(host));
        assert!(Role::Laptop.payload().contains(laptop));
        assert!(!Role::Host.payload().contains(laptop));
        assert!(expected.insert((field("hostPin"), host)));
        assert!(expected.insert((field("laptopPin"), laptop)));
    }
    assert_eq!(DESKTOP_PINS.into_iter().collect::<BTreeSet<_>>(), expected);
    assert!(MOTION_PINS.contains(&("STREAM_IO_ENCODE_SHA256", "video-encode.exe")));
    assert!(MOTION_PINS.contains(&("STREAM_IO_DECODE_SHA256", "video-decode.exe")));
    Ok(())
}
