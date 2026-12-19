use std::collections::BTreeSet;
use std::env;
use std::ffi::OsStr;
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use anyhow::{Context, Result, ensure};
pub use stream_io_decoder_tools::build::Environment;
use stream_io_decoder_tools::build::{NativeBuild, Phase};
use windows_packages::{MAX_BYTES, SourceCrates, TARGET, digest, regular_file};

pub const VIDEO: &str = "prototypes/windows-video";

pub const MOTION_PINS: [(&str, &str); 3] = [
    ("STREAM_IO_WINDOW_SHA256", "stream-io-setup-window.exe"),
    ("STREAM_IO_ENCODE_SHA256", "video-encode.exe"),
    ("STREAM_IO_DECODE_SHA256", "video-decode.exe"),
];

pub const DESKTOP_120_HEIGHTS: [u32; 3] = [1440, 1600, 1800];

pub const DESKTOP_PINS: [(&str, &str); 11] = [
    ("STREAM_IO_HOME_ENCODE_SHA256", "video-encode.exe"),
    ("STREAM_IO_SHARE_SHA256", "video-share.exe"),
    ("STREAM_IO_SHARE_DECODE_SHA256", "video-decode.exe"),
    ("STREAM_IO_SHARE_1440_SHA256", "video-share-1440.exe"),
    (
        "STREAM_IO_SHARE_DECODE_1440_SHA256",
        "video-decode-1440.exe",
    ),
    (
        "STREAM_IO_SHARE_1440_120_SHA256",
        "video-share-1440-120.exe",
    ),
    (
        "STREAM_IO_SHARE_DECODE_1440_120_SHA256",
        "video-decode-1440-120.exe",
    ),
    (
        "STREAM_IO_SHARE_1600_120_SHA256",
        "video-share-1600-120.exe",
    ),
    (
        "STREAM_IO_SHARE_DECODE_1600_120_SHA256",
        "video-decode-1600-120.exe",
    ),
    (
        "STREAM_IO_SHARE_1800_120_SHA256",
        "video-share-1800-120.exe",
    ),
    (
        "STREAM_IO_SHARE_DECODE_1800_120_SHA256",
        "video-decode-1800-120.exe",
    ),
];

const TOOLCHAIN: &str = "1.100.1-x86_64-pc-windows-msvc";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Output {
    Capture,
    Inherit,
}

pub fn run_command(command: &mut Command, output: Output) -> Result<Vec<u8>> {
    let result = if output == Output::Inherit {
        command
            .stdin(Stdio::inherit())
            .stdout(Stdio::inherit())
            .stderr(Stdio::inherit())
            .status()
            .map(|status| (status, Vec::new()))
    } else {
        command
            .stderr(Stdio::inherit())
            .output()
            .map(|output| (output.status, output.stdout))
    };
    let (status, bytes) = result.with_context(|| {
        format!(
            "Could not start {}",
            command.get_program().to_string_lossy()
        )
    })?;
    ensure!(
        status.success(),
        "{} failed with {status}",
        command.get_program().to_string_lossy()
    );
    Ok(bytes)
}

pub fn build_environment(mut inherited: Environment, synthetic_kit: bool) -> Environment {
    let clear = [
        "CL",
        "_CL_",
        "LINK",
        "_LINK_",
        "TAURI_CONFIG",
        "RUSTFLAGS",
        "STREAM_IO_SYNTHETIC_KIT",
        "RUSTUP_TOOLCHAIN",
        "RUSTUP_AUTO_INSTALL",
        "CARGO_ENCODED_RUSTFLAGS",
        "NPM_CONFIG_OFFLINE",
        "PNPM_CONFIG_PM_ON_FAIL",
    ];
    inherited.retain(|name, _| {
        !clear
            .into_iter()
            .chain(MOTION_PINS.map(|(key, _)| key))
            .chain(DESKTOP_PINS.map(|(key, _)| key))
            .any(|key| name.eq_ignore_ascii_case(OsStr::new(key)))
    });
    inherited.extend(
        [
            ("RUSTUP_TOOLCHAIN", TOOLCHAIN),
            ("RUSTUP_AUTO_INSTALL", "0"),
            ("CARGO_ENCODED_RUSTFLAGS", ""),
            ("NPM_CONFIG_OFFLINE", "true"),
            ("PNPM_CONFIG_PM_ON_FAIL", "error"),
        ]
        .map(|(key, value)| (key.into(), value.into())),
    );
    if synthetic_kit {
        inherited.insert("STREAM_IO_SYNTHETIC_KIT".into(), "1".into());
    }
    inherited
}

