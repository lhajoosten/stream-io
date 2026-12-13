//! Owner-approved code pairing and local launch controls for one role.
use crate::{
    LaptopPairing, Profile, Result, Role, SavedPc, check_storage,
    policy::{self, Policy},
};
use pinned::Pinned;
use std::{
    fs::File,
    io::ErrorKind,
    net::{Ipv4Addr, SocketAddr},
    path::{Path, PathBuf},
};

#[cfg(all(test, not(windows)))]
#[path = "first_run/wizard/bluetooth.rs"]
mod bluetooth;
mod code;
#[cfg(all(windows, not(feature = "loopback-fixture")))]
mod form;
#[cfg(all(windows, not(feature = "loopback-fixture")))]
pub(crate) use form::approve_trial;
mod identity;
#[cfg(all(test, not(windows)))]
#[path = "first_run/wizard/invitation.rs"]
mod invitation;
mod pinned;
#[cfg(all(windows, not(feature = "loopback-fixture")))]
mod wizard;
#[cfg(all(windows, not(feature = "loopback-fixture")))]
pub use wizard::{home_manage, home_status, start};
#[cfg(test)]
mod tests;

const KEY: &str = "identity-key.der";

fn create_private(path: &Path) -> Result<()> {
    #[cfg(windows)]
    if !stream_io_windows::private_storage::create_private(path) {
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
            if !stream_io_windows::private_storage::owner_only(path) {
                return Err("insecure file".into());
            }
            Ok(true)
        }
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(false),
        _ => Err("invalid file".into()),
    }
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

fn write_profile(dir: &Path, profile: &Profile) -> Result<()> {
    save(dir, "host-address.txt", profile.host.to_string().as_bytes())?;
    save(
        dir,
        "client-ip.txt",
        profile.client_ip.to_string().as_bytes(),
    )?;
    save(dir, "identity.der", &profile.identity)?;
    save(dir, "peer.der", &profile.peer)?;
    save(dir, "root.der", &profile.root)?;
    save(dir, KEY, &profile.key)?;
    if Profile::load(dir, profile.role)?.binding() != profile.binding() {
        return Err("installed credentials changed".into());
    }
    Ok(())
}

struct Preparation {
    dir: PathBuf,
    role: Role,
    before: Option<Policy>,
    // Nonblocking exclusion between pairing windows only. Neither sessions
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
        Ok(Self {
            dir: dir.to_owned(),
            role,
            before: Self::prior_approval(dir, role)?,
            _editor: editor,
        })
    }

    fn prior_approval(dir: &Path, role: Role) -> Result<Option<Policy>> {
        if !matches!(
            SavedPc::for_role(dir, role).status(),
            LaptopPairing::Missing | LaptopPairing::Revoked
        ) {
            return Err("profile unavailable for replacement".into());
        }
        let before = policy::snapshot_with(dir, role, policy::LockMode::Try)?;
        if before.as_ref().is_some_and(|p| p.active) {
            return Err("revoke first".into());
        }
        Ok(before)
    }
}

// Advisory status for the home screen. Do not send profile data, peer
// identities, fingerprints or paths to the WebView. Opening the app never
// grants permission. The native trial reloads and authorizes independently.
fn pairing_status(dir: &Path, role: Role) -> &'static str {
    let peer = SavedPc::for_role(dir, role);
    match peer.status() {
        LaptopPairing::Missing | LaptopPairing::Revoked => "unpaired",
        LaptopPairing::Approved if peer.checked_here(dir) => "paired",
        LaptopPairing::Approved => "review",
        LaptopPairing::Unreadable => {
            if check_storage(dir).is_ok()
                && policy::snapshot_with(dir, role, policy::LockMode::Try)
                    .is_ok_and(|record| record.is_some_and(|p| p.active))
            {
                "review"
            } else {
                "unavailable"
            }
        }
    }
}

const WINDOW: &str = "stream-io-setup-window.exe";

fn codec(role: Role) -> &'static str {
    match role {
        Role::Host => "video-encode.exe",
        Role::Laptop => "video-decode.exe",
    }
}

// The two kits contain the same launcher and different codecs. Treat
// unreadable or malformed entries as errors, never as an absent codec.
fn installed_role(folder: &Path) -> Result<Option<Role>> {
    let present = |name| match folder.join(name).symlink_metadata() {
        Ok(meta) if meta.is_file() => Ok(true),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(false),
        _ => Err("invalid installation"),
    };
    match (present(codec(Role::Host))?, present(codec(Role::Laptop))?) {
        (true, false) if !present("stream-io-laptop-shell.exe")? => Ok(Some(Role::Host)),
        (false, true) if !present("stream-io-host.exe")? => Ok(Some(Role::Laptop)),
        (true, true) => Ok(None),
        _ => Err("missing or inconsistent installation".into()),
    }
}

// Pin both local files through process creation. The home contract has
// no profile, preset, permission, executable selection or start command.
struct Setup {
    command: std::process::Command,
    _window: Pinned,
    _codec: Pinned,
}

impl Setup {
    fn new(folder: &Path, role: Role, window_pin: &str, codec_pin: &str) -> Result<Self> {
        let window = Pinned::open(folder.join(WINDOW), WINDOW, window_pin)?;
        let codec = Pinned::open(folder.join(codec(role)), codec(role), codec_pin)?;
        let mut command = std::process::Command::new(&window.path);
        let role = if role == Role::Host { "host" } else { "laptop" };
        command
            .current_dir(folder)
            .args(["--home", role, "0"])
            .arg(&codec.path)
            .arg(codec_pin);
        Ok(Self {
            command,
            _window: window,
            _codec: codec,
        })
    }
}
