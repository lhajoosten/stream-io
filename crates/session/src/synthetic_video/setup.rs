//! Single-use setup command. The only output sink is a local process pipe.
//! The private-LAN path always uses the existing native prompt and profile.
use super::{
    Clip, IO_TIMEOUT, Picture, PullConnection, Result, open_client, open_host, pinned, pull, send,
};
use crate::Role;
use std::{
    ffi::OsString,
    fs::File,
    io::{self, IsTerminal, Write},
    path::PathBuf,
    sync::atomic::AtomicBool,
    thread,
    time::{Duration, Instant},
};

const OPEN: &[u8; 4] = b"V610";
const LISTEN: Duration = Duration::from_secs(60);
const TRANSFER: Duration = Duration::from_secs(30);
const FRAMES: usize = 600;
const CSV_HASH: [u8; 32] = [
    0xd3, 0x43, 0x8b, 0x28, 0x89, 0x58, 0x49, 0x97, 0x6e, 0x04, 0x6f, 0x82, 0xc4, 0x79, 0x8d, 0x1d,
    0x40, 0x93, 0x15, 0x62, 0xb1, 0x0a, 0x3b, 0xc2, 0x26, 0x37, 0x06, 0x12, 0x99, 0xd4, 0x04, 0x19,
];

#[cfg(feature = "loopback-fixture")]
fn approve(_: Role, profile: Option<OsString>) -> Result<PathBuf> {
    Ok(profile.ok_or("missing disposable profile")?.into())
}

#[cfg(all(windows, not(feature = "loopback-fixture")))]
fn approve(role: Role, profile: Option<OsString>) -> Result<PathBuf> {
    use crate::desktop;
    let question = match role {
        Role::Host => {
            "Wait up to 60 seconds for the paired laptop and send 600 synthetic test pictures once? No capture, audio or input."
        }
        Role::Laptop => {
            "Receive 600 synthetic test pictures once from the paired host for the setup display? No capture, audio or input."
        }
    };
    if profile.is_some() || !desktop::confirm(question) {
        return Err("setup test declined".into());
    }
    desktop::directory()
}

#[cfg(not(any(windows, feature = "loopback-fixture")))]
fn approve(_: Role, _: Option<OsString>) -> Result<PathBuf> {
    Err("Windows required".into())
}

fn output() -> Result<File> {
    let stdout = io::stdout();
    if stdout.is_terminal() {
        return Err("expected process pipe".into());
    }
    #[cfg(windows)]
    {
        use std::os::windows::io::{AsHandle, AsRawHandle};
        use windows_sys::Win32::Storage::FileSystem::{FILE_TYPE_PIPE, GetFileType};
        // SAFETY: stdout stays live across this synchronous handle query.
        // GetFileType neither retains nor closes the borrowed handle.
        if unsafe { GetFileType(stdout.as_raw_handle() as _) } == FILE_TYPE_PIPE {
            return Ok(stdout.as_handle().try_clone_to_owned()?.into());
        }
    }
    #[cfg(unix)]
    {
        use std::os::unix::{fs::FileTypeExt, io::AsFd};
        let file = File::from(stdout.as_fd().try_clone_to_owned()?);
        if file.metadata()?.file_type().is_fifo() {
            return Ok(file);
        }
    }
    Err("expected process pipe".into())
}

fn write_picture(pipe: &mut File, picture: Picture<'_>) -> Result<()> {
    // Unbuffered writes, no queued frames. The body borrows the verified
    // receive buffer. Only the preamble carries local reference bytes.
    pipe.write_all(b"AU01")?;
    pipe.write_all(&picture.id.to_be_bytes())?;
    pipe.write_all(&picture.pts_100ns.to_be_bytes())?;
    pipe.write_all(&(picture.bytes.len() as u32).to_be_bytes())?;
    pipe.write_all(picture.bytes)?;
    Ok(())
}

