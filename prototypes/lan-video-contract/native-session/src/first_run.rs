//! Offline credential preparation for one local role. The only exchange is
//! manual copying of the named public files. A draft is never a session profile.
use crate::{
    LaptopPairing, Profile, Result, Role, SavedPc, allowed_pair, check_storage,
    enrollment::fingerprint,
    policy,
    policy::{Policy, sha256},
    read,
};
use credentials::Pinned;
use std::{
    fs::File,
    io::ErrorKind,
    net::{Ipv4Addr, SocketAddr},
    path::{Path, PathBuf},
};

mod credentials;
#[cfg(all(windows, not(feature = "loopback-fixture")))]
mod form;
#[cfg(all(windows, not(feature = "loopback-fixture")))]
mod wizard;
#[cfg(all(windows, not(feature = "loopback-fixture")))]
pub use wizard::start;
#[cfg(test)]
mod tests;

const REQUEST: &str = "laptop.csr";
const ROOT: &str = "pair-root.der";
const HOST: &str = "gaming-pc.der";
const LAPTOP: &str = "laptop.der";
const KEY: &str = "identity-key.der";

fn create_private(path: &Path) -> Result<()> {
    #[cfg(windows)]
    if !crate::private_storage::create_private(path) {
        return Err("cannot create private folder".into());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        std::fs::DirBuilder::new().mode(0o700).create(path)?;
    }
    check_storage(path)
}

fn private_directory(path: &Path) -> Result<()> {
    match path.symlink_metadata() {
        Ok(meta) if meta.is_dir() => check_storage(path),
        Err(error) if error.kind() == ErrorKind::NotFound => create_private(path),
        _ => Err("invalid private folder".into()),
    }
}

fn existing_file(path: &Path) -> Result<bool> {
    match path.symlink_metadata() {
        Ok(meta) if meta.is_file() => {
            #[cfg(windows)]
            if !crate::private_storage::owner_only(path) {
                return Err("insecure file".into());
            }
            Ok(true)
        }
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(false),
        _ => Err("invalid file".into()),
    }
}

fn checked_read(dir: &Path, name: &str) -> Result<Vec<u8>> {
    check_storage(dir)?;
    existing_file(&dir.join(name))?;
    read(dir, name)
}

