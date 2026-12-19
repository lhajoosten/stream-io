use super::{
    Trial,
    diagnostics::{Decoder, Receipt, Receiver},
    report::{Reason, Report},
};
use std::{
    io::{self, BufRead, BufReader, Read},
    process::{Child, Command, Stdio},
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

const POLL: Duration = Duration::from_millis(20);
const CLEANUP: Duration = Duration::from_secs(2);

fn drain<T: Receipt>(stream: impl Read, mut receipt: T, observe: impl Fn(&T)) -> Option<T> {
    let mut input = BufReader::new(stream);
    let mut remaining = 4 * 1024 * 1024usize;
    let mut line = Vec::new();
    loop {
        line.clear();
        let size = (&mut input).take(4096).read_until(b'\n', &mut line).ok()?;
        if size == 0 {
            return Some(receipt);
        }
        remaining = remaining.checked_sub(size)?;
        let line = line.strip_suffix(b"\n")?;
        receipt.line(line.strip_suffix(b"\r").unwrap_or(line))?;
        observe(&receipt);
    }
}

#[derive(Default)]
struct Job<T> {
    child: Option<Child>,
    reader: Option<JoinHandle<Option<T>>>,
    receipt: Option<T>,
}

impl<T: Receipt + Send + 'static> Job<T> {
    fn start<R: Read + Send + 'static>(
        &mut self,
        mut command: Command,
        take_stream: impl FnOnce(&mut Child) -> Option<R>,
        receipt: T,
        observe: impl Fn(&T) + Send + 'static,
    ) -> Result<(), Reason> {
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            use windows_sys::Win32::System::Threading::CREATE_NEW_PROCESS_GROUP;
            // Keep Ctrl+C with the supervisor, including during partial launch.
            command.creation_flags(CREATE_NEW_PROCESS_GROUP);
        }
        let child = self
            .child
            .insert(command.spawn().map_err(|_| Reason::Launch)?);
        let stream = take_stream(child).ok_or(Reason::Launch)?;
        self.reader = Some(
            thread::Builder::new()
                .spawn(move || drain(stream, receipt, observe))
                .map_err(|_| Reason::Launch)?,
        );
        // Drop the command here so the parent retains neither media handle.
        Ok(())
    }

    fn collect(&mut self) -> bool {
        if self.reader.as_ref().is_some_and(|r| !r.is_finished()) {
            return false;
        }
        if let Some(reader) = self.reader.take() {
            self.receipt = reader.join().ok().flatten();
        }
        true
    }

    fn poll(&mut self, failed: Reason) -> Result<bool, Reason> {
        let status = self
            .child
            .as_mut()
            .ok_or(Reason::Launch)?
            .try_wait()
            .map_err(|_| failed)?;
        let drained = self.collect();
        if drained && self.receipt.is_none() {
            return Err(Reason::Invalid);
        }
        if status.is_some_and(|s| !s.success()) {
            return Err(failed);
        }
        if status.is_none() || !drained {
            return Ok(false);
        }
        if !self.receipt.as_ref().is_some_and(Receipt::complete) {
            return Err(Reason::Missing);
        }
        Ok(true)
    }

    fn stop(&mut self) {
        if let Some(child) = &mut self.child
            && !matches!(child.try_wait(), Ok(Some(_)))
        {
            // A concurrent exit can race kill. Only a confirmed wait counts.
            let _ = child.kill();
        }
    }

    fn reaped(&mut self) -> bool {
        self.child
            .as_mut()
            .is_none_or(|child| matches!(child.try_wait(), Ok(Some(_))))
            && self.collect()
    }
}

pub fn run(
    mut trial: Trial,
    limit: Duration,
    mut cancelled: impl FnMut() -> bool,
    observe: impl Fn(&Receiver) + Send + 'static,
) -> Report {
    let mut decoder = Job::default();
    let mut receiver = Job::default();
    let windowed = trial.windowed;
    #[cfg(all(test, unix))]
    let fork_guard = crate::TEST_FORK_ISOLATION
        .read()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let start = Instant::now();
    let mut check = || {
        if cancelled() {
            Err(Reason::Cancelled)
        } else if start.elapsed() >= limit {
            Err(Reason::Timeout)
        } else {
            Ok(())
        }
    };
    let attempt = (|| {
        #[cfg(all(test, unix))]
        let fork_guard = fork_guard;
        check()?;
        let (source, sink) = io::pipe().map_err(|_| Reason::Launch)?;
        trial
            .decoder
            .stdin(source)
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        decoder.start(
            trial.decoder,
            |c| c.stdout.take(),
            Decoder::new(windowed),
            |_| {},
        )?;
        check()?;
        trial
            .receiver
            .stdin(Stdio::null())
            .stdout(sink)
            .stderr(Stdio::piped());
        receiver.start(
            trial.receiver,
            |c| c.stderr.take(),
            Receiver::default(),
            observe,
        )?;
        #[cfg(all(test, unix))]
        drop(fork_guard);
        loop {
            check()?;
            let played = decoder.poll(Reason::Decoder)?;
            let received = receiver.poll(Reason::Receiver)?;
            if played && received {
                return Ok(());
            }
            thread::sleep(POLL);
        }
    })();

    if !cleanup(&mut decoder, &mut receiver, CLEANUP) {
        return Report::empty(windowed, Reason::Cleanup);
    }
    let reason = if cancelled() {
        Reason::Cancelled
    } else {
        attempt.err().unwrap_or(Reason::Complete)
    };
    reconcile(windowed, reason, decoder.receipt, receiver.receipt)
}