fn arguments() -> Result<(Role, PathBuf, Option<OsString>)> {
    let mut args = std::env::args_os().skip(1);
    let role = match args.next().as_deref().and_then(|s| s.to_str()) {
        Some("host") => Role::Host,
        Some("laptop") => Role::Laptop,
        _ => return Err("unknown role".into()),
    };
    let bundle = PathBuf::from(args.next().ok_or("missing fixture")?);
    let profile = args.next();
    if args.next().is_some() {
        return Err("unexpected argument".into());
    }
    Ok((role, bundle, profile))
}

/// Execute only the setup CLI. The binary enforces these deadlines even
/// across blocking local file locks, diagnostics and pipe writes.
pub fn run(arm: impl Fn(Instant) -> Result<()>) -> Result<()> {
    let (role, bundle, profile) = arguments()?;
    let dir = approve(role, profile)?;
    // Bound startup after consent, including the host listener and handshake.
    arm(Instant::now()
        + if role == Role::Host {
            LISTEN
        } else {
            Duration::ZERO
        }
        + 4 * IO_TIMEOUT)?;
    let index = pinned(&bundle.join("synthetic-60.csv"), 1926, CSV_HASH)?;
    let clip = Clip::load(&bundle)?;
    let pictures = clip.pictures(FRAMES);
    if role == Role::Host {
        let (profile, mut tls, session) = open_host(&dir, LISTEN, OPEN, &mut io::stderr())?;
        tls.sock.phase(TRANSFER, IO_TIMEOUT);
        arm(tls.sock.deadline)?;
        tls.sock.tcp.set_nodelay(true)?;
        send(&profile, tls, session, pictures)?;
        eprintln!("disconnected");
        eprintln!("setup test sent 600 pictures");
        return Ok(());
    }

    receive_setup(&dir, &clip, pictures, &index, arm)
}

fn receive_setup<'a>(
    dir: &std::path::Path,
    clip: &Clip,
    pictures: impl Iterator<Item = Picture<'a>>,
    index: &[u8],
    arm: impl Fn(Instant) -> Result<()>,
) -> Result<()> {
    let mut pipe = output()?;
    let cancel = AtomicBool::new(false);
    let (profile, mut tls, session) = open_client(dir, &cancel, OPEN)?;
    tls.sock.phase(TRANSFER, IO_TIMEOUT);
    let end = tls.sock.deadline;
    let writing = || arm(end.min(Instant::now() + IO_TIMEOUT));
    writing()?;
    tls.sock.tcp.set_nodelay(true)?;
    profile.authorized(|| Ok(()))?;
    eprintln!("setup test connected");
    pipe.write_all(b"SIOVID01")?;
    pipe.write_all(index)?;
    pipe.write_all(&clip.bytes)?;
    arm(end)?;

    // Pull up to six pictures ahead of nominal presentation. After a stall
    // shift the clock forward instead of requesting the whole backlog.
    let mut start = Instant::now();
    let paced = pictures.inspect(|picture| {
        let offset = Duration::from_nanos(picture.pts_100ns * 100);
        let now = Instant::now();
        if now > start + offset {
            start = now - offset;
        }
        let delay = (start + offset)
            .duration_since(now)
            .saturating_sub(Duration::from_millis(100));
        if !delay.is_zero() {
            thread::sleep(delay);
        }
    });
    pull(
        PullConnection {
            profile: &profile,
            tls,
            session,
        },
        paced,
        &cancel,
        |picture| {
            writing()?;
            write_picture(&mut pipe, picture)?;
            arm(end)
        },
    )?;
    finish_receive(&profile, &mut pipe, writing)
}

fn finish_receive(
    profile: &super::Profile,
    pipe: &mut File,
    writing: impl Fn() -> Result<()>,
) -> Result<()> {
    // Only the authenticated DONE, TLS close_notify and TCP EOF path reaches
    // this marker. The process exits immediately after the final diagnostic.
    profile.authorized(|| Ok(()))?;
    writing()?;
    pipe.write_all(b"SIOEND01")?;
    eprintln!("setup test received 600 pictures");
    Ok(())
}
