use std::collections::{BTreeMap, BTreeSet};
use std::env;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, Result, ensure};
use first_run_kit::{
    DESKTOP_120_HEIGHTS, DESKTOP_PINS, Environment, Output, VIDEO, build_decoder,
    build_environment, build_programs, cargo_release_build, extract_sources, program_path, publish,
    read_program, require_new_destination,
};
use windows_packages::{
    CHECKSUMS, SourceCrates, TARGET, check_executable, checksums, digest, git, source_archive,
    source_crates,
};

use crate::{
    DOCS, GUI, Hashes, INVENTORY, LAUNCHER, NOTICES, Role, SETUP_INPUTS, TOOLS, contains,
    inventory, notices, payload_script, release, verify_pins,
};

pub const AUDIO: &str = "prototypes/windows-audio";
pub const INPUT: &str = "prototypes/windows-input";
const PROBE: &str = "prototypes/windows-api-probe/windows_preflight.cpp";
const ROUTING: &str = "prototypes/windows-dxgi-capture/main.cpp";
pub const DESKTOP_HELPERS: [&str; 11] = {
    let mut names = [""; 11];
    let mut index = 0;
    while index < DESKTOP_PINS.len() {
        names[index] = DESKTOP_PINS[index].1;
        index += 1;
    }
    names
};

fn command(cwd: &Path, env: &Environment, program: &str) -> Command {
    let mut command = Command::new(program);
    command.current_dir(cwd).env_clear().envs(env);
    command
}

// Check the resolved target graph, including transitive feature activation, in the
// extracted source used for the build. Cargo's feature tree includes each enabled
// feature as a separate node, even when it arrives through another dependency.
fn verify_setup_features(tree: &[u8]) -> Result<()> {
    let tree = std::str::from_utf8(tree).context("Cargo feature tree is not UTF-8")?;
    let features: BTreeSet<_> = tree
        .lines()
        .filter_map(|line| {
            let (_, feature) = line.split_once("stream-io-native-session feature \"")?;
            feature.split_once('"').map(|(name, _)| name)
        })
        .collect();
    ensure!(
        features.contains("setup-test") && features.contains("live-test"),
        "Setup window is missing required native-session features"
    );
    ensure!(
        !features.contains("loopback-fixture"),
        "Setup window unexpectedly enables native-session loopback-fixture"
    );
    Ok(())
}

fn check_setup_features(
    work: &Path,
    crates: &SourceCrates,
    env: &Environment,
    run: &mut impl FnMut(&mut Command, Output) -> Result<Vec<u8>>,
) -> Result<()> {
    let tree = run(
        command(work, env, "cargo").args([
            "tree",
            "--frozen",
            "--manifest-path",
            &format!("{}/Cargo.toml", crates.client),
            "--target",
            TARGET,
            "--no-default-features",
            "--features",
            "setup-window",
            "-e",
            "features",
            "-i",
            "stream-io-native-session",
        ]),
        Output::Capture,
    )?;
    verify_setup_features(&tree)
}

pub fn build_launcher(
    directory: &Path,
    env: &Environment,
    run: &mut impl FnMut(&mut Command, Output) -> Result<Vec<u8>>,
) -> Result<()> {
    run(
        command(directory, env, "rc.exe").args(["/nologo", "/fo", "uninstall.res", "uninstall.rc"]),
        Output::Inherit,
    )?;
    run(
        command(directory, env, "cl.exe").args([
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
            "/Feuninstall.exe",
            "uninstall.cpp",
            "uninstall.res",
            "/link",
            "/SUBSYSTEM:WINDOWS",
            "/MACHINE:X64",
            "/MANIFESTUAC:level='asInvoker' uiAccess='false'",
            "advapi32.lib",
            "user32.lib",
        ]),
        Output::Inherit,
    )?;
    Ok(())
}

