use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsString;
use std::path::PathBuf;

use sha2::{Digest, Sha256};
use tempfile::TempDir;
use windows_packages::SourceCrates;

use super::*;

const HOST: &str = "crates/session";
const LAPTOP: &str = "apps/laptop";
const LEGACY_HOST: &str = "prototypes/lan-video-contract/native-session";
const LEGACY_LAPTOP: &str = "prototypes/laptop-client-ui";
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
const HEADERS: &[u8] = b"8664 machine (x64)\r\n  3 subsystem (Windows CUI)\r\n";
const HOST_FILES: [&str; 5] = [
    "stream-io-first-run.exe",
    "stream-io-setup-window.exe",
    "stream-io-pair.exe",
    "stream-io-host.exe",
    "video-encode.exe",
];
const LAPTOP_FILES: [&str; 4] = [
    "stream-io-first-run.exe",
    "stream-io-setup-window.exe",
    "stream-io-laptop-shell.exe",
    "video-decode.exe",
];
const PINS: [(&str, &str); 3] = [
    ("STREAM_IO_WINDOW_SHA256", "stream-io-setup-window.exe"),
    ("STREAM_IO_ENCODE_SHA256", "video-encode.exe"),
    ("STREAM_IO_DECODE_SHA256", "video-decode.exe"),
];
const DESKTOP: [&str; 11] = [
    "STREAM_IO_HOME_ENCODE_SHA256",
    "STREAM_IO_SHARE_SHA256",
    "STREAM_IO_SHARE_DECODE_SHA256",
    "STREAM_IO_SHARE_1440_SHA256",
    "STREAM_IO_SHARE_DECODE_1440_SHA256",
    "STREAM_IO_SHARE_1440_120_SHA256",
    "STREAM_IO_SHARE_DECODE_1440_120_SHA256",
    "STREAM_IO_SHARE_1600_120_SHA256",
    "STREAM_IO_SHARE_DECODE_1600_120_SHA256",
    "STREAM_IO_SHARE_1800_120_SHA256",
    "STREAM_IO_SHARE_DECODE_1800_120_SHA256",
];

fn hash(data: &[u8]) -> String {
    format!("{:x}", Sha256::digest(data))
}

fn image(name: &str) -> Vec<u8> {
    let mut bytes = vec![0; 512];
    bytes[..2].copy_from_slice(b"MZ");
    bytes[60..64].copy_from_slice(&64_u32.to_le_bytes());
    bytes[64..70].copy_from_slice(b"PE\0\0\x64\x86");
    bytes[84..90].copy_from_slice(&[240, 0, 2, 0, 0x0b, 0x02]);
    bytes[156] = if name.starts_with("video-") || name == "stream-io-host.exe" {
        3
    } else {
        2
    };
    if name == "video-decode.exe" {
        bytes.extend(b"--live-synthetic <index>");
    }
    if name == "stream-io-first-run.exe" {
        for (_, program) in PINS {
            bytes.extend(hash(&image(program)).bytes());
        }
    }
    bytes.extend(name.as_bytes());
    bytes
}

fn fixture_files(work: &Path) {
    let target = work.join("target/x86_64-pc-windows-msvc/release");
    fs::create_dir_all(&target).unwrap();
    let decode = work.join("decode");
    fs::create_dir(&decode).unwrap();
    for name in HOST_FILES.into_iter().chain(LAPTOP_FILES) {
        let folder = match name {
            "video-encode.exe" => work,
            "video-decode.exe" => &decode,
            _ => &target,
        };
        fs::write(folder.join(name), image(name)).unwrap();
    }
    for extra in [
        "video-share.exe",
        "video-share-1440.exe",
        "video-decode-1440.exe",
        "video-share-1440-120.exe",
        "video-share-1600-120.exe",
        "video-share-1800-120.exe",
        "video-decode-1440-120.exe",
        "video-decode-1600-120.exe",
        "video-decode-1800-120.exe",
        "stream-io-share.exe",
        "fixture.exe",
        "key.der",
        "profile",
    ] {
        fs::write(target.join(extra), b"excluded").unwrap();
    }
}

fn write_historical_decoder(work: &Path) {
    let source = work.join(VIDEO).join("decode/build_target.cmd");
    fs::create_dir_all(source.parent().unwrap()).unwrap();
    fs::write(source, b"archived fixture").unwrap();
}

