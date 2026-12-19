use std::{
    io::{self, Read, Write},
    process::{ChildStdin, ChildStdout, Command, Stdio},
    time::Instant,
};

use rustix::event::{PollFd, PollFlags};

use crate::{
    linux_child::{OwnedChild, poll_until},
    media::{self, DECODE_TIMEOUT, FRAME_COUNT, Profile},
    transport::{reject, remaining},
};

const MAX_RECEIPT: usize = 32_768;
const PIPE_WRITE: usize = 4096;
const EARLY_TIMEOUT: &str = "no matching decoded frame while decoder stdin was open";
const DECODE_DEADLINE: &str = "software decoder deadline expired";

fn hash_command() -> Command {
    let mut command = Command::new("ffmpeg");
    command.args([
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
    ]);
    command
}

pub fn is_hash(bytes: &[u8]) -> bool {
    bytes.len() == 64
        && bytes
            .iter()
            .all(|&byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

fn hashes(receipt: &[u8]) -> io::Result<Vec<String>> {
    receipt
        .split(|&byte| byte == b'\n')
        .filter(|line| line.starts_with(b"0,"))
        .map(|line| {
            let digest = line
                .rsplit(|&byte| byte == b',')
                .next()
                .unwrap()
                .trim_ascii();
            if !is_hash(digest) {
                return Err(reject("invalid decoded frame hash"));
            }
            Ok(String::from_utf8(digest.to_vec()).unwrap())
        })
        .collect()
}

struct Decoder {
    child: OwnedChild,
    input: Option<ChildStdin>,
    output: ChildStdout,
    output_closed: bool,
    receipt: Vec<u8>,
}

impl Decoder {
    fn start(mut command: Command) -> io::Result<Self> {
        let mut child = OwnedChild::spawn(
            command
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::null()),
            false,
        )?;
        let input = child.child.stdin.take();
        let output = child.child.stdout.take().unwrap();
        Ok(Self {
            child,
            input,
            output,
            output_closed: false,
            receipt: Vec::new(),
        })
    }

    fn step(
        &mut self,
        pending: &mut &[u8],
        deadline: Instant,
        message: &'static str,
        overflow: &'static str,
    ) -> io::Result<()> {
        let input = self.input.as_mut().filter(|_| !pending.is_empty());
        let (readable, writable) = if let Some(input) = &input {
            let mut fds = [
                PollFd::new(&self.output, PollFlags::IN),
                PollFd::new(input, PollFlags::OUT),
            ];
            poll_until(&mut fds, deadline, message)?;
            (!fds[0].revents().is_empty(), !fds[1].revents().is_empty())
        } else {
            let mut fds = [PollFd::new(&self.output, PollFlags::IN)];
            poll_until(&mut fds, deadline, message)?;
            (true, false)
        };
        if readable {
            let mut block = [0; 4096];
            let count = self.output.read(&mut block)?;
            self.output_closed = count == 0;
            if self.receipt.len() + count > MAX_RECEIPT {
                return Err(reject(overflow));
            }
            self.receipt.extend_from_slice(&block[..count]);
        }
        if writable && !self.output_closed {
            // A Linux pipe accepts an entire PIPE_BUF-sized write when POLLOUT
            // indicates room. Only this process holds its writing endpoint.
            let count = input
                .unwrap()
                .write(&pending[..pending.len().min(PIPE_WRITE)])?;
            *pending = &pending[count..];
        }
        Ok(())
    }

    fn collect(
        &mut self,
        mut bytes: &[u8],
        deadline: Instant,
        failure: &'static str,
    ) -> io::Result<()> {
        while !self.output_closed {
            if bytes.is_empty() {
                self.input.take();
            }
            self.step(
                &mut bytes,
                deadline,
                DECODE_DEADLINE,
                "frame hash receipt is oversized",
            )?;
        }
        self.input.take();
        if !self.child.wait(deadline, DECODE_DEADLINE)?.success() || !bytes.is_empty() {
            return Err(reject(failure));
        }
        Ok(())
    }
}

pub fn offline_hashes(profile: Profile, bytes: &[u8]) -> io::Result<Vec<String>> {
    profile.verify(bytes)?;
    let deadline = Instant::now() + DECODE_TIMEOUT;
    let mut decoder = Decoder::start(hash_command())?;
    decoder.collect(
        bytes,
        deadline,
        "software decoder failed while producing reference hashes",
    )?;
    let reference = hashes(&decoder.receipt)?;
    if reference.len() != FRAME_COUNT {
        return Err(reject("offline reference did not report 60 frame hashes"));
    }
    Ok(reference)
}

fn matching_prefix_count(receipt: &[u8], reference: &[String]) -> io::Result<Option<usize>> {
    let Some(end) = receipt.iter().rposition(|&byte| byte == b'\n') else {
        return Ok(None);
    };
    let observed = hashes(&receipt[..end])?;
    if observed.is_empty() {
        return Ok(None);
    }
    if !reference.starts_with(&observed) {
        return Err(reject(
            "pre-EOF decoded hashes differ from offline reference",
        ));
    }
    Ok(Some(observed.len()))
}

fn validate_prefix_inputs(profile: Profile, prefix: &[u8], reference: &[String]) -> io::Result<()> {
    if prefix.len() != profile.prefix_len() {
        return Err(reject("unexpected synthetic prefix size"));
    }
    if reference.len() != FRAME_COUNT {
        return Err(reject("expected 60 reference hashes"));
    }

    Ok(())
}

fn decode_prefix<'a>(
    prefix: &'a [u8],
    reference: &[String],
    deadline: Instant,
) -> io::Result<(Decoder, &'a [u8], usize)> {
    let mut decoder = Decoder::start(hash_command())?;
    let mut pending = prefix;
    let early = loop {
        decoder.step(
            &mut pending,
            deadline,
            EARLY_TIMEOUT,
            "pre-EOF frame hash receipt is oversized",
        )?;
        if decoder.output_closed {
            return Err(reject("decoder exited before the first matching frame"));
        }
        if let Some(count) = matching_prefix_count(&decoder.receipt, reference)? {
            break count;
        }
    };
    Ok((decoder, pending, early))
}