fn build_video(
    work: &Path,
    env: &Environment,
    run: &mut impl FnMut(&mut Command, Output) -> Result<Vec<u8>>,
) -> Result<()> {
    let source = work.join(VIDEO);
    let mut profiles = vec![("1440".to_owned(), "/DSTREAM_IO_DESKTOP_1440=1".to_owned())];
    profiles.extend(DESKTOP_120_HEIGHTS.map(|height| {
        (
            format!("{height}-120"),
            format!("/DSTREAM_IO_DESKTOP_120={height}"),
        )
    }));
    let share = |name: &str, profile: Option<&str>| {
        let mut compiler = command(work, env, "cl.exe");
        compiler
            .args([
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
            ])
            .args(profile)
            .arg(format!("/Fe{name}"))
            .args([
                source.join("encode/share.cpp"),
                source.join("conversion/synthetic_nv12.cpp"),
                source.join("pattern/pattern.cpp"),
            ])
            .args([
                "/link",
                "/MACHINE:X64",
                "d3d11.lib",
                "dxgi.lib",
                "dxguid.lib",
                "mfplat.lib",
                "mfuuid.lib",
                "ole32.lib",
                "user32.lib",
                "gdi32.lib",
                "dwmapi.lib",
            ]);
        compiler
    };
    run(&mut share("video-share.exe", None), Output::Inherit)?;
    for (profile, define) in &profiles {
        run(
            &mut share(&format!("video-share-{profile}.exe"), Some(define)),
            Output::Inherit,
        )?;
        let target = format!("decode-{profile}");
        build_decoder(work, env, Some(&target), run)?;
    }
    Ok(())
}

pub fn build(
    work: &Path,
    crates: &SourceCrates,
    env: &Environment,
    run: &mut impl FnMut(&mut Command, Output) -> Result<Vec<u8>>,
) -> Result<()> {
    build_video(work, env, run)?;
    check_setup_features(work, crates, env, run)?;
    build_programs(work, crates, env.clone(), true, run)?;

    let cargo = |directory: &str, args: &[&str]| {
        cargo_release_build(&work.join(directory), &work.join("target"), env, args)
    };
    run(
        &mut cargo(
            &crates.host,
            &[
                "--features",
                "live-test",
                "--bin",
                "stream-io-live-test",
                "--bin",
                "stream-io-share",
            ],
        ),
        Output::Inherit,
    )?;
    run(
        &mut cargo(
            "prototypes/windows-audio/output",
            &["--bin", "stream-io-audio-output"],
        ),
        Output::Inherit,
    )?;
    run(
        &mut cargo(INPUT, &["--bin", "stream-io-input-fixture"]),
        Output::Inherit,
    )?;
    build_launcher(&work.join(TOOLS), env, run)?;

    run(
        command(work, env, "cl.exe")
            .args([
                "/nologo",
                "/Bv",
                "/std:c++20",
                "/EHsc",
                "/O2",
                "/MT",
                "/W4",
                "/WX",
                "/Fewindows_preflight.exe",
            ])
            .arg(work.join(PROBE))
            .args([
                "/link",
                "/MACHINE:X64",
                "/VERSION:0.1",
                "dxgi.lib",
                "d3d11.lib",
                "mfplat.lib",
                "ole32.lib",
            ]),
        Output::Inherit,
    )?;
    run(
        command(work, env, "cl.exe")
            .args([
                "/nologo",
                "/Bv",
                "/std:c++17",
                "/EHsc",
                "/O2",
                "/MT",
                "/W4",
                "/WX",
                "/DSTREAM_IO_ROUTING_ONLY",
                "/Fedxgi-routing.exe",
            ])
            .arg(work.join(ROUTING))
            .args(["/link", "/MACHINE:X64", "dxgi.lib"]),
        Output::Inherit,
    )?;
    Ok(())
}

fn verify_codec(name: &str, data: &[u8]) -> Result<()> {
    match name {
        "video-encode.exe" => {
            ensure!(
                contains(data, b"--live-synthetic <index> --preset "),
                "Expected motion encoder"
            );
        }
        "video-share.exe" => {
            ensure!(
                contains(data, b"--list-share-displays"),
                "Missing desktop display inventory"
            );
        }
        "dxgi-routing.exe" => {
            ensure!(
                contains(data, b"--check-host-routing")
                    && contains(data, b"scope=routing-only")
                    && !contains(data, b"--confirm-clean")
                    && !contains(data, b"D3D11CreateDevice"),
                "Expected metadata-only routing helper"
            );
        }
        name if name.starts_with("video-share-") => {
            ensure!(
                contains(data, name.as_bytes())
                    && contains(data, b"--share-display-once")
                    && contains(data, b"--share-display-session")
                    && !contains(data, b"--list-share-displays"),
                "Expected desktop encoder {name}"
            );
        }
        name if name.starts_with("video-decode") => {
            ensure!(
                contains(data, b"--live-display ") && contains(data, b"--live-display-session "),
                "Missing hardware decoder modes"
            );
            let dedicated = name.starts_with("video-decode-");
            ensure!(
                if dedicated {
                    contains(data, name.as_bytes()) && !contains(data, b"--live-synthetic")
                } else {
                    contains(data, b"--live-synthetic ")
                },
                "Unexpected hardware decoder modes in {name}"
            );
        }
        _ => {}
    }
    Ok(())
}