fn write_package(work: &Path, ui: &str) {
    fs::create_dir_all(work.join(ui)).unwrap();
    fs::write(
        work.join(ui).join("package.json"),
        r#"{"engines":{"node":"24","npm":"11"}}"#,
    )
    .unwrap();
}

fn paths_in(folder: &Path) -> BTreeSet<String> {
    fs::read_dir(folder)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect()
}

fn relative_files(root: &Path, folder: &Path, files: &mut BTreeSet<String>) {
    for entry in fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            relative_files(root, &path, files);
        } else {
            files.insert(
                path.strip_prefix(root)
                    .unwrap()
                    .to_str()
                    .unwrap()
                    .replace('\\', "/"),
            );
        }
    }
}

struct Checkout {
    source: TempDir,
    outputs: TempDir,
    destination: PathBuf,
    revision: String,
    sources: BTreeSet<String>,
}

impl Checkout {
    fn new() -> Self {
        Self::with_layout(HOST, LAPTOP, &HOST_SOURCES, true)
    }

    fn with_layout(host: &str, app: &str, moved_sources: &[&str], windows: bool) -> Self {
        let source = tempfile::tempdir().unwrap();
        let root = source.path();
        git(root, &["init", "-q"]).unwrap();
        let mut sources = BTreeSet::from([
            format!("{host}/Cargo.toml"),
            format!("{app}/src-tauri/Cargo.toml"),
            format!("{app}/package.json"),
            format!("{VIDEO}/tracked"),
            format!("{VIDEO}/decode/build_target.cmd"),
        ]);
        for source in HOST_SOURCES {
            let directory = if moved_sources.contains(&source) {
                "apps/host"
            } else {
                host
            };
            sources.insert(format!("{directory}/src/bin/{source}"));
        }
        if windows {
            sources.extend(WINDOWS_SOURCES.map(str::to_owned));
        }
        for source in &sources {
            let path = root.join(source);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, b"fixture").unwrap();
        }
        let neighbor = root.join("apps/host/src/bin/stream-io-host/window/unrelated.rs");
        fs::create_dir_all(neighbor.parent().unwrap()).unwrap();
        fs::write(neighbor, b"exclude").unwrap();
        let neighbor = root.join("crates/windows/src/unrelated.rs");
        fs::create_dir_all(neighbor.parent().unwrap()).unwrap();
        fs::write(neighbor, b"exclude").unwrap();
        write_package(root, app);
        fs::write(root.join(".gitignore"), b"ignored\n").unwrap();
        fs::write(root.join(app).join("ignored"), b"stale").unwrap();
        git(root, &["add", "."]).unwrap();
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
                "synthetic",
            ],
        )
        .unwrap();
        let revision = String::from_utf8(git(root, &["rev-parse", "HEAD"]).unwrap())
            .unwrap()
            .trim()
            .to_owned();
        let outputs = tempfile::tempdir().unwrap();
        let destination = outputs.path().join("private kits");
        Self {
            source,
            outputs,
            destination,
            revision,
            sources,
        }
    }

    fn stage(&self, fixture: impl FnOnce(&Path), headers: &[u8]) -> Result<String> {
        let mut fixture = Some(fixture);
        let mut log = Vec::new();
        super::stage(
            self.source.path(),
            &self.destination,
            &mut |command, _| {
                let program = command.get_program().to_str().unwrap();
                if program == "rustc" {
                    let work = command.get_current_dir().unwrap();
                    let mut files = BTreeSet::new();
                    relative_files(work, work, &mut files);
                    assert_eq!(files, self.sources);
                    fixture.take().unwrap()(work);
                }
                Ok(tool_output(command, headers).to_vec())
            },
            &mut log,
        )?;
        Ok(String::from_utf8(log).unwrap())
    }

    fn assert_no_kit(&self) {
        assert!(paths_in(self.outputs.path()).is_empty());
    }
}

fn tool_output<'a>(command: &Command, headers: &'a [u8]) -> &'a [u8] {
    match command.get_program().to_str().unwrap() {
        "rustc" => b"rustc 1.100.1 (test)",
        "node.exe" => b"v24",
        "cmd.exe" if command.get_args().any(|arg| arg == "--version") => b"11",
        "dumpbin.exe" => headers,
        _ => b"",
    }
}

