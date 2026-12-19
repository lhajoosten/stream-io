use std::{
    fs::{self, File},
    io::{self, Read},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

use ring::digest::{SHA256, digest};
use tempfile::TempDir;

use crate::process::{Worker, cargo_test, checked, error};

const CLIP: &str = "synthetic-60.h264";
const VIDEO_FILES: [(&str, usize, &str); 2] = [
    (
        CLIP,
        21_243,
        "b554078b735527a66890672ec2c45586e2554646051d1698ccd8945099d7864a",
    ),
    (
        "synthetic-60.csv",
        1_926,
        "d3438b28895849976e046f82c4798d1d40931562b10a3bc22637061299d40419",
    ),
];
const MAX_FRAME_RECEIPT: usize = 32_768;
#[cfg(windows)]
const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;

pub struct Fixture(TempDir);

impl Fixture {
    pub fn create() -> io::Result<Self> {
        let mut builder = tempfile::Builder::new();
        builder.prefix("stream-io-fixture-");
        #[cfg(unix)]
        {
            use std::{fs::Permissions, os::unix::fs::PermissionsExt};
            // This CLI runs in its own process. Set the mask before starting
            // workers so their nested test files inherit it as well.
            rustix::process::umask(rustix::fs::Mode::from_bits_truncate(0o077));
            builder.permissions(Permissions::from_mode(0o700));
        }
        let dir = builder.tempdir_in(std::path::absolute(std::env::temp_dir())?)?;
        #[cfg(windows)]
        restrict_access(dir.path())?;
        Ok(Self(dir))
    }

    pub fn path(&self) -> &Path {
        self.0.path()
    }

    pub fn remove(self) -> io::Result<()> {
        let path = self.path().to_owned();
        self.0
            .close()
            .map_err(|_| error("Fixture cleanup failed."))?;
        if path.try_exists()? {
            return Err(error("Fixture cleanup failed."));
        }
        Ok(())
    }

    pub fn certificates(&self, session: &Path) -> io::Result<()> {
        checked(
            cargo_test(session, self.path()).args([
                "--features",
                "loopback-fixture,live-test",
                "--test",
                "certificates",
                "--",
                "--ignored",
            ]),
            "disposable certificate generator",
        )
    }

    pub fn prepare_video(&self, bundle: &Path, check_decode: bool) -> io::Result<()> {
        for (name, size, pin) in VIDEO_FILES {
            let payload = pinned_file(&bundle.join(name), size, pin)?;
            fs::write(self.path().join(name), payload)?;
        }
        if check_decode {
            let hashes = offline_hashes(File::open(self.path().join(CLIP))?)?;
            fs::write(self.path().join("offline.sha256"), hashes.join("\n"))?;
        }
        Ok(())
    }
}

#[cfg(windows)]
fn restrict_access(folder: &Path) -> io::Result<()> {
    use std::{env, os::windows::fs::MetadataExt};

    if folder.symlink_metadata()?.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
        || folder.read_dir()?.next().is_some()
    {
        return Err(error("Expected an empty temporary directory."));
    }
    let mut principal = env::var_os("USERDOMAIN").ok_or_else(|| error("Missing USERDOMAIN."))?;
    principal.push("\\");
    principal.push(env::var_os("USERNAME").ok_or_else(|| error("Missing USERNAME."))?);
    principal.push(":(OI)(CI)F");
    // Reset inherited entries on the empty disposable root before granting
    // only the runner access. Create files only after both steps succeed.
    checked(
        Command::new("icacls.exe")
            .arg(folder)
            .arg("/reset")
            .stdout(Stdio::null())
            .stderr(Stdio::null()),
        "disposable ACL reset",
    )?;
    checked(
        Command::new("icacls.exe")
            .arg(folder)
            .args(["/inheritance:r", "/grant:r"])
            .arg(principal)
            .stdout(Stdio::null())
            .stderr(Stdio::null()),
        "disposable ACL restriction",
    )
}

pub fn sha256(bytes: &[u8]) -> String {
    digest(&SHA256, bytes)
        .as_ref()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn pinned_file(path: &Path, size: usize, pin: &str) -> io::Result<Vec<u8>> {
    if !path.symlink_metadata()?.is_file() {
        return Err(error("Expected a regular fixture file."));
    }
    let file = open_fixture(path)?;
    if !file.metadata()?.is_file() {
        return Err(error("Expected a regular fixture file."));
    }
    let mut payload = Vec::with_capacity(size + 1);
    file.take(size as u64 + 1).read_to_end(&mut payload)?;
    if payload.len() != size || sha256(&payload) != pin {
        return Err(error("Synthetic fixture pin mismatch."));
    }
    Ok(payload)
}

fn open_fixture(path: &Path) -> io::Result<File> {
    #[cfg(unix)]
    let file = {
        use rustix::fs::{Mode, OFlags, open};
        // A replaced symlink or FIFO must not redirect or hang the reader.
        File::from(open(
            path,
            OFlags::RDONLY | OFlags::CLOEXEC | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::NOCTTY,
            Mode::empty(),
        )?)
    };
    #[cfg(windows)]
    let file = {
        use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
        const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;
        let file = File::options()
            .read(true)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
            .open(path)?;
        if file.metadata()?.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return Err(error("Expected a regular fixture file."));
        }
        file
    };
    #[cfg(not(any(unix, windows)))]
    let file = File::open(path)?;
    Ok(file)
}

pub fn compile_codecs(session: &Path, folder: &Path, encoder: &str) -> io::Result<PathBuf> {
    let encoder = folder.join(encoder);
    checked(
        Command::new("rustc")
            .current_dir(folder)
            .args(["--edition=2024", "-Dwarnings"])
            .arg(session.join("tests/owned_pair/live_codec.rs"))
            .arg("-o")
            .arg(&encoder),
        "disposable codec compiler",
    )?;
    fs::copy(&encoder, folder.join("video-decode.exe"))?;
    Ok(encoder)
}

fn offline_hashes(input: File) -> io::Result<Vec<String>> {
    let deadline = Instant::now() + Duration::from_secs(10);
    let mut decoder = Worker::spawn(
        Command::new("ffmpeg")
            .args([
                "-nostdin",
                "-v",
                "error",
                "-xerror",
                "-hwaccel",
                "none",
                "-c:v",
                "h264",
                "-threads",
                "1",
                "-probesize",
                "2048",
                "-analyzeduration",
                "1",
                "-f",
                "h264",
                "-i",
                "pipe:0",
                "-map",
                "0:v:0",
                "-fps_mode",
                "passthrough",
                "-flush_packets",
                "1",
                "-f",
                "framehash",
                "-hash",
                "sha256",
                "pipe:1",
            ])
            .stdin(input)
            .stdout(Stdio::piped())
            .stderr(Stdio::null()),
    )?;
    let stdout = decoder.0.stdout.take().expect("piped decoder stdout");
    thread::scope(|scope| {
        let reader = scope.spawn(move || {
            let mut receipt = Vec::new();
            stdout
                .take((MAX_FRAME_RECEIPT + 1) as u64)
                .read_to_end(&mut receipt)?;
            parse_hashes(&receipt)
        });
        let status = decoder.finish(deadline, "offline software decode");
        // Close decoder stdout on error before the scoped reader is joined.
        drop(decoder);
        status?;
        reader
            .join()
            .map_err(|_| error("Software decoder receipt reader failed."))?
    })
}

fn parse_hashes(receipt: &[u8]) -> io::Result<Vec<String>> {
    if receipt.len() > MAX_FRAME_RECEIPT {
        return Err(error("Frame hash receipt is oversized."));
    }
    let receipt = std::str::from_utf8(receipt).map_err(|_| error("Invalid frame hash receipt."))?;
    let hashes = receipt
        .lines()
        .filter(|line| line.starts_with("0,"))
        .map(|line| {
            let value = line.rsplit(',').next().unwrap().trim_ascii();
            if value.len() != 64
                || !value
                    .bytes()
                    .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
            {
                return Err(error("Invalid decoded frame hash."));
            }
            Ok(value.to_owned())
        })
        .collect::<io::Result<Vec<_>>>()?;
    if hashes.len() != 60 {
        return Err(error("Offline reference did not report 60 frame hashes."));
    }
    Ok(hashes)
}