fn program(work: &Path, name: &str) -> PathBuf {
    match name {
        "windows_preflight.exe" | "dxgi-routing.exe" => work.join(name),
        LAUNCHER => work.join(TOOLS).join("uninstall.exe"),
        _ => program_path(work, name),
    }
}

struct Staged {
    output: PathBuf,
    manifest: Vec<u8>,
    hashes: BTreeMap<Role, Hashes>,
}

fn stage_payloads(work: &Path, notices: Vec<u8>) -> Result<BTreeMap<Role, Hashes>> {
    ensure!(
        notices.starts_with(b"Third-party notices\n") && contains(&notices, b"rustls "),
        "Missing third-party notices"
    );
    let mut docs = BTreeMap::new();
    for &(name, source) in DOCS {
        docs.insert(name, read_program(&work.join(source))?);
    }
    docs.insert(NOTICES, notices);

    let mut hashes = BTreeMap::new();
    for role in Role::ALL {
        hashes.insert(role, stage_role(work, role, &docs)?);
    }
    Ok(hashes)
}

fn stage_role(work: &Path, role: Role, docs: &BTreeMap<&str, Vec<u8>>) -> Result<Hashes> {
    let folder = work.join(role.id());
    fs::create_dir(&folder)?;
    let mut recorded = Hashes::new();
    for name in role.programs() {
        let data = read_program(&program(work, name))?;
        check_executable(name, &data, !GUI.contains(&name))?;
        verify_codec(name, &data)?;
        fs::write(folder.join(name), &data)?;
        recorded.insert(name.to_owned(), digest(&data));
    }
    for (&name, data) in docs {
        fs::write(folder.join(name), data)?;
        recorded.insert(name.to_owned(), digest(data));
    }
    verify_pins(&folder, role, &recorded)?;
    Ok(recorded)
}

fn stage(work: &Path, revision: &str, tag: &str, notices: Vec<u8>) -> Result<Staged> {
    let hashes = stage_payloads(work, notices)?;
    let output = work.join("installers");
    fs::create_dir(&output)?;
    let manifest = inventory(revision, tag, &hashes)?;
    fs::write(output.join(INVENTORY), &manifest)?;
    Ok(Staged {
        output,
        manifest,
        hashes,
    })
}

fn prepare_role(
    work: &Path,
    role: Role,
    manifest: &[u8],
    hashes: &mut BTreeMap<Role, Hashes>,
) -> Result<PathBuf> {
    let folder = work.join(role.id());
    fs::write(folder.join(INVENTORY), manifest)?;
    let mut payload = std::mem::take(hashes.get_mut(&role).context("Missing role inventory")?);
    payload.insert(INVENTORY.to_owned(), digest(manifest));
    for (name, expected) in &payload {
        ensure!(
            digest(&read_program(&folder.join(name))?) == *expected,
            "Staging mismatch in {name}"
        );
    }
    fs::write(
        folder.join("payload.iss"),
        payload_script(payload.keys().map(String::as_str)),
    )?;
    for name in SETUP_INPUTS {
        fs::write(
            folder.join(name),
            read_program(&work.join(TOOLS).join(name))?,
        )?;
    }
    Ok(folder)
}

fn compile_roles(
    work: &Path,
    tag: &str,
    compiler: &Path,
    run: &mut impl FnMut(&mut Command, Output) -> Result<Vec<u8>>,
    staged: &mut Staged,
) -> Result<Vec<(&'static str, Vec<u8>)>> {
    let mut assets = Vec::new();
    for role in Role::ALL {
        let folder = prepare_role(work, role, &staged.manifest, &mut staged.hashes)?;
        run(
            Command::new(compiler)
                .current_dir(&folder)
                .arg(format!("/DKitRole={}", role.label()))
                .arg(format!("/DKitTag={tag}"))
                .arg(path_argument("/O", &staged.output))
                .arg("installer.iss"),
            Output::Inherit,
        )?;
        let name = role.installer();
        let data = read_program(&staged.output.join(name))?;
        ensure!(data.starts_with(b"MZ"), "Invalid installer {name}");
        assets.push((name, data));
    }
    Ok(assets)
}