fn error_contains<T: std::fmt::Debug>(result: Result<T>, expected: &str) {
    let error = result.unwrap_err();
    assert!(format!("{error:#}").contains(expected), "{error:#}");
}

#[test]
fn exact_roles_and_independent_digest_inventory() {
    let checkout = Checkout::new();
    let log = checkout.stage(fixture_files, HEADERS).unwrap();
    let destination = &checkout.destination;
    assert_eq!(
        paths_in(destination),
        ["host", "laptop", "INVENTORY.txt"]
            .map(str::to_owned)
            .into()
    );
    let mut expected = BTreeSet::new();
    for (role, names) in [("host", &HOST_FILES[..]), ("laptop", &LAPTOP_FILES[..])] {
        let folder = destination.join(role);
        assert_eq!(
            paths_in(&folder),
            names.iter().map(|name| (*name).to_owned()).collect()
        );
        for name in names {
            let data = fs::read(folder.join(name)).unwrap();
            assert_eq!(data, image(name));
            expected.insert(format!("{}  {role}/{name}", hash(&data)));
        }
    }
    let raw = fs::read(destination.join("INVENTORY.txt")).unwrap();
    let inventory = std::str::from_utf8(&raw).unwrap();
    let mut lines = inventory.lines();
    assert_eq!(
        lines.next().unwrap(),
        format!("Source {}", checkout.revision)
    );
    assert_eq!(lines.next(), Some("Target x86_64-pc-windows-msvc"));
    assert_eq!(lines.next(), Some("SHA-256"));
    assert_eq!(lines.clone().count(), expected.len());
    assert_eq!(lines.map(str::to_owned).collect::<BTreeSet<_>>(), expected);
    assert_eq!(
        log,
        format!(
            "Building private kits at {}\n{inventory}{}  INVENTORY.txt\n",
            checkout.revision,
            hash(&raw)
        )
    );
}

#[test]
fn archive_uses_the_historical_layouts() {
    for (host, app, moved_sources) in [
        (HOST, LAPTOP, &HOST_SOURCES[..]),
        (HOST, LAPTOP, &["stream-io-pair.rs"][..]),
        (HOST, LAPTOP, &[]),
        (LEGACY_HOST, LAPTOP, &[]),
        (LEGACY_HOST, LEGACY_LAPTOP, &[]),
    ] {
        let checkout = Checkout::with_layout(host, app, moved_sources, false);
        checkout.stage(fixture_files, HEADERS).unwrap();
        let inventory = fs::read_to_string(checkout.destination.join("INVENTORY.txt")).unwrap();
        assert!(inventory.starts_with(&format!("Source {}\n", checkout.revision)));
    }
}

#[test]
fn never_reuse_a_destination_or_build_dirty_source() {
    let checkout = Checkout::new();
    fs::create_dir(&checkout.destination).unwrap();
    fs::write(checkout.source.path().join(".gitignore"), b"edited").unwrap();
    error_contains(
        checkout.stage(|_| panic!("built into existing destination"), HEADERS),
        "new destination",
    );
    assert!(paths_in(&checkout.destination).is_empty());
    fs::remove_dir(&checkout.destination).unwrap();
    error_contains(
        checkout.stage(|_| panic!("built from dirty source"), HEADERS),
        "clean checkout",
    );
    checkout.assert_no_kit();
}

#[test]
fn failures_leave_neither_role() {
    let checkout = Checkout::new();
    error_contains(
        checkout.stage(
            |work| {
                fixture_files(work);
                fs::write(program_path(work, "stream-io-first-run.exe"), b"x").unwrap();
            },
            HEADERS,
        ),
        "DOS header",
    );
    error_contains(checkout.stage(|_| {}, HEADERS), "regular file");
    error_contains(
        checkout.stage(fixture_files, b"14C machine (x86)"),
        "console codec",
    );
    checkout.assert_no_kit();
}

#[test]
fn rejects_stale_first_run_pins_in_either_role() {
    let checkout = Checkout::new();
    for (_, name) in PINS {
        error_contains(
            checkout.stage(
                |work| {
                    fixture_files(work);
                    let mut changed = image(name);
                    changed.extend(b"changed");
                    fs::write(program_path(work, name), changed).unwrap();
                },
                HEADERS,
            ),
            "Missing First Run pin",
        );
        checkout.assert_no_kit();
    }
}

