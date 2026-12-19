use std::ffi::OsStr;

use windows_packages::{HOST, LAPTOP, LEGACY_HOST, LEGACY_LAPTOP, TARGET};

use super::*;

const REVISION: &str = "0123456789abcdef0123456789abcdef01234567";
const TAG: &str = "v0.4.0-rc.9";
const FIXTURE_NOTICES: &[u8] = b"Third-party notices\nrustls test";
const HOST_SOURCES: [&str; 4] = [
    "stream-io-pair.rs",
    "stream-io-host.rs",
    "stream-io-host/window.rs",
    "stream-io-host/window/displays.rs",
];
const WINDOWS_SOURCES: [&str; 5] = [
    "crates/windows/Cargo.toml",
    "crates/windows/src/codec.rs",
    "crates/windows/src/key_usage.rs",
    "crates/windows/src/lib.rs",
    "crates/windows/src/private_storage.rs",
];

fn write_file(path: &Path, data: &[u8]) -> Result<()> {
    fs::create_dir_all(path.parent().context("Expected file parent")?)?;
    fs::write(path, data)?;
    Ok(())
}

type HostSources = [(&'static str, String, String); 4];

fn commit_archive_fixture(root: &Path) -> Result<()> {
    git(root, &["add", "."])?;
    git(
        root,
        &[
            "-c",
            "user.name=Test",
            "-c",
            "user.email=test@example.invalid",
            "-c",
            "commit.gpgsign=false",
            "commit",
            "-qm",
            "source",
        ],
    )?;
    Ok(())
}

fn write_archive_sources(
    root: &Path,
    host: &str,
    host_sources: &HostSources,
    windows: bool,
) -> Result<()> {
    for (source, moved, selected) in host_sources {
        write_file(&root.join(selected), source.as_bytes())?;
        if host == LEGACY_HOST {
            write_file(&root.join(moved).join("unrelated"), b"exclude")?;
        }
    }
    let windows_neighbor = "crates/windows/src/unrelated.rs";
    write_file(&root.join(windows_neighbor), b"exclude")?;
    if windows {
        for path in WINDOWS_SOURCES {
            write_file(&root.join(path), path.as_bytes())?;
        }
    }
    Ok(())
}

fn archive_fixture(
    root: &Path,
    host: &str,
    laptop: &str,
    moved_sources: &[&str],
    windows: bool,
) -> Result<(String, HostSources)> {
    git(root, &["init", "-q"])?;
    git(root, &["config", "core.autocrlf", "true"])?;
    let client = format!("{laptop}/src-tauri");
    let host_sources = HOST_SOURCES.map(|source| {
        let moved = format!("apps/host/src/bin/{source}");
        let selected = if moved_sources.contains(&source) {
            moved.clone()
        } else {
            format!("{host}/src/bin/{source}")
        };
        (source, moved, selected)
    });
    let neighbor = "apps/host/src/bin/stream-io-host/window/unrelated.rs";
    let files = [
        (format!("{host}/Cargo.toml"), "host"),
        (format!("{host}/Cargo.lock"), "host lock\n"),
        (neighbor.to_owned(), "exclude"),
        (format!("{client}/Cargo.toml"), "client"),
        (format!("{client}/Cargo.lock"), "client lock\n"),
        (format!("{VIDEO}/tracked"), "video"),
        (format!("{AUDIO}/tracked"), "audio"),
        (format!("{INPUT}/tracked"), "input"),
        (
            "tools/windows-hardware/notices/tracked".to_owned(),
            "notices",
        ),
        (
            "tools/windows-packages/licenses/tracked".to_owned(),
            "license",
        ),
        (format!("{TOOLS}/uninstall.cpp"), "launcher"),
        (format!("{TOOLS}/uninstall.rc"), "resources"),
        (PROBE.to_owned(), "preflight"),
        (ROUTING.to_owned(), "routing"),
        (
            "prototypes/windows-dxgi-capture/host_routing.hpp".to_owned(),
            "routing header",
        ),
    ];
    let files = files
        .into_iter()
        .chain(DOCS.iter().map(|(_, path)| (path.to_string(), "doc")))
        .chain(
            SETUP_INPUTS
                .iter()
                .map(|name| (format!("{TOOLS}/{name}"), "setup")),
        );
    for (path, value) in files {
        write_file(&root.join(path), value.as_bytes())?;
    }
    write_archive_sources(root, host, &host_sources, windows)?;
    write_file(&root.join("unrelated"), b"exclude")?;
    write_file(&root.join(".gitignore"), b"ignored\n")?;
    write_file(&root.join(laptop).join("ignored"), b"exclude")?;
    commit_archive_fixture(root)?;
    Ok((client, host_sources))
}

fn verify_archived_sources(
    archive: &Path,
    host_sources: HostSources,
    moved_sources: &[&str],
    windows: bool,
) -> Result<()> {
    let neighbor = "apps/host/src/bin/stream-io-host/window/unrelated.rs";
    let windows_neighbor = "crates/windows/src/unrelated.rs";
    for (source, moved, selected) in host_sources {
        assert_eq!(fs::read(archive.join(selected))?, source.as_bytes());
        assert_eq!(
            archive.join(moved).exists(),
            moved_sources.contains(&source)
        );
    }
    assert!(!archive.join(neighbor).exists());
    assert!(!archive.join(windows_neighbor).exists());
    for path in WINDOWS_SOURCES {
        let archived = archive.join(path);
        if windows {
            assert_eq!(fs::read(archived)?, path.as_bytes());
        } else {
            assert!(!archived.exists());
        }
    }
    Ok(())
}

fn dirty_archive_worktree(
    root: &Path,
    host: &str,
    host_sources: &HostSources,
    moved_sources: &[&str],
) -> Result<()> {
    write_file(&root.join(host).join("Cargo.lock"), b"stale working tree")?;
    for (source, moved, selected) in host_sources {
        write_file(&root.join(selected), b"stale working tree")?;
        if host == HOST && !moved_sources.contains(source) {
            write_file(&root.join(moved), b"untracked working tree")?;
        }
    }
    for path in WINDOWS_SOURCES {
        write_file(&root.join(path), b"stale working tree")?;
    }
    Ok(())
}

#[test]
fn archive_uses_exact_git_tree_and_role_locks() -> Result<()> {
    for (host, laptop, moved_sources, windows) in [
        (HOST, LAPTOP, &HOST_SOURCES[..], true),
        (HOST, LAPTOP, &HOST_SOURCES[..], false),
        (HOST, LAPTOP, &["stream-io-pair.rs"][..], false),
        (HOST, LAPTOP, &[], false),
        (LEGACY_HOST, LAPTOP, &[], false),
        (LEGACY_HOST, LEGACY_LAPTOP, &[], false),
    ] {
        let root = tempfile::tempdir()?;
        let root = root.path();
        let (client, host_sources) = archive_fixture(root, host, laptop, moved_sources, windows)?;
        let revision = String::from_utf8(git(root, &["rev-parse", "HEAD"])?)?;
        let revision = revision.trim();
        let selected = source_crates(root, revision)?;
        assert_eq!(selected.host, host);
        assert_eq!(selected.client, client);
        dirty_archive_worktree(root, host, &host_sources, moved_sources)?;
        let archive = tempfile::tempdir()?;
        let mut log = Vec::new();
        archive_source(root, revision, &selected, archive.path(), &mut log)?;
        assert_eq!(
            fs::read(archive.path().join(host).join("Cargo.lock"))?,
            b"host lock\n"
        );
        assert_eq!(
            fs::read(archive.path().join(&client).join("Cargo.lock"))?,
            b"client lock\n"
        );
        verify_archived_sources(archive.path(), host_sources, moved_sources, windows)?;
        assert!(
            archive
                .path()
                .join("tools/windows-hardware/notices/tracked")
                .is_file()
        );
        assert!(
            archive
                .path()
                .join("tools/windows-packages/licenses/tracked")
                .is_file()
        );
        assert!(!archive.path().join("unrelated").exists());
        assert!(!archive.path().join(laptop).join("ignored").exists());
        let log = String::from_utf8(log)?;
        assert_eq!(
            log,
            format!(
                "{}  {host}/Cargo.lock\n{}  {client}/Cargo.lock\n",
                digest(b"host lock\n"),
                digest(b"client lock\n")
            )
        );
    }
    Ok(())
}

fn append_helper_pins(data: &mut Vec<u8>, name: &str) {
    if name == crate::WINDOW {
        for (_, helper) in DESKTOP_PINS {
            data.extend(digest(&image(helper)).to_ascii_uppercase().as_bytes());
        }
    } else {
        for helper in [crate::WINDOW, "video-encode.exe", "video-decode.exe"] {
            data.extend(digest(&image(helper)).as_bytes());
        }
    }
}

fn image(name: &str) -> Vec<u8> {
    let mut data = vec![0; 512];
    data[..2].copy_from_slice(b"MZ");
    data[60..64].copy_from_slice(&64u32.to_le_bytes());
    data[64..70].copy_from_slice(b"PE\0\0\x64\x86");
    data[84..86].copy_from_slice(&240u16.to_le_bytes());
    data[86..88].copy_from_slice(&2u16.to_le_bytes());
    data[88..90].copy_from_slice(&0x20Bu16.to_le_bytes());
    data[156] = if GUI.contains(&name) { 2 } else { 3 };
    match name {
        "video-encode.exe" => data.extend(b"--live-synthetic <index> --preset <name>"),
        "video-share.exe" => data.extend(b"--list-share-displays"),
        "video-decode.exe" => data.extend(
            b"--live-synthetic <index> --live-display <index> --live-display-session <index>",
        ),
        "dxgi-routing.exe" => data.extend(b"--check-host-routing scope=routing-only"),
        crate::WINDOW | crate::FIRST_RUN => append_helper_pins(&mut data, name),
        name if name.starts_with("video-share-") => {
            data.extend(b"--share-display-once --share-display-session")
        }
        name if name.starts_with("video-decode-") => {
            data.extend(b"--live-display <index> --live-display-session <index>")
        }
        _ => {}
    }
    data.extend(name.as_bytes());
    data
}

fn fixture(work: &Path) -> Result<()> {
    for (_, source) in DOCS {
        write_file(&work.join(source), source.as_bytes())?;
    }
    for name in SETUP_INPUTS {
        write_file(&work.join(TOOLS).join(name), name.as_bytes())?;
    }
    for role in Role::ALL {
        for name in role.programs() {
            write_file(&program(work, name), &image(name))?;
        }
    }
    Ok(())
}

fn assembly_source(work: &Path) -> AssemblySource<'_> {
    AssemblySource {
        work,
        revision: REVISION,
        tag: TAG,
    }
}

fn compiler(command: &mut Command, output: Output) -> Result<Vec<u8>> {
    assert_eq!(output, Output::Inherit);
    if command.get_program() == "rc.exe" || command.get_program() == "cl.exe" {
        let source = command.get_current_dir().unwrap();
        for role in Role::ALL {
            assert_eq!(
                fs::read(source.join(role.installer()))?,
                format!("MZ{}", role.id()).as_bytes()
            );
        }
        if command.get_program() == "cl.exe" {
            let linker: Vec<_> = command
                .get_args()
                .skip_while(|arg| *arg != "/link")
                .collect();
            assert!(linker.contains(&OsStr::new("/MANIFEST:EMBED")));
            assert!(linker.iter().any(|arg| {
                let value = arg.to_string_lossy();
                value.starts_with("/MANIFESTDEPENDENCY:")
                    && value.contains("name='Microsoft.Windows.Common-Controls' version='6.0.0.0'")
            }));
            fs::write(source.join(crate::SETUP), b"MZsetup")?;
        }
        return Ok(Vec::new());
    }
    assert_eq!(command.get_program(), OsStr::new("ISCC.exe"));
    let folder = command
        .get_current_dir()
        .context("Missing installer working directory")?;
    let role = Role::ALL
        .into_iter()
        .find(|role| folder.ends_with(role.id()))
        .context("Wrong role")?;
    let script = fs::read_to_string(folder.join("payload.iss"))?;
    let mut names = role.payload();
    names.insert(INVENTORY);
    assert_eq!(script, payload_script(names));
    for name in SETUP_INPUTS {
        assert_eq!(fs::read(folder.join(name))?, name.as_bytes());
    }
    let destination = folder.parent().unwrap().join("installers");
    let args: Vec<_> = command.get_args().collect();
    assert_eq!(
        args,
        [
            OsStr::new(&format!("/DKitRole={}", role.label())),
            OsStr::new(&format!("/DKitTag={TAG}")),
            &path_argument("/O", &destination),
            OsStr::new("installer.iss"),
        ]
    );
    fs::write(
        destination.join(role.installer()),
        format!("MZ{}", role.id()),
    )?;
    Ok(Vec::new())
}

#[test]
fn assemblies_include_exact_role_bytes_and_digest_handoff() -> Result<()> {
    let work = tempfile::tempdir()?;
    fixture(work.path())?;
    let mut log = Vec::new();
    let mut calls = Vec::new();
    let mut recording_compiler = |command: &mut Command, output| {
        calls.push((
            command.get_program().to_os_string(),
            command
                .get_current_dir()
                .context("Missing working directory")?
                .to_path_buf(),
        ));
        compiler(command, output)
    };
    let output = assemble(
        &assembly_source(work.path()),
        FIXTURE_NOTICES.to_vec(),
        Path::new("ISCC.exe"),
        &mut recording_compiler,
        &mut log,
    )?;
    assert_eq!(
        calls,
        [
            ("ISCC.exe".into(), work.path().join("host")),
            ("ISCC.exe".into(), work.path().join("laptop")),
            ("rc.exe".into(), work.path().join(TOOLS)),
            ("cl.exe".into(), work.path().join(TOOLS)),
        ]
    );
    let assets = release::verify(&output, TAG, REVISION)?;
    assert_eq!(
        assets
            .iter()
            .map(|(name, _)| name.as_str())
            .collect::<Vec<_>>(),
        [crate::SETUP, INVENTORY, CHECKSUMS]
    );
    let mut expected_manifest = format!(
        "Source {REVISION}\nTag {TAG}\nTarget {TARGET}\nUnsigned hardware preview\nSHA-256\n"
    );
    for role in Role::ALL {
        for name in role.payload() {
            let data = if name == NOTICES {
                FIXTURE_NOTICES.to_vec()
            } else if let Some((_, source)) = DOCS.iter().find(|(doc, _)| *doc == name) {
                source.as_bytes().to_vec()
            } else {
                image(name)
            };
            expected_manifest.push_str(&format!("{}  {}/{name}\n", digest(&data), role.id()));
            assert_eq!(fs::read(work.path().join(role.id()).join(name))?, data);
        }
    }
    assert_eq!(assets[1].1, expected_manifest.as_bytes());
    let expected_sums = checksums([(crate::SETUP, b"MZsetup".as_slice())]);
    assert_eq!(assets[2].1, expected_sums);
    assert_eq!(
        String::from_utf8(log)?,
        format!(
            "{}{}{}  {INVENTORY}\n{}  {CHECKSUMS}\n",
            expected_manifest,
            String::from_utf8(expected_sums.clone())?,
            digest(expected_manifest.as_bytes()),
            digest(&expected_sums)
        )
    );
    for role in Role::ALL {
        assert_eq!(
            fs::read(work.path().join(role.id()).join(INVENTORY))?,
            assets[1].1
        );
    }
    Ok(())
}

#[test]
fn rejects_tampering_between_role_compilers_before_bundling() -> Result<()> {
    for (target, after_call, expected) in [
        (
            "laptop/video-decode.exe",
            1,
            "Staging mismatch in video-decode.exe",
        ),
        ("installers/INVENTORY.txt", 1, "Changed inventory"),
        (
            "installers/Stream-IO-Desktop.exe",
            2,
            "Changed installer Stream-IO-Desktop.exe",
        ),
    ] {
        let work = tempfile::tempdir()?;
        fixture(work.path())?;
        let mut calls = 0;
        let mut tampering_compiler = |command: &mut Command, output| {
            assert_eq!(command.get_program(), OsStr::new("ISCC.exe"));
            let result = compiler(command, output)?;
            calls += 1;
            if calls == after_call {
                fs::write(work.path().join(target), b"altered")?;
            }
            Ok(result)
        };
        let error = assemble(
            &assembly_source(work.path()),
            FIXTURE_NOTICES.to_vec(),
            Path::new("ISCC.exe"),
            &mut tampering_compiler,
            &mut Vec::new(),
        )
        .unwrap_err();
        assert_eq!(error.to_string(), expected);
        assert!(calls <= 2);
    }
    Ok(())
}

#[test]
fn rejects_profile_swap_synthetic_decoder_stale_pin_and_invalid_pe() -> Result<()> {
    for (name, data, error) in [
        (
            "video-decode.exe",
            image("video-decode-1440.exe"),
            "Unexpected hardware decoder modes",
        ),
        (
            "video-share-1440-120.exe",
            image("video-share-1600-120.exe"),
            "Expected desktop encoder",
        ),
        (
            "video-share-1440-120.exe",
            [image("video-share-1440-120.exe"), vec![1]].concat(),
            "Missing desktop pin",
        ),
        (
            "windows_preflight.exe",
            b"MZ".to_vec(),
            "Missing DOS header",
        ),
        (
            "dxgi-routing.exe",
            [image("dxgi-routing.exe"), b"--confirm-clean".to_vec()].concat(),
            "metadata-only routing",
        ),
    ] {
        let work = tempfile::tempdir()?;
        fixture(work.path())?;
        fs::write(program(work.path(), name), data)?;
        let actual = assemble(
            &assembly_source(work.path()),
            FIXTURE_NOTICES.to_vec(),
            Path::new("ISCC.exe"),
            &mut |_, _| panic!("Unexpected compiler invocation"),
            &mut Vec::new(),
        )
        .unwrap_err();
        assert!(actual.to_string().contains(error), "{actual:#}");
    }
    Ok(())
}

#[test]
fn unexpected_compiler_output_is_rejected() -> Result<()> {
    let work = tempfile::tempdir()?;
    fixture(work.path())?;
    let mut extra_output = |command: &mut Command, output| {
        let bytes = compiler(command, output)?;
        fs::write(work.path().join("installers/extra.exe"), b"unexpected")?;
        Ok(bytes)
    };
    let error = assemble(
        &assembly_source(work.path()),
        FIXTURE_NOTICES.to_vec(),
        Path::new("ISCC.exe"),
        &mut extra_output,
        &mut Vec::new(),
    )
    .unwrap_err();
    assert!(error.to_string().contains("Unexpected installer files"));
    Ok(())
}

#[test]
fn setup_feature_graph_rejects_drift() -> Result<()> {
    let valid = b"stream-io-native-session feature \"setup-test\"\nstream-io-native-session feature \"live-test\"\n";
    verify_setup_features(valid)?;
    assert!(verify_setup_features(b"stream-io-native-session feature \"setup-test\"\n").is_err());
    let mut drift = valid.to_vec();
    drift.extend_from_slice(b"stream-io-native-session feature \"loopback-fixture\"\n");
    assert!(
        verify_setup_features(&drift)
            .unwrap_err()
            .to_string()
            .contains("loopback-fixture")
    );
    Ok(())
}

fn assert_setup_feature_command(command: &Command, root: &Path) {
    assert_eq!(
        command.get_args().collect::<Vec<_>>(),
        [
            "tree",
            "--frozen",
            "--manifest-path",
            "apps/laptop/src-tauri/Cargo.toml",
            "--target",
            TARGET,
            "--no-default-features",
            "--features",
            "setup-window",
            "-e",
            "features",
            "-i",
            "stream-io-native-session",
        ]
        .map(OsStr::new)
    );
    assert_eq!(command.get_current_dir(), Some(root));
}

fn check_built_binary(
    bin: &str,
    build_env: &BTreeMap<&str, &str>,
    decoders: &[String],
    window_built: &mut bool,
    first_run_built: &mut bool,
) {
    match bin {
        "stream-io-setup-window" => {
            assert_eq!(
                *decoders,
                [
                    "decode-1440",
                    "decode-1440-120",
                    "decode-1600-120",
                    "decode-1800-120",
                    "decode"
                ]
            );
            for (key, name) in DESKTOP_PINS {
                assert_eq!(build_env[key], digest(&image(name)).to_ascii_uppercase());
            }
            *window_built = true;
        }
        "stream-io-first-run" => {
            assert!(*window_built);
            for (key, name) in first_run_kit::MOTION_PINS {
                assert_eq!(build_env[key], digest(&image(name)));
            }
            *first_run_built = true;
        }
        _ => assert!(!build_env.contains_key("STREAM_IO_SHARE_SHA256")),
    }
}

fn check_build_environment<'a>(
    command: &'a Command,
    output: Output,
) -> (Vec<u8>, BTreeMap<&'a str, &'a str>) {
    let program = command.get_program().to_string_lossy();
    let captured = match (program.as_ref(), output) {
            ("cargo", Output::Capture) => b"stream-io-native-session feature \"setup-test\"\nstream-io-native-session feature \"live-test\"\n".to_vec(),
            ("rustc", Output::Capture) => b"rustc 1.100.1 fixture\n".to_vec(),
            ("node.exe", Output::Capture) => b"v24.22.3\n".to_vec(),
            ("cmd.exe", Output::Capture) => b"11.19.1\n".to_vec(),
            (_, Output::Inherit) => Vec::new(),
            _ => panic!("Unexpected tool invocation {command:?}"),
        };
    let build_env: BTreeMap<_, _> = command
        .get_envs()
        .filter_map(|(name, value)| Some((name.to_str()?, value?.to_str()?)))
        .collect();
    assert!(!build_env.contains_key("STREAM_IO_SYNTHETIC_KIT"));
    assert!(!build_env.contains_key("_CL_"));
    assert_eq!(build_env["NPM_CONFIG_OFFLINE"], "true");
    assert_eq!(build_env["PACKAGING_TEST_INHERITED"], "preserved");
    (captured, build_env)
}