fn save(dir: &Path, name: &str, data: &[u8]) -> Result<()> {
    existing_file(&dir.join(name))?;
    policy::replace(dir, &format!("{name}.new"), name, data)
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Endpoints {
    host: SocketAddr,
    client: Ipv4Addr,
}

impl Endpoints {
    fn parse(host: &str, client: &str) -> Result<Self> {
        let host = host.parse()?;
        let client = client.parse()?;
        if !allowed_pair(host, client) {
            return Err("invalid private endpoints".into());
        }
        Ok(Self { host, client })
    }

    fn save(self, dir: &Path) -> Result<()> {
        save(dir, "host-address.txt", self.host.to_string().as_bytes())?;
        save(dir, "client-ip.txt", self.client.to_string().as_bytes())
    }
}

fn write_profile(dir: &Path, profile: &Profile, prepared_key: Option<&Path>) -> Result<()> {
    Endpoints {
        host: profile.host,
        client: profile.client_ip,
    }
    .save(dir)?;
    save(dir, "identity.der", &profile.identity)?;
    save(dir, "peer.der", &profile.peer)?;
    save(dir, "root.der", &profile.root)?;
    if let Some(key) = prepared_key {
        // Move the one pending private key inside the same private profile.
        // Never keep a second key copy in the resumable draft after approval.
        existing_file(key)?;
        existing_file(&dir.join(KEY))?;
        std::fs::rename(key, dir.join(KEY))?;
    } else {
        save(dir, KEY, &profile.key)?;
    }
    if Profile::load(dir, profile.role)?.binding() != profile.binding() {
        return Err("installed credentials changed".into());
    }
    Ok(())
}

struct Preparation {
    dir: PathBuf,
    role: Role,
    before: Option<Policy>,
    pending: PathBuf,
    exchange: PathBuf,
    // Nonblocking exclusion between draft editors only. Neither sessions
    // nor revocation use this file. No policy lock is held during prompts.
    _editor: File,
}

impl Preparation {
    fn begin(dir: &Path, role: Role) -> Result<Self> {
        private_directory(dir)?;
        let lock = dir.join("first-run.lock");
        existing_file(&lock)?;
        let editor = File::options()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(lock)?;
        editor.try_lock()?;
        if !matches!(
            SavedPc::for_role(dir, role).status(),
            LaptopPairing::Missing | LaptopPairing::Revoked
        ) {
            return Err("profile unavailable for replacement".into());
        }
        let before = policy::snapshot(dir, role)?;
        if before.as_ref().is_some_and(|p| p.active) {
            return Err("revoke first".into());
        }
        let pending = dir.join("Pending");
        let exchange = dir.with_file_name("Exchange");
        private_directory(&pending)?;
        private_directory(&exchange)?;
        Ok(Self {
            dir: dir.to_owned(),
            role,
            before,
            pending,
            exchange,
            _editor: editor,
        })
    }

    // Bind every resumable file to this role and the complete prior policy,
    // including revocation history. A partial write cannot resume as a set.
    fn stamp(&self) -> Result<[u8; 32]> {
        let mut bytes = vec![self.role as u8];
        if let Some(policy) = &self.before {
            bytes.extend(sha256(&policy.encode()));
        }
        let files: &[&str] = match self.role {
            Role::Host => &["identity.der", "peer.der", "root.der"],
            Role::Laptop => &[REQUEST],
        };
        for name in [KEY, "host-address.txt", "client-ip.txt"]
            .iter()
            .chain(files)
        {
            bytes.extend(sha256(&checked_read(&self.pending, name)?));
        }
        Ok(sha256(&bytes))
    }

    fn resume(&self) -> Result<Endpoints> {
        if checked_read(&self.pending, "prepared")? != self.stamp()?
            || policy::snapshot(&self.dir, self.role)? != self.before
        {
            return Err("draft changed".into());
        }
        let text =
            |name| -> Result<_> { Ok(String::from_utf8(checked_read(&self.pending, name)?)?) };
        let endpoints = Endpoints::parse(&text("host-address.txt")?, &text("client-ip.txt")?)?;
        if self.role == Role::Host {
            Profile::load(&self.pending, self.role)?;
        }
        Ok(endpoints)
    }

    fn prepare(
        &self,
        tool: &Pinned,
        endpoints: Endpoints,
        confirm_request: impl FnOnce(&str) -> bool,
    ) -> Result<bool> {
        if policy::snapshot(&self.dir, self.role)? != self.before {
            return Err("approval changed".into());
        }
        match self.role {
            Role::Laptop => {
                let (key, request) = credentials::laptop(&self.dir, tool)?;
                endpoints.save(&self.pending)?;
                save(&self.pending, KEY, &key)?;
                save(&self.pending, REQUEST, &request)?;
            }
            Role::Host => {
                let request = checked_read(&self.exchange, REQUEST)?;
                if !confirm_request(&fingerprint(&request)) {
                    return Ok(false);
                }
                let profile = credentials::host(&self.dir, tool, endpoints, &request)?;
                write_profile(&self.pending, &profile, None)?;
            }
        }
        save(&self.pending, "prepared", &self.stamp()?)?;
        Ok(true)
    }

    fn export(&self) -> Result<Option<String>> {
        self.resume()?;
        check_storage(&self.exchange)?;
        match self.role {
            Role::Laptop => {
                let request = checked_read(&self.pending, REQUEST)?;
                save(&self.exchange, REQUEST, &request)?;
                Ok(Some(fingerprint(&request)))
            }
            Role::Host => {
                let profile = Profile::load(&self.pending, self.role)?;
                save(&self.exchange, ROOT, &profile.root)?;
                save(&self.exchange, HOST, &profile.identity)?;
                save(&self.exchange, LAPTOP, &profile.peer)?;
                Ok(None)
            }
        }
    }

    fn candidate(&self) -> Result<Profile> {
        let endpoints = self.resume()?;
        if self.role == Role::Host {
            return Profile::load(&self.pending, self.role);
        }
        let profile = Profile {
            dir: self.dir.clone(),
            role: self.role,
            host: endpoints.host,
            client_ip: endpoints.client,
            root: checked_read(&self.exchange, ROOT)?.into(),
            identity: checked_read(&self.exchange, LAPTOP)?.into(),
            peer: checked_read(&self.exchange, HOST)?.into(),
            key: checked_read(&self.pending, KEY)?,
        };
        profile.validate()?;
        Ok(profile)
    }

    fn review(&self, confirm: impl FnOnce(&str) -> bool) -> Result<bool> {
        let proposed = self.candidate()?;
        if !confirm(&format!(
            "{}\n\nApproval replaces inactive credentials on this device. Previous revocations remain in force.",
            proposed.prompt()
        )) {
            return Ok(false);
        }
        if self.candidate()?.binding() != proposed.binding() {
            return Err("credentials changed during review".into());
        }
        check_storage(&self.dir)?;
        // Refuse conflicting files before creating the permanent lock. Never
        // discard a stage left by an interrupted write to force an approval.
        for name in [
            KEY,
            "identity.der",
            "peer.der",
            "root.der",
            "host-address.txt",
            "client-ip.txt",
        ] {
            existing_file(&self.dir.join(name))?;
            if existing_file(&self.dir.join(format!("{name}.new")))? {
                return Err("interrupted credential installation".into());
            }
        }
        policy::commit_with(
            &self.dir,
            self.role,
            self.before.clone(),
            Some(&proposed),
            || write_profile(&self.dir, &proposed, Some(&self.pending.join(KEY))),
        )?;
        Ok(true)
    }
}

const WINDOW: &str = "stream-io-setup-window.exe";

fn codec(role: Role) -> &'static str {
    match role {
        Role::Host => "video-encode.exe",
        Role::Laptop => "video-decode.exe",
    }
}