#[test]
fn rejects_desktop_decoders_in_private_kit() {
    let checkout = Checkout::new();
    for marker in [
        &b"--live-display <index>"[..],
        b"--live-display-session <index>",
    ] {
        error_contains(
            checkout.stage(
                |work| {
                    fixture_files(work);
                    let mut decoder = image("video-decode.exe");
                    decoder.extend(marker);
                    fs::write(program_path(work, "video-decode.exe"), decoder).unwrap();
                },
                HEADERS,
            ),
            "synthetic-only",
        );
        checkout.assert_no_kit();
    }
}

#[test]
fn destination_created_during_build_is_preserved() {
    let checkout = Checkout::new();
    error_contains(
        checkout.stage(
            |work| {
                fixture_files(work);
                fs::create_dir(&checkout.destination).unwrap();
                fs::write(checkout.destination.join("owner"), b"untouched").unwrap();
            },
            HEADERS,
        ),
        "new destination",
    );
    assert_eq!(
        paths_in(checkout.outputs.path()),
        BTreeSet::from(["private kits".to_owned()])
    );
    assert_eq!(
        paths_in(&checkout.destination),
        BTreeSet::from(["owner".to_owned()])
    );
    assert_eq!(
        fs::read(checkout.destination.join("owner")).unwrap(),
        b"untouched"
    );
}

#[test]
fn pnpm_build_from_archived_inputs_checks_pins_and_builds_offline() -> Result<()> {
    let work = tempfile::tempdir()?;
    let root = work.path();
    let ui = root.join(LAPTOP);
    fs::create_dir_all(&ui)?;
    fs::write(ui.join(".nvmrc"), "26.15.0\n")?;
    fs::write(ui.join("pnpm-lock.yaml"), "locked fixture")?;
    fs::write(
        ui.join("package.json"),
        r#"{"packageManager":"pnpm@12.14.0","engines":{"node":"26.15.0","pnpm":"12.14.0"}}"#,
    )?;
    let crates = SourceCrates {
        host: HOST.to_owned(),
        client: format!("{LAPTOP}/src-tauri"),
    };
    let env = build::build_environment(
        [("pnpm_config_pm_on_fail".into(), "download".into())].into(),
        false,
    );
    let mut calls = Vec::new();
    let error = build::build_programs(root, &crates, env.clone(), true, &mut |command, output| {
        assert_eq!(
            command
                .get_envs()
                .find(|(key, _)| *key == "PNPM_CONFIG_PM_ON_FAIL")
                .unwrap()
                .1
                .unwrap(),
            "error"
        );
        match (command.get_program().to_str().unwrap(), output) {
            ("rustc", Output::Capture) => Ok(b"rustc 1.100.1 fixture".to_vec()),
            ("node.exe", Output::Capture) => Ok(b"v26.15.0\n".to_vec()),
            ("cmd.exe", output) => {
                assert_eq!(command.get_current_dir(), Some(ui.as_path()));
                calls.push(
                    command
                        .get_args()
                        .map(|arg| arg.to_str().unwrap().to_owned())
                        .collect::<Vec<_>>(),
                );
                Ok(if output == Output::Capture {
                    b"12.14.0\n".to_vec()
                } else {
                    Vec::new()
                })
            }
            ("cargo", Output::Inherit) => anyhow::bail!("stop after frontend builds"),
            _ => panic!("Unexpected tool {command:?}"),
        }
    })
    .unwrap_err();
    assert_eq!(error.to_string(), "stop after frontend builds");
    let expected: [&[&str]; 4] = [
        &["/d", "/c", "pnpm", "--version"],
        &[
            "/d",
            "/c",
            "pnpm",
            "install",
            "--offline",
            "--frozen-lockfile",
            "--ignore-scripts",
        ],
        &["/d", "/c", "pnpm", "run", "build:native"],
        &["/d", "/c", "pnpm", "run", "build:setup"],
    ];
    assert_eq!(calls, expected);

    fs::write(ui.join(".nvmrc"), "26.14.0\n")?;
    let error = build::build_programs(root, &crates, env, false, &mut |command, _| {
        assert_eq!(command.get_program(), "rustc");
        Ok(b"rustc 1.100.1 fixture".to_vec())
    })
    .unwrap_err();
    assert!(error.to_string().contains("Different Node pins"));
    Ok(())
}