#[test]
fn hardware_build_pins_distinct_profiles_after_offline_compiles() -> Result<()> {
    let work = tempfile::tempdir()?;
    let root = work.path();
    fixture(root)?;
    write_file(
        &root.join(VIDEO).join("decode/build_target.cmd"),
        b"archived fixture",
    )?;
    let crates = SourceCrates {
        host: HOST.into(),
        client: format!("{LAPTOP}/src-tauri"),
    };
    write_file(
        &root.join(LAPTOP).join("package.json"),
        br#"{"engines":{"node":"24.22.3","npm":"11.19.1"}}"#,
    )?;
    let env = build_environment(
        [
            ("STREAM_IO_SYNTHETIC_KIT".into(), "1".into()),
            ("STREAM_IO_SHARE_SHA256".into(), "stale".into()),
            ("_CL_".into(), "unsafe".into()),
            ("PACKAGING_TEST_INHERITED".into(), "preserved".into()),
        ]
        .into(),
        false,
    );

    let mut profile_flags = Vec::new();
    let mut decoders = Vec::new();
    let mut rust_bins = BTreeSet::new();
    let mut cargo_calls = Vec::new();
    let mut setup_features_checked = false;
    let mut window_built = false;
    let mut first_run_built = false;
    let mut run = |command: &mut Command, output: Output| {
        let args: Vec<_> = command
            .get_args()
            .map(|arg| arg.to_string_lossy())
            .collect();
        let program = command.get_program().to_string_lossy();
        let (captured, build_env) = check_build_environment(command, output);
        if program == "cl.exe" {
            profile_flags.extend(
                args.iter()
                    .filter(|arg| arg.starts_with("/DSTREAM_IO_DESKTOP_"))
                    .map(ToString::to_string),
            );
        }
        if program == "cmd.exe" && args.iter().any(|arg| arg.ends_with("build_target.cmd")) {
            decoders.push(args[3].to_string());
        }
        if program == "cmd.exe" && args.get(3).is_some_and(|arg| arg == "ci") {
            assert!(args.contains(&"--offline".into()));
        }
        if program == "cargo" && args.first().is_some_and(|arg| arg == "tree") {
            assert!(
                !setup_features_checked,
                "setup features checked more than once"
            );
            assert!(
                cargo_calls.is_empty(),
                "setup features checked after cargo build"
            );
            assert_setup_feature_command(command, root);
            setup_features_checked = true;
        } else if program == "cargo" {
            assert!(
                setup_features_checked,
                "cargo build before setup feature check"
            );
            cargo_calls.push((
                command.get_current_dir().unwrap().to_path_buf(),
                args.iter().map(ToString::to_string).collect::<Vec<_>>(),
            ));
            assert!(args.contains(&"--frozen".into()));
            assert!(args.contains(&"--no-default-features".into()));
            assert!(args.contains(&TARGET.into()));
            for pair in args.windows(2).filter(|pair| pair[0] == "--bin") {
                rust_bins.insert(pair[1].to_string());
                check_built_binary(
                    &pair[1],
                    &build_env,
                    &decoders,
                    &mut window_built,
                    &mut first_run_built,
                );
            }
        }
        Ok(captured)
    };
    build(root, &crates, &env, &mut run)?;
    assert!(setup_features_checked, "setup features were not checked");
    let common = [
        "build",
        "--frozen",
        "--release",
        "--target",
        TARGET,
        "--target-dir",
    ];
    let target = root.join("target").to_string_lossy().into_owned();
    let expected = [
        (
            HOST,
            vec!["--bin", "stream-io-pair", "--bin", "stream-io-host"],
        ),
        (
            &crates.client,
            vec![
                "--features",
                "native-session",
                "--bin",
                "stream-io-laptop-shell",
            ],
        ),
        (
            &crates.client,
            vec![
                "--features",
                "setup-window",
                "--bin",
                "stream-io-setup-window",
            ],
        ),
        (
            HOST,
            vec!["--features", "live-test", "--bin", "stream-io-first-run"],
        ),
        (
            HOST,
            vec![
                "--features",
                "live-test",
                "--bin",
                "stream-io-live-test",
                "--bin",
                "stream-io-share",
            ],
        ),
        (
            "prototypes/windows-audio/output",
            vec!["--bin", "stream-io-audio-output"],
        ),
        (INPUT, vec!["--bin", "stream-io-input-fixture"]),
    ];
    assert_eq!(cargo_calls.len(), expected.len());
    for ((cwd, args), (directory, suffix)) in cargo_calls.iter().zip(expected) {
        assert_eq!(*cwd, root.join(directory));
        let expected_args: Vec<&str> = common
            .iter()
            .copied()
            .chain([target.as_str(), "--no-default-features"])
            .chain(suffix)
            .collect();
        assert_eq!(*args, expected_args);
    }
    let matrix: Vec<serde_json::Value> = serde_json::from_str(include_str!(
        "../../../tests/fixtures/desktop-profiles.json"
    ))?;
    let expected_flags: Vec<_> = matrix
        .iter()
        .filter_map(|row| row["define"].as_str().filter(|flag| !flag.is_empty()))
        .collect();
    assert_eq!(profile_flags, expected_flags);
    // The default decoder is built last because it is also used for motion.
    let expected_decoders: Vec<_> = matrix[1..]
        .iter()
        .chain(&matrix[..1])
        .map(|row| row["decoderTarget"].as_str().unwrap())
        .collect();
    assert_eq!(decoders, expected_decoders);
    for name in [
        "stream-io-share",
        "stream-io-live-test",
        "stream-io-audio-output",
        "stream-io-input-fixture",
    ] {
        assert!(rust_bins.contains(name));
    }
    assert!(window_built && first_run_built);

    fs::copy(
        program(root, "video-decode-1440.exe"),
        program(root, "video-decode-1440-120.exe"),
    )?;
    let mut run = |command: &mut Command, output: Output| {
        assert!(
            !command
                .get_args()
                .any(|arg| arg == "stream-io-setup-window")
        );
        Ok(match (command.get_program().to_str().unwrap(), output) {
            ("cargo", Output::Capture) => b"stream-io-native-session feature \"setup-test\"\nstream-io-native-session feature \"live-test\"\n".to_vec(),
            ("rustc", Output::Capture) => b"rustc 1.100.1 fixture\n".to_vec(),
            ("node.exe", Output::Capture) => b"v24.22.3\n".to_vec(),
            ("cmd.exe", Output::Capture) => b"11.19.1\n".to_vec(),
            _ => Vec::new(),
        })
    };
    assert!(
        build(root, &crates, &env, &mut run)
            .unwrap_err()
            .to_string()
            .contains("distinct hardware codecs")
    );
    Ok(())
}