pub fn verify_prefix(
    profile: Profile,
    prefix: &[u8],
    reference: &[String],
    finish: impl FnOnce() -> io::Result<Vec<u8>>,
) -> io::Result<usize> {
    validate_prefix_inputs(profile, prefix, reference)?;

    let deadline = Instant::now() + DECODE_TIMEOUT;
    let (mut decoder, pending, early) = decode_prefix(prefix, reference, deadline)?;

    let tail = finish()?;
    media::verify_joined(profile, prefix, &tail)?;
    remaining(
        deadline,
        "decoder deadline expired before feeding the withheld tail",
    )?;
    let mut pending = pending.to_vec();
    pending.extend_from_slice(&tail);
    decoder.collect(
        &pending,
        deadline,
        "software decoder failed after feeding withheld bytes",
    )?;
    if hashes(&decoder.receipt)? != reference {
        return Err(reject("completed decode differs from offline reference"));
    }
    Ok(early)
}

#[cfg(test)]
pub fn count_frames(bytes: &[u8]) -> io::Result<usize> {
    let mut command = Command::new("ffmpeg");
    command.args([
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
        "-f",
        "h264",
        "-i",
        "pipe:0",
        "-map",
        "0:v:0",
        "-fps_mode",
        "passthrough",
        "-progress",
        "pipe:1",
        "-f",
        "null",
        "-",
    ]);
    let deadline = Instant::now() + DECODE_TIMEOUT;
    let mut decoder = Decoder::start(command)?;
    decoder.collect(
        bytes,
        deadline,
        "software decoder failed while reporting progress",
    )?;
    let report = decoder.receipt.trim_ascii_end();
    let mut lines = report.rsplit(|&byte| byte == b'\n');
    if lines.next() != Some(b"progress=end")
        || lines.find_map(|line| line.strip_prefix(b"frame=").map(|value| value.trim_ascii()))
            != Some(b"60")
    {
        return Err(reject(
            "software decoder did not report 60 completed frames",
        ));
    }
    Ok(FRAME_COUNT)
}