fn command(
    work: &Path,
    environment: &Environment,
    program: &str,
    args: &[impl AsRef<OsStr>],
) -> Command {
    let mut command = Command::new(program);
    command
        .current_dir(work)
        .env_clear()
        .envs(environment)
        .args(args);
    command
}

/// Construct the common offline Windows release build used by both packaging roles.
pub fn cargo_release_build(
    crate_path: &Path,
    target_dir: &Path,
    environment: &Environment,
    args: &[&str],
) -> Command {
    let mut cargo = command(
        crate_path,
        environment,
        "cargo",
        &[
            "build",
            "--frozen",
            "--release",
            "--target",
            TARGET,
            "--target-dir",
        ],
    );
    cargo
        .arg(target_dir)
        .arg("--no-default-features")
        .args(args);
    cargo
}

pub fn codec_path(name: &str) -> Option<&str> {
    match name {
        "video-encode.exe"
        | "video-share.exe"
        | "video-share-1440.exe"
        | "video-share-1440-120.exe"
        | "video-share-1600-120.exe"
        | "video-share-1800-120.exe" => Some(name),
        "video-decode.exe" => Some("decode/video-decode.exe"),
        "video-decode-1440.exe" => Some("decode-1440/video-decode-1440.exe"),
        "video-decode-1440-120.exe" => Some("decode-1440-120/video-decode-1440-120.exe"),
        "video-decode-1600-120.exe" => Some("decode-1600-120/video-decode-1600-120.exe"),
        "video-decode-1800-120.exe" => Some("decode-1800-120/video-decode-1800-120.exe"),
        _ => None,
    }
}

pub fn program_path(work: &Path, name: &str) -> PathBuf {
    if let Some(path) = codec_path(name) {
        return work.join(path);
    }
    work.join("target").join(TARGET).join("release").join(name)
}

pub fn read_program(path: &Path) -> Result<Vec<u8>> {
    let invalid = || format!("Expected a bounded regular file for {}", path.display());
    let metadata = regular_file(path).with_context(invalid)?;
    ensure!((1..=MAX_BYTES).contains(&metadata.len()), "{}", invalid());
    let mut bytes = Vec::new();
    File::open(path)?
        .take(MAX_BYTES + 1)
        .read_to_end(&mut bytes)?;
    ensure!(
        (1..=MAX_BYTES).contains(&(bytes.len() as u64)),
        "{}",
        invalid()
    );
    Ok(bytes)
}

pub fn build(
    work: &Path,
    crates: &SourceCrates,
    run: &mut impl FnMut(&mut Command, Output) -> Result<Vec<u8>>,
) -> Result<()> {
    build_programs(
        work,
        crates,
        build_environment(env::vars_os().collect(), true),
        false,
        run,
    )
}

pub fn build_programs(
    work: &Path,
    crates: &SourceCrates,
    environment: Environment,
    desktop: bool,
    run: &mut impl FnMut(&mut Command, Output) -> Result<Vec<u8>>,
) -> Result<()> {
    build_frontend(work, crates, &environment, run)?;
    build_native_programs(work, crates, &environment, desktop, run)
}