#[test]
fn package_refuses_dirty_source_or_existing_destination_before_starting_tools() -> Result<()> {
    let source = tempfile::tempdir()?;
    let root = source.path();
    git(root, &["init", "-q"])?;
    write_file(&root.join("untracked"), b"dirty")?;
    let parent = tempfile::tempdir()?;
    let target = parent.path().join("new");
    let mut run = |_: &mut Command, _: Output| panic!("Unexpected build command");
    let mut logs = Vec::new();
    let error = package(
        PackageRequest {
            root,
            destination: &target,
            tag: TAG,
            expected_source: None,
        },
        &mut run,
        &mut logs,
    )
    .unwrap_err();
    assert!(error.to_string().contains("clean checkout"));
    assert!(!target.exists());

    fs::create_dir(&target)?;
    let error = package(
        PackageRequest {
            root,
            destination: &target,
            tag: TAG,
            expected_source: None,
        },
        &mut run,
        &mut logs,
    )
    .unwrap_err();
    assert!(error.to_string().contains("new destination"));
    assert!(entries(&target)?.is_empty());
    assert!(logs.is_empty());
    Ok(())
}

#[test]
fn rejects_missing_wrong_and_unpinned_helpers_before_compiling_setup() -> Result<()> {
    for name in DESKTOP_HELPERS {
        let work = tempfile::tempdir()?;
        fixture(work.path())?;
        fs::remove_file(program(work.path(), name))?;
        let error = assemble(
            &assembly_source(work.path()),
            FIXTURE_NOTICES.to_vec(),
            Path::new("ISCC.exe"),
            &mut |_, _| panic!("Unexpected compiler invocation"),
            &mut Vec::new(),
        )
        .unwrap_err();
        assert!(format!("{error:#}").contains(name));
    }

    Ok(())
}