#[test]
fn offline_build_only_requests_expected_programs() {
    let work = tempfile::tempdir().unwrap();
    let path = work.path();
    write_package(path, LAPTOP);
    write_historical_decoder(path);
    fixture_files(path);
    let crates = SourceCrates {
        host: HOST.to_owned(),
        client: format!("{LAPTOP}/src-tauri"),
    };
    let inherited = PINS
        .into_iter()
        .map(|(key, _)| key)
        .chain(DESKTOP)
        .chain(["CL", "_cl_", "LINK", "_LINK_", "TAURI_CONFIG", "RUSTFLAGS"])
        .map(|key| (key.into(), "stale".into()))
        .collect();
    let mut calls = Vec::new();
    build::build_programs(
        path,
        &crates,
        build::build_environment(inherited, true),
        false,
        &mut |command, output| {
            let arguments = command
                .get_args()
                .map(|arg| arg.to_string_lossy().into_owned())
                .collect::<Vec<_>>();
            let environment = command
                .get_envs()
                .map(|(key, value)| (key.to_owned(), value.unwrap().to_owned()))
                .collect::<BTreeMap<_, _>>();
            calls.push((
                command.get_program().to_string_lossy().into_owned(),
                arguments,
                command.get_current_dir().unwrap().to_path_buf(),
                environment,
                output,
            ));
            Ok(tool_output(command, HEADERS).to_vec())
        },
    )
    .unwrap();
    let calls = &calls[3..];
    assert_eq!(
        calls
            .iter()
            .map(|(program, ..)| program.as_str())
            .collect::<Vec<_>>(),
        [
            "cmd.exe", "cmd.exe", "cmd.exe", "cargo", "cargo", "cmd.exe", "cl.exe", "cargo",
            "cargo"
        ]
    );
    let expected_npm: [&[&str]; 3] = [
        &[
            "/d",
            "/c",
            "npm.cmd",
            "ci",
            "--offline",
            "--ignore-scripts",
            "--no-audit",
            "--no-fund",
        ],
        &["/d", "/c", "npm.cmd", "run", "build:native"],
        &["/d", "/c", "npm.cmd", "run", "build:setup"],
    ];
    for (call, expected) in calls.iter().zip(expected_npm) {
        assert_eq!(call.1, expected);
        assert_eq!(call.2, path.join(LAPTOP));
    }
    assert_eq!(
        calls[5].1,
        [
            "/d",
            "/c",
            r"prototypes\windows-video\decode\build_target.cmd",
            "decode"
        ]
    );
    assert!(
        calls[6].1.contains(
            &path
                .join(VIDEO)
                .join("encode/main.cpp")
                .to_str()
                .unwrap()
                .to_owned()
        )
    );
    let mut bins = BTreeMap::new();
    for (_, args, _, _, _) in calls.iter().filter(|(program, ..)| program == "cargo") {
        assert_eq!(
            &args[..6],
            [
                "build",
                "--frozen",
                "--release",
                "--target",
                TARGET,
                "--target-dir"
            ]
        );
        assert_eq!(args[6], path.join("target").to_str().unwrap());
        assert_eq!(args[7], "--no-default-features");
        let feature = args
            .windows(2)
            .find(|pair| pair[0] == "--features")
            .map(|pair| pair[1].as_str());
        for pair in args.windows(2).filter(|pair| pair[0] == "--bin") {
            bins.insert(pair[1].as_str(), feature);
        }
    }
    assert_eq!(
        bins,
        BTreeMap::from([
            ("stream-io-host", None),
            ("stream-io-pair", None),
            ("stream-io-first-run", Some("live-test")),
            ("stream-io-laptop-shell", Some("native-session")),
            ("stream-io-setup-window", Some("setup-window")),
        ])
    );
    assert_eq!(calls[7].1.last().unwrap(), "stream-io-setup-window");
    assert_eq!(calls[8].1.last().unwrap(), "stream-io-first-run");
    for (index, (_, args, _, env, output)) in calls.iter().enumerate() {
        assert_eq!(*output, Output::Inherit);
        assert!(
            !args
                .iter()
                .any(|arg| arg.starts_with("decode-") || arg.starts_with("/DSTREAM_IO_DESKTOP_"))
        );
        for key in
            DESKTOP
                .into_iter()
                .chain(["CL", "_cl_", "LINK", "_LINK_", "TAURI_CONFIG", "RUSTFLAGS"])
        {
            assert!(!env.contains_key(&OsString::from(key)), "{key}");
        }
        assert_eq!(env[&OsString::from("STREAM_IO_SYNTHETIC_KIT")], "1");
        assert_eq!(
            env[&OsString::from("RUSTUP_TOOLCHAIN")],
            "1.100.1-x86_64-pc-windows-msvc"
        );
        assert_eq!(env[&OsString::from("RUSTUP_AUTO_INSTALL")], "0");
        assert_eq!(env[&OsString::from("CARGO_ENCODED_RUSTFLAGS")], "");
        assert_eq!(env[&OsString::from("NPM_CONFIG_OFFLINE")], "true");
        for (key, name) in PINS {
            let actual = env.get(&OsString::from(key));
            if index == 8 {
                assert_eq!(actual, Some(&OsString::from(hash(&image(name)))));
            } else {
                assert_eq!(actual, None);
            }
        }
    }
}