// Transfer only the fixed --live launch contract to the existing native
// controls. No executable selection, profile argument, permission or preset.
struct Setup {
    command: std::process::Command,
    _window: Pinned,
    _codec: Pinned,
}

impl Setup {
    fn new(
        folder: &Path,
        role: Role,
        [adapter, window_pin, codec_pin]: [String; 3],
    ) -> Result<Self> {
        if adapter.len() > 10 || !adapter.bytes().all(|b| b.is_ascii_digit()) {
            return Err("invalid adapter".into());
        }
        let adapter: u32 = adapter.parse()?;
        let window = Pinned::open(folder.join(WINDOW), WINDOW, &window_pin)?;
        let codec = Pinned::open(folder.join(codec(role)), codec(role), &codec_pin)?;
        let mut command = std::process::Command::new(&window.path);
        let role = if role == Role::Host { "host" } else { "laptop" };
        command
            .current_dir(folder)
            .args(["--live", role])
            .arg(adapter.to_string())
            .arg(&codec.path)
            .arg(codec_pin);
        Ok(Self {
            command,
            _window: window,
            _codec: codec,
        })
    }

    fn dispatch<T>(
        mut self,
        dir: &Path,
        role: Role,
        peer: &SavedPc,
        open: impl FnOnce(&mut std::process::Command) -> Result<T>,
    ) -> Result<T> {
        let profile = Profile::load(dir, role)?;
        if !peer.checked_here(dir) {
            return Err("approval changed".into());
        }
        profile.try_authorized(|| open(&mut self.command))
    }
}