#[test]
fn rejects_mismatched_codec_profiles_and_routing_capabilities() -> Result<()> {
    for prefix in ["video-share-", "video-decode-"] {
        let profiles = ["1440", "1440-120", "1600-120", "1800-120"];
        for profile in profiles {
            let name = format!("{prefix}{profile}.exe");
            for other in profiles.into_iter().filter(|other| *other != profile) {
                assert!(verify_codec(&name, &image(&format!("{prefix}{other}.exe"))).is_err());
            }
            let fallback = if prefix == "video-share-" {
                "video-share.exe"
            } else {
                "video-decode.exe"
            };
            assert!(verify_codec(&name, &image(fallback)).is_err());
        }
    }
    assert!(verify_codec("video-encode.exe", &image("video-share.exe")).is_err());
    assert!(verify_codec("video-share.exe", b"no display inventory").is_err());
    assert!(verify_codec("video-decode.exe", b"--live-synthetic <index>").is_err());
    for bytes in [
        b"--confirm-clean-output".as_slice(),
        b"--confirm-clean-nvidia-output",
        b"D3D11CreateDevice",
    ] {
        assert!(
            verify_codec(
                "dxgi-routing.exe",
                &[image("dxgi-routing.exe"), bytes.to_vec()].concat()
            )
            .is_err()
        );
    }

    Ok(())
}