#[test]
fn desktop_pins_are_distinct_and_precede_motion_pins() {
    let work = tempfile::tempdir().unwrap();
    let path = work.path();
    write_package(path, LAPTOP);
    write_historical_decoder(path);
    fixture_files(path);
    for (_, name) in build::DESKTOP_PINS {
        let helper = program_path(path, name);
        if !helper.exists() {
            fs::create_dir_all(helper.parent().unwrap()).unwrap();
            fs::write(helper, image(name)).unwrap();
        }
    }
    let crates = SourceCrates {
        host: HOST.to_owned(),
        client: format!("{LAPTOP}/src-tauri"),
    };
    let env = build::build_environment(
        BTreeMap::from([("stream_io_synthetic_kit".into(), "stale".into())]),
        false,
    );
    let mut checked_pins = Vec::new();
    build::build_programs(path, &crates, env.clone(), true, &mut |command, _| {
        let mode = command.get_args().last().unwrap().to_str().unwrap();
        let environment: BTreeMap<_, _> = command.get_envs().collect();
        assert!(!environment.contains_key(std::ffi::OsStr::new("STREAM_IO_SYNTHETIC_KIT")));
        for (key, name) in build::DESKTOP_PINS {
            let actual = environment.get(std::ffi::OsStr::new(key));
            if mode == "stream-io-setup-window" {
                assert_eq!(
                    actual,
                    Some(&Some(std::ffi::OsStr::new(
                        &hash(&image(name)).to_ascii_uppercase()
                    )))
                );
            } else {
                assert_eq!(actual, None);
            }
        }
        for (key, name) in PINS {
            let actual = environment.get(std::ffi::OsStr::new(key));
            if mode == "stream-io-first-run" {
                assert_eq!(
                    actual,
                    Some(&Some(std::ffi::OsStr::new(&hash(&image(name)))))
                );
            } else {
                assert_eq!(actual, None);
            }
        }
        if ["stream-io-setup-window", "stream-io-first-run"].contains(&mode) {
            checked_pins.push(mode.to_owned());
        }
        Ok(tool_output(command, HEADERS).to_vec())
    })
    .unwrap();
    assert_eq!(
        checked_pins,
        ["stream-io-setup-window", "stream-io-first-run"]
    );

    let dup = fs::read(program_path(path, "video-share.exe")).unwrap();
    fs::write(program_path(path, "video-share-1440.exe"), dup).unwrap();
    error_contains(
        build::build_programs(path, &crates, env, true, &mut |command, _| {
            assert_ne!(command.get_args().last().unwrap(), "stream-io-setup-window");
            Ok(tool_output(command, HEADERS).to_vec())
        }),
        "distinct hardware codecs",
    );
}

#[test]
fn archive_preserves_tracked_lockfile_bytes_with_autocrlf() {
    let mut checkout = Checkout::new();
    let root = checkout.source.path();
    git(root, &["config", "core.autocrlf", "true"]).unwrap();
    let locks = [
        (format!("{HOST}/Cargo.lock"), b"version = 4\n".as_slice()),
        (
            format!("{LAPTOP}/src-tauri/Cargo.lock"),
            b"version = 3\n".as_slice(),
        ),
    ];
    for (lock, bytes) in &locks {
        fs::write(root.join(lock), bytes).unwrap();
    }
    git(root, &["add", "--", "."]).unwrap();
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
            "lockfiles",
        ],
    )
    .unwrap();
    checkout
        .sources
        .extend(locks.iter().map(|(lock, _)| lock.clone()));
    checkout
        .stage(
            |work| {
                for (lock, expected) in &locks {
                    assert_eq!(fs::read(work.join(lock)).unwrap(), *expected);
                }
                fixture_files(work);
            },
            HEADERS,
        )
        .unwrap();
}