// A declined receiver closes the media pipe without writing a header. The
// decoder can exit first on EOF. Reconcile only after both readers finish,
// so polling order cannot hide a valid failure marker or invalid receipt.
fn reconcile(
    windowed: bool,
    mut reason: Reason,
    player: Option<Decoder>,
    laptop: Option<Receiver>,
) -> Report {
    let child_failure = matches!(reason, Reason::Decoder | Reason::Receiver | Reason::Missing);
    let withheld = || {
        let outcome = if child_failure || reason == Reason::Complete {
            Reason::Invalid
        } else {
            reason
        };
        Report::empty(windowed, outcome)
    };
    let (Some(player), Some(laptop)) = (player, laptop) else {
        return withheld();
    };
    let early_failure = laptop.failed_before_connection();
    if reason == Reason::Invalid || (early_failure && player.summary.is_some()) {
        return withheld();
    }
    if child_failure && early_failure {
        reason = Reason::Receiver;
    }
    Report {
        reason,
        windowed,
        laptop,
        summary: player.summary,
    }
}

fn cleanup(decoder: &mut Job<Decoder>, receiver: &mut Job<Receiver>, timeout: Duration) -> bool {
    // Both reviewed executables are leaves. Stop both before waiting, bound
    // reader shutdown too, and never trust observations from failed cleanup.
    decoder.stop();
    receiver.stop();
    let cleanup = Instant::now();
    while !(decoder.reaped() & receiver.reaped()) {
        if cleanup.elapsed() >= timeout {
            return false;
        }
        thread::sleep(POLL);
    }
    true
}

#[test]
fn blocked_reader_never_confirms_cleanup() {
    // Model a leaked writer. Keep its stream open beyond the cleanup budget.
    let (source, sink) = io::pipe().unwrap();
    let mut decoder = Job {
        reader: Some(thread::spawn(|| drain(source, Decoder::default(), |_| {}))),
        ..Default::default()
    };
    let mut receiver = Job::default();
    assert!(!cleanup(&mut decoder, &mut receiver, Duration::ZERO));
    drop(sink);
    assert!(cleanup(&mut decoder, &mut receiver, CLEANUP));
    let report = Report::empty(true, Reason::Cleanup);
    assert_eq!(report.reason.code(), 1);
    let text = report.text();
    assert!(text.contains("Cleanup unconfirmed"));
    assert!(!text.contains("synthetic_setup=") && !text.contains("received="));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pre_authentication_failure_beats_secondary_eof_but_not_invalid_or_interrupted_runs() {
        let decline = || {
            let mut receiver = Receiver::default();
            receiver.line(b"setup test failed or declined").unwrap();
            Some(receiver)
        };
        let empty = || Some(Decoder::default());
        for first in [Reason::Decoder, Reason::Receiver, Reason::Missing] {
            assert_eq!(
                reconcile(false, first, empty(), decline()).reason,
                Reason::Receiver
            );
            assert_eq!(
                reconcile(false, first, None, decline()).reason,
                Reason::Invalid
            );
            assert_eq!(
                reconcile(false, first, empty(), None).reason,
                Reason::Invalid
            );
        }
        for first in [Reason::Invalid, Reason::Cancelled, Reason::Timeout] {
            assert_eq!(reconcile(false, first, empty(), decline()).reason, first);
        }
        let mut contradictory = Decoder::new(false);
        contradictory.summary = Some(super::super::diagnostics::Summary {
            elapsed: 10_000_000,
            verified: 60,
            blits: 60,
            drops: 0,
            stalls: 0,
            within: true,
        });
        let invalid = reconcile(false, Reason::Decoder, Some(contradictory), decline());
        assert_eq!(invalid.reason, Reason::Invalid);
        assert!(invalid.summary.is_none());
        let mut connected = Receiver::default();
        connected.line(b"setup test connected").unwrap();
        connected.line(b"setup test failed or declined").unwrap();
        assert_eq!(
            reconcile(false, Reason::Decoder, empty(), Some(connected)).reason,
            Reason::Decoder
        );
    }
}