#[test]
fn rejects_invalid_executables_and_unpinned_helpers() -> Result<()> {
    for (offset, marker) in [(68, "AMD64"), (156, "subsystem"), (232, "certificate")] {
        let mut data = image("video-decode.exe");
        data[offset] = 2;
        if offset == 156 {
            data[offset] = 4;
        }
        let error = check_executable("video-decode.exe", &data, true).unwrap_err();
        assert!(error.to_string().contains(marker), "{error:#}");
    }
    for name in DESKTOP_HELPERS {
        let work = tempfile::tempdir()?;
        fixture(work.path())?;
        let window_path = program(work.path(), crate::WINDOW);
        let old_window = fs::read(&window_path)?;
        let hash = digest(&image(name)).to_ascii_uppercase();
        let start = old_window
            .windows(hash.len())
            .position(|value| value == hash.as_bytes())
            .unwrap();
        let mut window = old_window.clone();
        window[start..start + hash.len()].fill(b'0');
        fs::write(window_path, &window)?;
        let mut first_run = image(crate::FIRST_RUN);
        let previous = digest(&old_window);
        let start = first_run
            .windows(previous.len())
            .position(|value| value == previous.as_bytes())
            .unwrap();
        first_run[start..start + previous.len()].copy_from_slice(digest(&window).as_bytes());
        fs::write(program(work.path(), crate::FIRST_RUN), first_run)?;
        let error = assemble(
            &assembly_source(work.path()),
            FIXTURE_NOTICES.to_vec(),
            Path::new("ISCC.exe"),
            &mut |_, _| panic!("Unexpected compiler invocation"),
            &mut Vec::new(),
        )
        .unwrap_err();
        assert!(
            error
                .to_string()
                .contains(&format!("Missing desktop pin for {name}")),
            "{error:#}"
        );
    }
    let work = tempfile::tempdir()?;
    fixture(work.path())?;
    fs::write(
        program(work.path(), "video-decode.exe"),
        [image("video-decode.exe"), vec![1]].concat(),
    )?;
    let error = assemble(
        &assembly_source(work.path()),
        FIXTURE_NOTICES.to_vec(),
        Path::new("ISCC.exe"),
        &mut |_, _| panic!("Unexpected compiler invocation"),
        &mut Vec::new(),
    )
    .unwrap_err();
    assert!(
        error
            .to_string()
            .contains("Missing First Run pin for video-decode.exe"),
        "{error:#}"
    );
    Ok(())
}