fn verify_outputs(output: &Path, manifest: &[u8], assets: &[(&str, Vec<u8>)]) -> Result<()> {
    let expected = BTreeSet::from([INVENTORY, Role::Host.installer(), Role::Laptop.installer()]);
    ensure!(
        entries(output)? == expected.into_iter().map(String::from).collect(),
        "Unexpected installer files"
    );
    ensure!(
        read_program(&output.join(INVENTORY))? == manifest,
        "Changed inventory"
    );
    for (name, data) in assets {
        ensure!(
            read_program(&output.join(name))? == *data,
            "Changed installer {name}"
        );
    }
    Ok(())
}

struct AssemblySource<'a> {
    work: &'a Path,
    revision: &'a str,
    tag: &'a str,
}

fn assemble(
    source: &AssemblySource<'_>,
    notices: Vec<u8>,
    compiler: &Path,
    run: &mut impl FnMut(&mut Command, Output) -> Result<Vec<u8>>,
    log: &mut impl Write,
) -> Result<PathBuf> {
    let mut staged = stage(source.work, source.revision, source.tag, notices)?;
    let assets = compile_roles(source.work, source.tag, compiler, run, &mut staged)?;
    verify_outputs(&staged.output, &staged.manifest, &assets)?;
    let output = staged.output;
    let manifest = staged.manifest;
    let assets = bundle(source.work, &output, run)?;
    let sums = checksums([(crate::SETUP, assets.as_slice())]);
    fs::write(output.join(CHECKSUMS), &sums)?;
    log.write_all(&manifest)?;
    log.write_all(&sums)?;
    writeln!(
        log,
        "{}  {INVENTORY}\n{}  {CHECKSUMS}",
        digest(&manifest),
        digest(&sums)
    )?;
    Ok(output)
}

pub fn entries(folder: &Path) -> Result<BTreeSet<String>> {
    fs::read_dir(folder)?
        .map(|entry| {
            entry?
                .file_name()
                .into_string()
                .map_err(|_| anyhow::anyhow!("Unexpected non-Unicode file name"))
        })
        .collect()
}

pub fn path_argument(prefix: &str, path: &Path) -> std::ffi::OsString {
    let mut argument = std::ffi::OsString::from(prefix);
    argument.push(path);
    argument
}

fn archive_source(
    root: &Path,
    revision: &str,
    crates: &SourceCrates,
    work: &Path,
    log: &mut impl Write,
) -> Result<()> {
    let ui = Path::new(&crates.client)
        .parent()
        .and_then(Path::to_str)
        .context("Missing laptop directory")?;
    let mut paths = vec![
        crates.host.as_str(),
        ui,
        VIDEO,
        AUDIO,
        INPUT,
        PROBE,
        ROUTING,
        "prototypes/windows-dxgi-capture/host_routing.hpp",
        "tools/windows-hardware/notices",
        "tools/windows-packages/licenses",
        "tools/windows-hardware/uninstall.cpp",
        "tools/windows-hardware/uninstall.rc",
    ];
    let setup: Vec<_> = SETUP_INPUTS
        .iter()
        .map(|name| format!("{TOOLS}/{name}"))
        .collect();
    paths.extend(DOCS.iter().map(|(_, source)| *source));
    paths.extend(setup.iter().map(String::as_str));
    extract_sources(source_archive(root, revision, &paths)?, work)?;
    for (role, directory) in [(Role::Host, &crates.host), (Role::Laptop, &crates.client)] {
        let lock = format!("{directory}/Cargo.lock");
        let blob = git(root, &["show", &format!("{revision}:{lock}")])?;
        let sha = digest(&blob);
        ensure!(
            sha == digest(&fs::read(work.join(&lock))?),
            "{} Cargo lock changed",
            role.id()
        );
        writeln!(log, "{sha}  {lock}")?;
    }
    Ok(())
}

