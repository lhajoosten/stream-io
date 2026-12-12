//! Public CSR in, constrained public certificates out. All issuer work happens
//! in a fresh private directory. No shell, PATH search, user-supplied command,
//! extension file, CA store, remote provider or inherited OpenSSL configuration.
use super::{Endpoints, Profile, Result, Role, create_private, read};
use ring::{
    digest::{Context, SHA256},
    rand::{SecureRandom, SystemRandom},
    signature::{ECDSA_P256_SHA256_ASN1_SIGNING, EcdsaKeyPair},
};
use std::{
    fs::{self, File},
    io::Read,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

#[cfg(windows)]
pub(super) fn installation() -> Option<PathBuf> {
    [
        r"C:\Program Files\OpenSSL\bin\openssl.exe",
        r"C:\Program Files\OpenSSL-Win64\bin\openssl.exe",
    ]
    .into_iter()
    .map(PathBuf::from)
    .find(|path| path.is_file())
}

pub(super) struct Pinned {
    pub path: PathBuf,
    // Keep write and delete sharing disabled through process creation.
    _guard: File,
}

impl Pinned {
    pub fn open(path: PathBuf, name: &str, digest: &str) -> Result<Self> {
        if digest.len() != 64 || !digest.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err("expected SHA-256".into());
        }
        let resolved = crate::local::checked(path.clone(), Some(name)).ok_or("invalid path")?;
        let mut options = File::options();
        options.read(true);
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            use windows_sys::Win32::Storage::FileSystem::FILE_SHARE_READ;
            options.share_mode(FILE_SHARE_READ);
        }
        let mut file = options.open(resolved)?;
        let mut hash = Context::new(&SHA256);
        let mut buffer = [0; 16384];
        let mut remaining = 128 * 1024 * 1024usize;
        loop {
            let count = file.read(&mut buffer)?;
            if count == 0 {
                break;
            }
            remaining = remaining.checked_sub(count).ok_or("executable too large")?;
            hash.update(&buffer[..count]);
        }
        let actual: String = hash
            .finish()
            .as_ref()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        if !actual.eq_ignore_ascii_case(digest) {
            return Err("unexpected executable".into());
        }
        Ok(Self { path, _guard: file })
    }
}

struct Scratch(PathBuf);

impl Drop for Scratch {
    fn drop(&mut self) {
        // Only a directory newly and exclusively created by this invocation.
        if !self.0.as_os_str().is_empty() {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
}

impl Scratch {
    fn new(parent: &Path) -> Result<Self> {
        let mut random = [0; 16];
        SystemRandom::new()
            .fill(&mut random)
            .map_err(|_| "randomness unavailable")?;
        let path = parent.join(format!("issuer-{:032x}", u128::from_be_bytes(random)));
        create_private(&path)?;
        Ok(Self(path))
    }

    fn finish(mut self) -> Result<()> {
        fs::remove_dir_all(&self.0)?;
        self.0.clear();
        Ok(())
    }

    fn key(&self, name: &str) -> Result<()> {
        let key =
            EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_ASN1_SIGNING, &SystemRandom::new())
                .map_err(|_| "key generation failed")?;
        fs::write(self.0.join(name), key.as_ref())?;
        Ok(())
    }

    fn run(&self, tool: &Pinned, args: &[&str], output: Stdio) -> Result<()> {
        let mut command = Command::new(&tool.path);
        command
            .current_dir(&self.0)
            .env_clear()
            .env("OPENSSL_CONF", "stream.cnf")
            .args(args)
            .stdin(Stdio::null())
            .stdout(output)
            .stderr(Stdio::null());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            use windows_sys::Win32::System::Threading::CREATE_NO_WINDOW;
            command.creation_flags(CREATE_NO_WINDOW);
        }
        let mut child = command.spawn()?;
        let deadline = Instant::now() + Duration::from_secs(8);
        loop {
            match child.try_wait() {
                Ok(Some(status)) if status.success() => return Ok(()),
                Ok(Some(_)) => return Err("credential operation failed".into()),
                Ok(None) if Instant::now() < deadline => thread::sleep(Duration::from_millis(15)),
                _ => {
                    let _ = child.kill();
                    child.wait()?;
                    return Err("credential operation interrupted".into());
                }
            }
        }
    }

