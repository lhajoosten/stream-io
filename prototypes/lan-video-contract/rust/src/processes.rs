use std::{
    env,
    ffi::{OsStr, OsString},
    fs,
    io::{self, Read, Write},
    os::{
        fd::AsFd,
        unix::{
            ffi::{OsStrExt, OsStringExt},
            fs::MetadataExt,
        },
    },
    path::Path,
    process::{ChildStdin, ChildStdout, Command, ExitCode, Stdio},
    time::{Duration, Instant},
};

use rustix::{
    event::{PollFd, PollFlags},
    process::getppid,
};
use rustls::pki_types::CertificateDer;
use serde_json::{Value, json};
use zeroize::Zeroizing;

use crate::{
    decoder::{is_hash, offline_hashes, verify_prefix},
    linux_child::{OwnedChild, poll_until},
    media::{self, DECODE_TIMEOUT, FRAME_COUNT, HD},
    transport::{self, Identities, Identity, Pin, TIMEOUT, reject},
};

const WORKER_TIME: Duration = Duration::from_secs(20);
const MAX_RECORD: usize = 1024;
const MAX_IDENTITY_PART: usize = 1024;
const GATE: &[u8] = b"release-tail\n";
const USAGE: &str = "usage: run-staged-processes [-h] --fixture-dir FIXTURE_DIR";

struct Events {
    stream: ChildStdout,
    pending: Vec<u8>,
}

impl Events {
    fn new(child: &mut OwnedChild) -> Self {
        Self {
            stream: child.child.stdout.take().unwrap(),
            pending: Vec::new(),
        }
    }

    fn read(&mut self, deadline: Instant) -> io::Result<Value> {
        loop {
            if let Some(end) = self.pending.iter().position(|&byte| byte == b'\n') {
                let record: Value = serde_json::from_slice(&self.pending[..end])
                    .map_err(|_| reject("invalid worker control record"))?;
                self.pending.drain(..=end);
                if !record.is_object() {
                    return Err(reject("invalid worker control record"));
                }
                return Ok(record);
            }
            poll_until(
                &mut [PollFd::new(&self.stream, PollFlags::IN)],
                deadline,
                "worker deadline expired",
            )?;
            let mut chunk = [0; MAX_RECORD];
            let count = self.stream.read(&mut chunk)?;
            if count == 0 {
                return Err(reject("worker quit before a complete receipt"));
            }
            if self.pending.len() + count > MAX_RECORD {
                return Err(reject("worker control output exceeded its limit"));
            }
            self.pending.extend_from_slice(&chunk[..count]);
        }
    }
}

fn send_identity(
    input: &mut ChildStdin,
    root: &CertificateDer<'_>,
    own: &Identity,
    peer_pin: Pin,
) -> io::Result<()> {
    for part in [
        root.as_ref(),
        own.cert.as_ref(),
        own.key.as_slice(),
        peer_pin.as_slice(),
    ] {
        if part.len() > MAX_IDENTITY_PART {
            return Err(reject("invalid disposable worker identity"));
        }
        input.write_all(&(part.len() as u16).to_be_bytes())?;
        input.write_all(part)?;
    }
    Ok(())
}

fn read_identity(input: &mut impl Read) -> io::Result<(CertificateDer<'static>, Identity, Pin)> {
    fn read_part(input: &mut impl Read) -> io::Result<Vec<u8>> {
        let mut length = [0; 2];
        input.read_exact(&mut length)?;
        let length = usize::from(u16::from_be_bytes(length));
        if length == 0 || length > MAX_IDENTITY_PART {
            return Err(reject("invalid disposable worker identity"));
        }
        let mut part = vec![0; length];
        input.read_exact(&mut part)?;
        Ok(part)
    }
    let root = read_part(input)?.into();
    let cert = read_part(input)?.into();
    let key = Zeroizing::new(read_part(input)?);
    let pin = read_part(input)?
        .try_into()
        .map_err(|_| reject("invalid disposable worker pin"))?;
    Ok((root, Identity { cert, key }, pin))
}

struct WorkerCredentials<'a> {
    root: &'a CertificateDer<'a>,
    own: &'a Identity,
    peer: &'a Identity,
}

