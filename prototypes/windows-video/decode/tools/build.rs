use std::collections::BTreeMap;
use std::ffi::{OsStr, OsString};
use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{self, Path, PathBuf};
use std::process::Command;

pub type Environment = BTreeMap<OsString, OsString>;

const TOOLCHAIN: &str =
    "Initialize an x64-host x64-target MSVC 14.44 environment with Windows SDK 10.0.26100.0.";
const KIT: &str = "STREAM_IO_SYNTHETIC_KIT";
const DECODER_INPUTS: &[&str] = &[
    "decode/main.cpp",
    "conversion/synthetic_nv12.cpp",
    "pattern/pattern.cpp",
    "fixture_index.cpp",
];
const DECODER_LIBS: &[&str] = &[
    "d3d11.lib",
    "dxgi.lib",
    "dxguid.lib",
    "mfplat.lib",
    "mfuuid.lib",
    "wmcodecdspuuid.lib",
    "ole32.lib",
    "bcrypt.lib",
    "user32.lib",
    "gdi32.lib",
];

fn variable<'a>(environment: &'a Environment, name: &str) -> Option<&'a OsStr> {
    environment.iter().find_map(|(key, value)| {
        key.eq_ignore_ascii_case(OsStr::new(name))
            .then_some(value.as_os_str())
    })
}

fn invalid(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, message)
}

struct NativeTarget {
    name: &'static str,
    compiler_version: Option<&'static str>,
    executable: &'static str,
    define: Option<&'static str>,
    inputs: &'static [&'static str],
    libraries: &'static [&'static str],
    inspector_flag: &'static str,
    receipt: &'static str,
}

impl NativeTarget {
    fn decoder(profile: Option<&OsStr>, kit: Option<&OsStr>) -> io::Result<Self> {
        let profile = profile.unwrap_or_default();
        let kit = kit.filter(|value| !value.is_empty());
        if kit.is_some_and(|value| value != "1") {
            return Err(invalid("Use STREAM_IO_SYNTHETIC_KIT=1 or leave it unset."));
        }
        if kit.is_some() && !profile.is_empty() {
            return Err(invalid(
                "The synthetic kit requires the default decoder profile.",
            ));
        }
        let (executable, define) = match profile.to_str() {
            Some("") => ("video-decode.exe", kit.map(|_| "/DSTREAM_IO_SYNTHETIC_KIT")),
            Some("decode-1440") => ("video-decode-1440.exe", Some("/DSTREAM_IO_DESKTOP_1440=1")),
            Some("decode-1440-120") => (
                "video-decode-1440-120.exe",
                Some("/DSTREAM_IO_DESKTOP_120=1440"),
            ),
            Some("decode-1600-120") => (
                "video-decode-1600-120.exe",
                Some("/DSTREAM_IO_DESKTOP_120=1600"),
            ),
            Some("decode-1800-120") => (
                "video-decode-1800-120.exe",
                Some("/DSTREAM_IO_DESKTOP_120=1800"),
            ),
            _ => return Err(invalid("Unknown decoder profile.")),
        };
        Ok(Self {
            name: "decode",
            compiler_version: Some("/Bv"),
            executable,
            define,
            inputs: DECODER_INPUTS,
            libraries: DECODER_LIBS,
            inspector_flag: "/headers",
            receipt: "headers.txt",
        })
    }