fn build_frontend(
    work: &Path,
    crates: &SourceCrates,
    environment: &Environment,
    run: &mut impl FnMut(&mut Command, Output) -> Result<Vec<u8>>,
) -> Result<()> {
    let mut version = |directory: &Path, program: &str, prefix: &[&str]| -> Result<String> {
        let args: Vec<_> = prefix.iter().copied().chain(["--version"]).collect();
        let data = run(
            &mut command(directory, environment, program, &args),
            Output::Capture,
        )?;
        Ok(String::from_utf8(data)?.trim().to_owned())
    };
    ensure!(
        version(work, "rustc", &[])?.starts_with("rustc 1.100.1 "),
        "Expected Rust 1.100.1"
    );

    let client = work.join(&crates.client);
    let ui = client.parent().context("Expected laptop app directory")?;
    let package: serde_json::Value = serde_json::from_slice(&fs::read(ui.join("package.json"))?)?;
    let engines = &package["engines"];
    let node = engines["node"].as_str().context("Missing Node version")?;
    let (manager, executable, install): (_, _, &[_]) = match package["packageManager"].as_str() {
        Some(value) if value.starts_with("pnpm@") => {
            ensure!(ui.join("pnpm-lock.yaml").is_file(), "Missing pnpm lockfile");
            ensure!(
                fs::read_to_string(ui.join(".nvmrc"))?.trim_end() == node,
                "Different Node pins in .nvmrc and package.json"
            );
            (
                "pnpm",
                "pnpm",
                &[
                    "install",
                    "--offline",
                    "--frozen-lockfile",
                    "--ignore-scripts",
                ],
            )
        }
        _ => (
            "npm",
            "npm.cmd",
            &[
                "ci",
                "--offline",
                "--ignore-scripts",
                "--no-audit",
                "--no-fund",
            ],
        ),
    };
    let pinned = engines[manager]
        .as_str()
        .context("Missing package manager version")?;
    if let Some(declared) = package.get("packageManager") {
        ensure!(
            declared == &format!("{manager}@{pinned}"),
            "Different package manager pins in packageManager and engines"
        );
    }
    let prefix = ["/d", "/c", executable];
    ensure!(
        version(ui, "node.exe", &[])? == format!("v{node}")
            && version(ui, "cmd.exe", &prefix)? == pinned,
        "Use the pinned Node and {manager} versions"
    );

    for args in [install, &["run", "build:native"], &["run", "build:setup"]] {
        let args: Vec<_> = prefix.iter().chain(args).copied().collect();
        run(
            &mut command(ui, environment, "cmd.exe", &args),
            Output::Inherit,
        )?;
    }

    Ok(())
}

fn build_native_programs(
    work: &Path,
    crates: &SourceCrates,
    environment: &Environment,
    desktop: bool,
    run: &mut impl FnMut(&mut Command, Output) -> Result<Vec<u8>>,
) -> Result<()> {
    let client = work.join(&crates.client);
    let target = work.join("target");
    let cargo = |crate_path: &Path, args: &[&str], environment: &Environment| {
        cargo_release_build(crate_path, &target, environment, args)
    };

    let host = work.join(&crates.host);
    run(
        &mut cargo(
            &host,
            &["--bin", "stream-io-pair", "--bin", "stream-io-host"],
            environment,
        ),
        Output::Inherit,
    )?;
    run(
        &mut cargo(
            &client,
            &[
                "--features",
                "native-session",
                "--bin",
                "stream-io-laptop-shell",
            ],
            environment,
        ),
        Output::Inherit,
    )?;

    build_decoder(work, environment, None, run)?;
    build_encoder(work, environment, run)?;
    build_pinned_programs(work, crates, environment, desktop, run)
}