fn spawn_worker(
    role: &str,
    folder: &Path,
    port: u16,
    credentials: WorkerCredentials<'_>,
) -> io::Result<OwnedChild> {
    let mut command = Command::new(env::current_exe()?);
    command
        .args([
            OsStr::new("--_worker"),
            OsStr::new(role),
            folder.as_os_str(),
        ])
        .arg(port.to_string())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped());
    let mut worker = OwnedChild::spawn(&mut command, true)?;
    send_identity(
        worker.child.stdin.as_mut().unwrap(),
        credentials.root,
        credentials.own,
        credentials.peer.pin(),
    )?;
    Ok(worker)
}

fn after_fixture_pin<T>(folder: &Path, start: impl FnOnce() -> io::Result<T>) -> io::Result<T> {
    HD.load(folder)?;
    start()
}

fn run(folder: &Path) -> io::Result<Value> {
    after_fixture_pin(folder, || supervise(folder))
}

fn sender_port(events: &mut Events, sender_pid: u32, deadline: Instant) -> io::Result<u16> {
    let ready = events.read(deadline)?;
    let port = ready["port"]
        .as_u64()
        .and_then(|value| u16::try_from(value).ok())
        .filter(|&value| value != 0)
        .ok_or_else(|| reject("unexpected sender readiness receipt"))?;
    if ready != json!({"event": "ready", "pid": sender_pid, "port": port}) {
        return Err(reject("unexpected sender readiness receipt"));
    }

    Ok(port)
}

fn first_frame(events: &mut Events, receiver_pid: u32, deadline: Instant) -> io::Result<String> {
    let first = events.read(deadline)?;
    let digest = first["sha256"]
        .as_str()
        .filter(|hash| is_hash(hash.as_bytes()))
        .ok_or_else(|| reject("unexpected first frame receipt"))?;
    if first != json!({"event": "first_frame", "pid": receiver_pid, "sha256": digest}) {
        return Err(reject("unexpected first frame receipt"));
    }
    Ok(digest.to_owned())
}

fn verified_frames(events: &mut Events, receiver_pid: u32, deadline: Instant) -> io::Result<u64> {
    let finished = events.read(deadline)?;
    let early = finished["early_frames"]
        .as_u64()
        .filter(|count| (1..=FRAME_COUNT as u64).contains(count))
        .ok_or_else(|| reject("unexpected frame verification receipt"))?;
    if finished
        != json!({"event": "verified", "pid": receiver_pid, "frames": FRAME_COUNT, "early_frames": early, "tls": "1.3"})
    {
        return Err(reject("unexpected frame verification receipt"));
    }
    Ok(early)
}

fn finish_workers(
    sent: &mut Events,
    sender: &mut OwnedChild,
    receiver: &mut OwnedChild,
    deadline: Instant,
) -> io::Result<()> {
    let sender_pid = sender.child.id();
    let receiver_pid = receiver.child.id();
    if sent.read(deadline)? != json!({"event": "sent", "pid": sender_pid, "tls": "1.3"}) {
        return Err(reject("unexpected sender completion receipt"));
    }
    for worker in [sender, receiver] {
        if !worker.wait(deadline, "worker deadline expired")?.success() {
            return Err(reject("worker failed"));
        }
    }
    let supervisor_pid = std::process::id();
    if sender_pid == receiver_pid || sender_pid == supervisor_pid || receiver_pid == supervisor_pid
    {
        return Err(reject("worker roles did not have distinct processes"));
    }

    Ok(())
}

fn supervise(folder: &Path) -> io::Result<Value> {
    let ids = Identities::generate()?;
    let deadline = Instant::now() + WORKER_TIME;
    let mut sender = spawn_worker(
        "sender",
        folder,
        0,
        WorkerCredentials {
            root: &ids.root,
            own: &ids.host,
            peer: &ids.laptop,
        },
    )?;
    let sender_pid = sender.child.id();
    let mut sent = Events::new(&mut sender);
    let port = sender_port(&mut sent, sender_pid, deadline)?;

    let mut receiver = spawn_worker(
        "receiver",
        folder,
        port,
        WorkerCredentials {
            root: &ids.root,
            own: &ids.laptop,
            peer: &ids.host,
        },
    )?;
    receiver.child.stdin.take();
    let receiver_pid = receiver.child.id();
    let mut received = Events::new(&mut receiver);
    let digest = first_frame(&mut received, receiver_pid, deadline)?;
    sender.child.stdin.take().unwrap().write_all(GATE)?;

    let early = verified_frames(&mut received, receiver_pid, deadline)?;
    finish_workers(&mut sent, &mut sender, &mut receiver, deadline)?;

    Ok(json!({
        "scenario": "synthetic-1080p60-staged-loopback",
        "sender_pid": sender_pid, "receiver_pid": receiver_pid,
        "tls": "1.3", "gate": "local-test-ipc",
        "fixture_sha256": HD.sha256, "first_frame_sha256": digest,
        "verified_before_tail": early, "matching_frames": FRAME_COUNT,
    }))
}