#[test]
fn invalid_tags_and_failed_second_compiler_leave_no_published_output() -> Result<()> {
    for tag in [
        "v1.0",
        "v1.0.0-rc",
        "v01.0.0",
        "v1.2.3\n",
        "hardware-preview-xxxxxxxxxxxx",
        "v0.4.0-rc",
        "v0.4.0-rc.8",
        "v0.4.0-rc.90",
        "v0.4.0-RC.9",
        "v0.4.0-rc.9\n",
        "../unsafe",
        "v1.0.0/dir",
    ] {
        assert!(release::check_tag(tag, REVISION).is_err(), "{tag}");
    }
    let root = tempfile::tempdir()?;
    let destination = root.path().join("published");
    let mut calls = 0;
    {
        let work = tempfile::tempdir_in(root.path())?;
        fixture(work.path())?;
        let mut fail_second = |command: &mut Command, output: Output| {
            let result = compiler(command, output)?;
            calls += 1;
            ensure!(calls < 2, "Fixture compile failed");
            Ok(result)
        };
        let error = assemble(
            &assembly_source(work.path()),
            FIXTURE_NOTICES.to_vec(),
            Path::new("ISCC.exe"),
            &mut fail_second,
            &mut Vec::new(),
        )
        .unwrap_err();
        assert_eq!(error.to_string(), "Fixture compile failed");
    }
    assert_eq!(calls, 2);
    assert!(!destination.exists());
    assert!(entries(root.path())?.is_empty());
    let work = tempfile::tempdir()?;
    fixture(work.path())?;
    assert!(
        assemble(
            &assembly_source(work.path()),
            Vec::new(),
            Path::new("ISCC.exe"),
            &mut |_, _| panic!("Unexpected compiler invocation"),
            &mut Vec::new()
        )
        .unwrap_err()
        .to_string()
        .contains("Missing third-party notices")
    );
    Ok(())
}