    fn request(&self, tool: &Pinned, role: Role) -> Result<()> {
        fs::write(
            self.0.join("stream.cnf"),
            b"[req]\ndistinguished_name=names\n[names]\n",
        )?;
        let version = File::create_new(self.0.join("version"))?;
        self.run(tool, &["version"], version.into())?;
        if !read(&self.0, "version")?.starts_with(b"OpenSSL 3.") {
            return Err("OpenSSL 3 required".into());
        }
        self.key("identity-key.der")?;
        let subject = match role {
            Role::Host => "/CN=Stream IO gaming PC",
            Role::Laptop => "/CN=Stream IO laptop",
        };
        self.run(
            tool,
            &[
                "req",
                "-new",
                "-sha256",
                "-key",
                "identity-key.der",
                "-keyform",
                "DER",
                "-subj",
                subject,
                "-outform",
                "DER",
                "-out",
                "local.csr",
            ],
            Stdio::null(),
        )
    }

    fn sign(&self, tool: &Pinned, endpoints: Endpoints, request: &[u8]) -> Result<()> {
        self.key("issuer-key.der")?;
        self.run(
            tool,
            &[
                "req",
                "-new",
                "-x509",
                "-sha256",
                "-days",
                "7",
                "-key",
                "issuer-key.der",
                "-keyform",
                "DER",
                "-subj",
                "/CN=Stream IO pair CA",
                "-addext",
                "basicConstraints=critical,CA:TRUE,pathlen:0",
                "-addext",
                "keyUsage=critical,keyCertSign",
                "-out",
                "issuer.pem",
            ],
            Stdio::null(),
        )?;
        self.run(
            tool,
            &[
                "x509",
                "-in",
                "issuer.pem",
                "-outform",
                "DER",
                "-out",
                "root.der",
            ],
            Stdio::null(),
        )?;
        // Sign exactly the public bytes compared by the owner. Never re-open
        // the transfer file or copy extensions from a peer's request.
        fs::write(self.0.join("peer.csr"), request)?;
        for (csr, serial, purpose, ip, output) in [
            (
                "local.csr",
                "1",
                "serverAuth",
                endpoints.host.ip(),
                "identity.der",
            ),
            (
                "peer.csr",
                "2",
                "clientAuth",
                endpoints.client.into(),
                "peer.der",
            ),
        ] {
            fs::write(
                self.0.join("leaf.ext"),
                format!(
                    "basicConstraints=critical,CA:FALSE\nkeyUsage=critical,digitalSignature\nextendedKeyUsage={purpose}\nsubjectAltName=IP:{ip}\n"
                ),
            )?;
            self.run(
                tool,
                &[
                    "x509",
                    "-req",
                    "-inform",
                    "DER",
                    "-in",
                    csr,
                    "-CA",
                    "issuer.pem",
                    "-CAkey",
                    "issuer-key.der",
                    "-CAkeyform",
                    "DER",
                    "-set_serial",
                    serial,
                    "-days",
                    "7",
                    "-sha256",
                    "-extfile",
                    "leaf.ext",
                    "-copy_extensions",
                    "none",
                    "-outform",
                    "DER",
                    "-out",
                    output,
                ],
                Stdio::null(),
            )?;
        }
        Ok(())
    }
}

pub(super) fn laptop(dir: &Path, tool: &Pinned) -> Result<(Vec<u8>, Vec<u8>)> {
    let scratch = Scratch::new(dir)?;
    scratch.request(tool, Role::Laptop)?;
    let result = (
        read(&scratch.0, "identity-key.der")?,
        read(&scratch.0, "local.csr")?,
    );
    scratch.finish()?;
    Ok(result)
}

pub(super) fn host(
    dir: &Path,
    tool: &Pinned,
    endpoints: Endpoints,
    request: &[u8],
) -> Result<Profile> {
    let scratch = Scratch::new(dir)?;
    scratch.request(tool, Role::Host)?;
    scratch.sign(tool, endpoints, request)?;
    let profile = Profile {
        dir: dir.to_owned(),
        role: Role::Host,
        host: endpoints.host,
        client_ip: endpoints.client,
        root: read(&scratch.0, "root.der")?.into(),
        key: read(&scratch.0, "identity-key.der")?,
        identity: read(&scratch.0, "identity.der")?.into(),
        peer: read(&scratch.0, "peer.der")?.into(),
    };
    scratch.finish()?;
    profile.validate()?;
    Ok(profile)
}