fn emit(fields: Value) -> io::Result<()> {
    let mut output = io::stdout().lock();
    writeln!(output, "{fields}")?;
    output.flush()
}

fn verify_supervisor() -> io::Result<()> {
    let parent = getppid().ok_or_else(|| reject("missing worker supervisor"))?;
    let command = fs::metadata(env::current_exe()?)?;
    let supervisor = fs::metadata(format!("/proc/{}/exe", parent.as_raw_pid()))?;
    if (command.dev(), command.ino()) != (supervisor.dev(), supervisor.ino()) {
        return Err(reject(
            "expected the replay supervisor to launch this worker",
        ));
    }

    Ok(())
}

fn run_worker(role: &str, folder: &Path, port: u16) -> io::Result<()> {
    // Hidden worker mode accepts only the parent supervisor's private IPC.
    // Identity files, identity environment variables and address arguments
    // are absent from this entry point.
    verify_supervisor()?;

    let sending = match (role, port) {
        ("sender", 0) => true,
        ("receiver", 1..=u16::MAX) => false,
        _ => return Err(reject("unknown worker role or invalid loopback port")),
    };
    let fixture = HD.load(folder)?;
    let mut input = fs::File::from(io::stdin().as_fd().try_clone_to_owned()?);
    let (root, own, peer_pin) = read_identity(&mut input)?;
    let pid = std::process::id();

    let context = WorkerContext {
        root,
        own,
        peer_pin,
        fixture,
        pid,
    };
    if sending {
        run_sender(input, context)
    } else {
        run_receiver(port, context)
    }
}

struct WorkerContext {
    root: CertificateDer<'static>,
    own: Identity,
    peer_pin: Pin,
    fixture: Vec<u8>,
    pid: u32,
}

fn run_sender(mut input: fs::File, context: WorkerContext) -> io::Result<()> {
    let WorkerContext {
        root,
        own,
        peer_pin,
        fixture,
        pid,
    } = context;
    let config = transport::server_config(root, &own)?;
    let listener = transport::listen()?;
    emit(json!({"event": "ready", "pid": pid, "port": transport::port(&listener)?}))?;
    let mut tls = transport::accept(&listener, config, &peer_pin)?;
    media::send_staged(&mut tls, HD, &fixture, || {
        poll_until(
            &mut [PollFd::new(&input, PollFlags::IN)],
            Instant::now() + TIMEOUT + DECODE_TIMEOUT,
            "sender never received the local test gate",
        )?;
        let mut bytes = [0; GATE.len() + 1];
        let count = input.read(&mut bytes)?;
        if &bytes[..count] != GATE {
            return Err(reject("invalid local test gate"));
        }
        Ok(())
    })?;
    emit(json!({"event": "sent", "pid": pid, "tls": "1.3"}))
}

fn run_receiver(port: u16, context: WorkerContext) -> io::Result<()> {
    let WorkerContext {
        root,
        own,
        peer_pin,
        fixture,
        pid,
    } = context;
    let config = transport::client_config(root, Some(&own))?;
    let reference = offline_hashes(HD, &fixture)?;
    let prefix_pin = HD.prefix_digest(&fixture)?;
    let mut tls = transport::connect(port, config, &peer_pin)?;
    let early = media::receive_staged(
        &mut tls,
        HD,
        prefix_pin,
        |prefix, finish| verify_prefix(HD, prefix, &reference, finish),
        || emit(json!({"event": "first_frame", "pid": pid, "sha256": reference[0]})),
    )?;
    emit(
        json!({"event": "verified", "pid": pid, "frames": FRAME_COUNT, "early_frames": early, "tls": "1.3"}),
    )
}