fn build_encoder(
    work: &Path,
    environment: &Environment,
    run: &mut impl FnMut(&mut Command, Output) -> Result<Vec<u8>>,
) -> Result<()> {
    let sources = work.join(VIDEO);
    let inputs = [
        sources.join("encode/main.cpp"),
        sources.join("conversion/synthetic_nv12.cpp"),
        sources.join("pattern/pattern.cpp"),
    ];
    let flags: Vec<_> = [
        "/nologo",
        "/Bv",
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
        "/Fevideo-encode.exe",
    ]
    .into_iter()
    .map(OsStr::new)
    .chain(inputs.iter().map(|path| path.as_os_str()))
    .chain(
        [
            "/link",
            "/MACHINE:X64",
            "d3d11.lib",
            "dxgi.lib",
            "dxguid.lib",
            "mfplat.lib",
            "mfuuid.lib",
            "ole32.lib",
        ]
        .into_iter()
        .map(OsStr::new),
    )
    .collect();
    run(
        &mut command(work, environment, "cl.exe", &flags),
        Output::Inherit,
    )?;

    Ok(())
}

fn build_pinned_programs(
    work: &Path,
    crates: &SourceCrates,
    environment: &Environment,
    desktop: bool,
    run: &mut impl FnMut(&mut Command, Output) -> Result<Vec<u8>>,
) -> Result<()> {
    let target = work.join("target");
    let cargo = |crate_path: &Path, args: &[&str], environment: &Environment| {
        cargo_release_build(crate_path, &target, environment, args)
    };
    let host = work.join(&crates.host);
    let client = work.join(&crates.client);
    let mut window_env = environment.clone();
    if desktop {
        ensure!(
            !environment.contains_key(OsStr::new("STREAM_IO_SYNTHETIC_KIT")),
            "Desktop requires the hardware decoders"
        );
        window_env.extend(program_pins(work, DESKTOP_PINS, |hash| {
            hash.to_ascii_uppercase()
        })?);
        let hashes: BTreeSet<_> = DESKTOP_PINS
            .iter()
            .map(|(key, _)| &window_env[OsStr::new(key)])
            .collect();
        ensure!(
            hashes.len() == DESKTOP_PINS.len(),
            "Expected distinct hardware codecs"
        );
    }
    run(
        &mut cargo(
            &client,
            &[
                "--features",
                "setup-window",
                "--bin",
                "stream-io-setup-window",
            ],
            &window_env,
        ),
        Output::Inherit,
    )?;

    let mut environment = environment.clone();
    environment.extend(program_pins(work, MOTION_PINS, |hash| hash)?);
    run(
        &mut cargo(
            &host,
            &["--features", "live-test", "--bin", "stream-io-first-run"],
            &environment,
        ),
        Output::Inherit,
    )?;
    Ok(())
}

pub fn build_decoder(
    work: &Path,
    environment: &Environment,
    profile: Option<&str>,
    run: &mut impl FnMut(&mut Command, Output) -> Result<Vec<u8>>,
) -> Result<()> {
    let source = work.join(VIDEO);
    let output = profile.unwrap_or("decode");
    let historical = source.join("decode/build_target.cmd");
    // Previously shipped source revisions have their own decoder build recipe.
    if !source.join("decode/tools/build.rs").is_file() && historical.is_file() {
        let mut args = vec![
            "/d",
            "/c",
            r"prototypes\windows-video\decode\build_target.cmd",
            output,
        ];
        args.extend(profile);
        run(
            &mut command(work, environment, "cmd.exe", &args),
            Output::Inherit,
        )?;
        return Ok(());
    }

    let build = NativeBuild::decoder(
        &source,
        &work.join(output),
        profile.map(OsStr::new),
        environment,
    )?;
    build.run(&mut |command, phase| {
        let output = match phase {
            Phase::Compile => Output::Inherit,
            Phase::Inspect => Output::Capture,
        };
        run(command, output).map(|bytes| (0, bytes))
    })?;
    Ok(())
}

fn program_pins<const N: usize>(
    work: &Path,
    pins: [(&str, &str); N],
    format: impl Fn(String) -> String,
) -> Result<Environment> {
    pins.into_iter()
        .map(|(key, name)| {
            let hash = digest(&read_program(&program_path(work, name))?);
            Ok((key.into(), format(hash).into()))
        })
        .collect()
}