#[test]
fn current_decoder_uses_archived_sources_and_trusted_rust_build() {
    let work = tempfile::tempdir().unwrap();
    let work = work.path();
    // A current archive uses the Rust build even if it also carries a batch file.
    write_historical_decoder(work);
    let source = work.join(VIDEO);
    for name in [
        "decode/tools/build.rs",
        "decode/main.cpp",
        "conversion/synthetic_nv12.cpp",
        "pattern/pattern.cpp",
        "fixture_index.cpp",
    ] {
        let path = source.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, b"archived fixture").unwrap();
    }
    let vc = work.join("VC toolchain");
    let bin = vc.join("bin/Hostx64/x64");
    fs::create_dir_all(&bin).unwrap();
    for tool in ["cl.exe", "dumpbin.exe"] {
        fs::write(bin.join(tool), []).unwrap();
    }
    let environment = build::build_environment(
        [
            ("VSCMD_ARG_HOST_ARCH", "x64".into()),
            ("VSCMD_ARG_TGT_ARCH", "x64".into()),
            ("VCToolsVersion", "14.44.35207".into()),
            ("WindowsSDKVersion", "10.0.26100.0\\".into()),
            ("VCToolsInstallDir", vc.into_os_string()),
        ]
        .map(|(key, value)| (key.into(), value))
        .into(),
        true,
    );
    let mut phases = Vec::new();
    build::build_decoder(work, &environment, None, &mut |command, output| {
        let path = std::path::Path::new(command.get_program());
        match output {
            Output::Inherit => {
                assert_eq!(path, bin.join("cl.exe"));
                assert_eq!(command.get_current_dir().unwrap(), work.join("decode"));
                let args: Vec<_> = command.get_args().collect();
                assert!(args.contains(&std::ffi::OsStr::new("/DSTREAM_IO_SYNTHETIC_KIT")));
                assert!(args.contains(&source.join("decode/main.cpp").as_os_str()));
                phases.push("compile");
                Ok(Vec::new())
            }
            Output::Capture => {
                assert_eq!(path, bin.join("dumpbin.exe"));
                phases.push("inspect");
                Ok(HEADERS.to_vec())
            }
        }
    })
    .unwrap();
    assert_eq!(phases, ["compile", "inspect"]);
    assert_eq!(fs::read(work.join("decode/headers.txt")).unwrap(), HEADERS);
}

#[test]
fn pnpm_rejects_missing_lock_and_manager_pin_drift_before_frontend_commands() -> Result<()> {
    let work = tempfile::tempdir()?;
    let root = work.path();
    let ui = root.join(LAPTOP);
    fs::create_dir_all(&ui)?;
    fs::write(ui.join(".nvmrc"), "26.15.0\n")?;
    fs::write(
        ui.join("package.json"),
        r#"{"packageManager":"pnpm@12.14.0","engines":{"node":"26.15.0","pnpm":"12.13.0"}}"#,
    )?;
    let crates = SourceCrates {
        host: HOST.to_owned(),
        client: format!("{LAPTOP}/src-tauri"),
    };
    let env = build::build_environment(Default::default(), false);
    for (with_lock, expected) in [
        (false, "Missing pnpm lockfile"),
        (
            true,
            "Different package manager pins in packageManager and engines",
        ),
    ] {
        if with_lock {
            fs::write(ui.join("pnpm-lock.yaml"), "locked fixture")?;
        }
        let mut calls = Vec::new();
        let error = build::build_programs(root, &crates, env.clone(), false, &mut |command, _| {
            calls.push(command.get_program().to_owned());
            Ok(b"rustc 1.100.1 fixture".to_vec())
        })
        .unwrap_err();
        assert_eq!(error.to_string(), expected);
        assert_eq!(calls, [std::ffi::OsString::from("rustc")]);
    }
    Ok(())
}