fn worker_from_args(role: &OsStr, folder: &Path, port: &OsStr) -> io::Result<()> {
    let role = role.to_str().ok_or_else(|| reject("unknown worker role"))?;
    let port = port
        .to_str()
        .and_then(|port| port.parse().ok())
        .ok_or_else(|| reject("invalid loopback port"))?;
    run_worker(role, folder, port)
}

fn report(result: io::Result<()>) -> ExitCode {
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("staged replay: {error}");
            ExitCode::FAILURE
        }
    }
}

fn report_fixture(folder: &Path) -> ExitCode {
    report(run(folder).and_then(|receipt| writeln!(io::stdout().lock(), "{receipt}")))
}

fn usage_error(message: &str) -> ExitCode {
    eprintln!("{USAGE}\nrun-staged-processes: error: {message}");
    ExitCode::from(2)
}

pub fn main() -> ExitCode {
    let args: Vec<OsString> = env::args_os().skip(1).collect();
    match args.as_slice() {
        [option, role, folder, port] if option == "--_worker" => {
            report(worker_from_args(role, Path::new(folder), port))
        }
        args => public_cli(args),
    }
}

fn public_cli(args: &[OsString]) -> ExitCode {
    match args {
        [help] if help == "-h" || help == "--help" => {
            println!(
                "{USAGE}\n\nRun one pinned 1080p60 staged software replay across two Linux processes.\n\noptions:\n  -h, --help            show this help message and exit\n  --fixture-dir FIXTURE_DIR"
            );
            ExitCode::SUCCESS
        }
        [option, folder] if option == "--fixture-dir" && !folder.as_bytes().starts_with(b"-") => {
            report_fixture(Path::new(folder))
        }
        [option] if option.as_bytes().starts_with(b"--fixture-dir=") => {
            let folder = OsString::from_vec(option.as_bytes()[b"--fixture-dir=".len()..].to_vec());
            report_fixture(Path::new(&folder))
        }
        [option, ..] if option == "--fixture-dir" => {
            usage_error("argument --fixture-dir: expected one argument")
        }
        _ => usage_error("the following arguments are required: --fixture-dir"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{os::unix::process::ExitStatusExt, time::Duration};

    #[test]
    fn test_worker_stall_is_stopped_and_reaped() {
        let mut child = OwnedChild::spawn(
            Command::new("/usr/bin/sleep")
                .arg("30")
                .stdout(Stdio::piped()),
            true,
        )
        .unwrap();
        let pid = rustix::process::Pid::from_child(&child.child);
        let mut events = Events::new(&mut child);
        let failure = events
            .read(Instant::now() + Duration::from_millis(100))
            .unwrap_err();
        assert_eq!(failure.to_string(), "worker deadline expired");
        drop(child);
        let reaped = rustix::process::waitpid(Some(pid), rustix::process::WaitOptions::NOHANG);
        assert!(matches!(reaped, Err(rustix::io::Errno::CHILD)));
    }

    #[test]
    fn test_worker_rejects_oversized_control_output() {
        let mut child = OwnedChild::spawn(
            Command::new("/usr/bin/head")
                .args(["-c", "1025", "/dev/zero"])
                .stdout(Stdio::piped()),
            true,
        )
        .unwrap();
        let mut events = Events::new(&mut child);
        let failure = events
            .read(Instant::now() + Duration::from_secs(2))
            .unwrap_err();
        assert_eq!(
            failure.to_string(),
            "worker control output exceeded its limit"
        );
        assert!(
            child
                .wait(
                    Instant::now() + Duration::from_secs(2),
                    "worker deadline expired"
                )
                .unwrap()
                .signal()
                .is_none()
        );
    }

    #[test]
    fn test_bad_fixture_does_not_prepare_test_identities_or_launch_workers() {
        let folder = tempfile::tempdir().unwrap();
        fs::write(folder.path().join(HD.filename), b"not the pinned fixture").unwrap();
        let failure =
            after_fixture_pin::<()>(folder.path(), || panic!("unexpected worker startup"))
                .unwrap_err();
        assert_eq!(
            failure.to_string(),
            "synthetic replay fixture size or digest mismatch"
        );
    }
}