#[test]
fn installer_is_per_user_and_removes_only_its_obsolete_shortcuts() {
    let source = include_str!("../installer.iss");
    let sections = source
        .lines()
        .filter_map(|line| line.strip_prefix('[')?.strip_suffix(']'))
        .filter(|section| !matches!(*section, "LangOptions" | "Messages"))
        .collect::<Vec<_>>();
    assert_eq!(
        sections,
        ["Setup", "Files", "InstallDelete", "Icons", "Run"]
    );
    for setting in [
        "AppId=StreamIOHardware{#KitRole}",
        "UsePreviousAppDir=no",
        r"DefaultDirName={localappdata}\Programs\Stream IO {#KitRole}",
        "PrivilegesRequired=lowest",
        "ArchitecturesAllowed=x64os",
        "ArchitecturesInstallIn64BitMode=x64os",
        "CloseApplications=no",
        "RestartApplications=no",
        r#"#include "payload.iss""#,
        "SetupIconFile=icon.ico",
        "OutputBaseFilename=Stream-IO-Desktop",
        "OutputBaseFilename=Stream-IO-Laptop",
    ] {
        assert!(
            source.lines().any(|line| line == setting),
            "Missing {setting}"
        );
    }
    assert!(!source.contains("PrivilegesRequiredOverridesAllowed"));
    assert!(!source.contains('*'));
    let (_, after) = source.split_once("[InstallDelete]").unwrap();
    let (cleanup, after) = after.split_once("[Icons]").unwrap();
    assert_eq!(
        cleanup.trim().lines().collect::<Vec<_>>(),
        [
            r#"Type: files; Name: "{userprograms}\Stream IO {#KitRole}\First Run.lnk""#,
            r#"Type: files; Name: "{userprograms}\Stream IO {#KitRole}\Uninstall Stream IO {#KitRole}.lnk""#,
        ]
    );
    let (icons, _) = after.split_once("[Run]").unwrap();
    assert_eq!(icons.matches("{userprograms}").count(), 3);
    assert!(icons.lines().any(|line| line
        == concat!(
            r#"Name: "{userprograms}\Stream IO {#KitRole}\Stream-IO {#KitRole}"; "#,
            r#"Filename: "{app}\stream-io-first-run.exe"; WorkingDir: "{app}"; "#,
            r#"IconFilename: "{app}\stream-io-setup-window.exe"; IconIndex: 0"#
        )));
    assert!(icons.contains(r"{app}\Start-Here.txt"));
    assert!(
        icons.contains(r#"Stream-IO Uninstaller"; Filename: "{app}\Stream-IO Uninstaller.exe""#)
    );
}

#[test]
fn only_opted_in_non_elevated_interactive_finish_launches_app() {
    let (_, run) = include_str!("../installer.iss")
        .split_once("[Run]")
        .unwrap();
    assert_eq!(
        run.trim(),
        concat!(
            r#"Filename: "{app}\stream-io-first-run.exe"; WorkingDir: "{app}"; "#,
            r#"Description: "Open Stream I/O {#KitRole}"; "#,
            "Flags: postinstall unchecked skipifsilent nowait runasoriginaluser; ",
            "Check: not IsAdminLoggedOn",
        )
    );
}

#[test]
fn inno_version_is_validated_by_the_pinned_compiler() {
    let workflow = include_str!("../../../.github/workflows/windows-hardware.yml");
    assert!(workflow.lines().any(
        |line| line.trim() == "uses: ./tools-revision/.github/actions/windows-hardware-inputs"
    ));
    assert!(!workflow.contains("ProductVersion"));

    let action = include_str!("../../../.github/actions/windows-hardware-inputs/action.yml");
    for setting in ["using: node24", "main: verify.ts"] {
        assert!(action.lines().any(|line| line.trim() == setting));
    }
    let preflight = include_str!("../../../.github/actions/windows-hardware-inputs/verify.ts");
    assert!(preflight.contains(r#"process.env["ProgramFiles(x86)"]"#));
    assert!(preflight.contains(r#"statSync(join(programFiles, "Inno Setup 6", "ISCC.exe")"#));
    assert!(preflight.contains("?.isFile()"));
    assert!(!preflight.contains("ProductVersion"));

    let (header, _) = include_str!("../installer.iss")
        .split_once("[Setup]")
        .unwrap();
    assert!(
        header
            .lines()
            .any(|line| line == r#"#pragma message "Inno Setup compiler " + DecodeVer(VER)"#)
    );
    let mut guard = header.lines().skip_while(|line| {
        *line != "#if (VER < EncodeVer(6, 3, 0)) || (VER >= EncodeVer(7, 0, 0))"
    });
    assert!(guard.next().is_some());
    assert!(guard.next().unwrap().trim_start().starts_with("#error "));
    assert_eq!(guard.next(), Some("#endif"));
}