    fn inbox() -> Self {
        Self {
            name: "inbox-h264",
            compiler_version: None,
            executable: "pattern-mf-software-four.exe",
            define: None,
            inputs: &["inbox-h264/main.cpp", "pattern/pattern.cpp"],
            libraries: &["mfplat.lib", "mf.lib", "mfuuid.lib", "ole32.lib"],
            inspector_flag: "/imports",
            receipt: "imports.txt",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    Compile,
    Inspect,
}

pub struct NativeBuild {
    output: PathBuf,
    compile: Command,
    inspect: Command,
    target: NativeTarget,
}

fn validate_toolchain(environment: &Environment) -> io::Result<(&str, &OsStr, PathBuf, PathBuf)> {
    let toolchain = || invalid(TOOLCHAIN);
    let x64 = |name| {
        variable(environment, name)
            .is_some_and(|value| value.eq_ignore_ascii_case(OsStr::new("x64")))
    };
    let version = variable(environment, "VCToolsVersion")
        .and_then(OsStr::to_str)
        .filter(|value| value.starts_with("14.44."))
        .ok_or_else(toolchain)?;
    let sdk = variable(environment, "WindowsSDKVersion")
        .filter(|value| *value == "10.0.26100.0\\")
        .ok_or_else(toolchain)?;
    if !x64("VSCMD_ARG_HOST_ARCH") || !x64("VSCMD_ARG_TGT_ARCH") {
        return Err(toolchain());
    }
    let compiler = Path::new(variable(environment, "VCToolsInstallDir").ok_or_else(toolchain)?);
    if !compiler.is_absolute() {
        return Err(toolchain());
    }
    let compiler = compiler.join("bin/Hostx64/x64");
    let cl = compiler.join("cl.exe");
    let dumpbin = compiler.join("dumpbin.exe");
    if !cl.is_file() || !dumpbin.is_file() {
        return Err(toolchain());
    }
    Ok((version, sdk, cl, dumpbin))
}

impl NativeBuild {
    pub fn decoder(
        source: &Path,
        output: &Path,
        profile: Option<&OsStr>,
        environment: &Environment,
    ) -> io::Result<Self> {
        let target = NativeTarget::decoder(profile, variable(environment, KIT))?;
        Self::new(source, output, target, environment)
    }

    pub fn inbox(source: &Path, output: &Path, environment: &Environment) -> io::Result<Self> {
        Self::new(source, output, NativeTarget::inbox(), environment)
    }

    fn new(
        source: &Path,
        output: &Path,
        target: NativeTarget,
        environment: &Environment,
    ) -> io::Result<Self> {
        let (version, sdk, cl, dumpbin) = validate_toolchain(environment)?;
        if output.as_os_str().is_empty() {
            return Err(invalid("Use a new native build directory."));
        }
        let output = path::absolute(output)?;
        let source = path::absolute(source)?;
        let inputs: Vec<_> = target.inputs.iter().map(|name| source.join(name)).collect();
        if let Some(missing) = inputs.iter().find(|input| !input.is_file()) {
            return Err(invalid(&format!(
                "Missing native source {}",
                missing.display()
            )));
        }

        let command = |program: &Path| {
            let mut command = Command::new(program);
            command
                .current_dir(&output)
                .env_clear()
                .envs(environment.iter().filter(|(key, _)| {
                    !["CL", "_CL_", "LINK", "_LINK_"]
                        .iter()
                        .any(|name| key.eq_ignore_ascii_case(OsStr::new(name)))
                }));
            command
        };
        let mut compile = command(&cl);
        compile
            .arg("/nologo")
            .args(target.compiler_version)
            .args([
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
            .args(target.define)
            .arg(format!("/Fe{}", target.executable))
            .args(inputs)
            .args(["/link", "/MACHINE:X64"])
            .args(target.libraries);
        let mut inspect = command(&dumpbin);
        inspect.args([target.inspector_flag, target.executable]);

        let parent = output
            .parent()
            .ok_or_else(|| invalid("Use a new native build directory."))?;
        fs::create_dir_all(parent)?;
        fs::create_dir(&output).map_err(|error| {
            if error.kind() == io::ErrorKind::AlreadyExists {
                io::Error::new(error.kind(), "Use a new native build directory.")
            } else {
                error
            }
        })?;
        println!(
            "target={} MSVC {version} / Windows SDK {}",
            target.name,
            sdk.to_string_lossy()
        );
        Ok(Self {
            output,
            compile,
            inspect,
            target,
        })
    }

    pub fn executable(&self) -> PathBuf {
        self.output.join(self.target.executable)
    }

    pub fn run<E: From<io::Error>>(
        mut self,
        run: &mut impl FnMut(&mut Command, Phase) -> Result<(i32, Vec<u8>), E>,
    ) -> Result<i32, E> {
        let (status, _) = run(&mut self.compile, Phase::Compile)?;
        println!("target={} compile_exit={status}", self.target.name);
        if status != 0 {
            return Ok(status);
        }
        let mut receipt = File::options()
            .write(true)
            .create_new(true)
            .open(self.output.join(self.target.receipt))?;
        let (status, bytes) = run(&mut self.inspect, Phase::Inspect)?;
        receipt.write_all(&bytes)?;
        Ok(i32::from(status != 0))
    }
}

pub fn run_command(command: &mut Command, phase: Phase) -> io::Result<(i32, Vec<u8>)> {
    match phase {
        Phase::Compile => Ok((command.status()?.code().unwrap_or(1), Vec::new())),
        Phase::Inspect => {
            let output = command.stderr(std::process::Stdio::inherit()).output()?;
            Ok((output.status.code().unwrap_or(1), output.stdout))
        }
    }
}

#[cfg(test)]
#[path = "build_tests.rs"]
mod tests;