pub struct PackageRequest<'a> {
    pub root: &'a Path,
    pub destination: &'a Path,
    pub tag: &'a str,
    pub expected_source: Option<&'a str>,
}

fn validate_package_source(request: &PackageRequest<'_>) -> Result<(String, SourceCrates)> {
    let PackageRequest {
        root,
        destination,
        tag,
        expected_source,
    } = *request;
    require_new_destination(destination)?;
    ensure!(
        git(root, &["status", "--porcelain"])?.is_empty(),
        "Use a clean checkout"
    );
    let revision = String::from_utf8(git(root, &["rev-parse", "HEAD"])?)?;
    let revision = revision.trim().to_owned();
    release::check_tag(tag, &revision)?;
    ensure!(
        expected_source.is_none_or(|value| value == revision),
        "Wrong source checkout"
    );
    let crates = source_crates(root, &revision)?;
    Ok((revision, crates))
}

pub fn package(
    request: PackageRequest<'_>,
    run: &mut impl FnMut(&mut Command, Output) -> Result<Vec<u8>>,
    log: &mut impl Write,
) -> Result<()> {
    let (revision, crates) = validate_package_source(&request)?;
    let PackageRequest {
        root,
        destination,
        tag,
        ..
    } = request;
    let revision = revision.as_str();
    writeln!(
        log,
        "Building unsigned hardware preview {tag} at {revision}"
    )?;
    log.flush()?;

    let work = tempfile::Builder::new()
        .prefix("windows-hardware-")
        .tempdir_in(
            destination
                .parent()
                .context("Expected destination parent")?,
        )?;
    let work = work.path();
    archive_source(root, revision, &crates, work, log)?;
    let environment = build_environment(env::vars_os().collect(), false);
    let compiler = notices::iscc()?;
    build(work, &crates, &environment, run)?;
    let notices = notices::notices(work, &crates, &environment, &compiler, run)?;
    let source = AssemblySource {
        work,
        revision,
        tag,
    };
    let output = assemble(&source, notices, &compiler, run, log)?;

    ensure!(
        git(root, &["rev-parse", "HEAD"])?.trim_ascii() == revision.as_bytes()
            && git(root, &["status", "--porcelain"])?.is_empty(),
        "Checkout changed during build"
    );
    require_new_destination(destination)?;
    publish(&output, destination)
}

#[cfg(test)]
#[path = "build_tests.rs"]
mod tests;

fn bundle(
    work: &Path,
    output: &Path,
    run: &mut impl FnMut(&mut Command, Output) -> Result<Vec<u8>>,
) -> Result<Vec<u8>> {
    let source = work.join(TOOLS);
    // The role picker belongs to the pinned packaging tool, including for older role payloads.
    fs::write(source.join("setup.cpp"), include_bytes!("../setup.cpp"))?;
    fs::write(source.join("setup.rc"), include_bytes!("../setup.rc"))?;
    for role in Role::ALL {
        fs::rename(output.join(role.installer()), source.join(role.installer()))?;
    }
    run(
        Command::new("rc.exe").current_dir(&source).args([
            "/nologo",
            "/fo",
            "setup.res",
            "setup.rc",
        ]),
        Output::Inherit,
    )?;
    run(
        Command::new("cl.exe").current_dir(&source).args([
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
            "/FeStream-IO-Setup.exe",
            "setup.cpp",
            "setup.res",
            "/link",
            "/SUBSYSTEM:WINDOWS",
            // Only the EXE ships. Windows must resolve TaskDialogIndirect against
            // Common Controls v6 before it can enter even the silent install path.
            "/MANIFEST:EMBED",
            "/MANIFESTDEPENDENCY:type='win32' name='Microsoft.Windows.Common-Controls' \
             version='6.0.0.0' processorArchitecture='*' publicKeyToken='6595b64144ccf1df' language='*'",
            "/MACHINE:X64",
            "/MANIFESTUAC:level='asInvoker' uiAccess='false'",
            "user32.lib",
            "ole32.lib",
            "comctl32.lib",
        ]),
        Output::Inherit,
    )?;
    let data = read_program(&source.join(crate::SETUP))?;
    ensure!(data.starts_with(b"MZ"), "Invalid combined installer");
    fs::write(output.join(crate::SETUP), &data)?;
    Ok(data)
}
