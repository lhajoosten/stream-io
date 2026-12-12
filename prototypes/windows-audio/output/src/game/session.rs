//! Single-use control bar, transport and endpoint lifetimes.
use super::{Audio, AudioState, Duration, Error, Handle, Mark, Role, Totals};
use std::thread::{Builder, JoinHandle};
use std::time::Instant;
use stream_io_native_session::live::{
    Failure, Frame, Report, Stage,
    gameplay::{Reason, Session},
};

type Video = Result<Report, Failure>;
type Controls = Result<(), &'static str>;

// A TCP connect can occupy five seconds before cancellation is observed,
// followed by the supervisor's two-second child and socket cleanup budget.
const JOIN_LIMIT: Duration = Duration::from_secs(8);

#[derive(Debug)]
pub struct End {
    pub failure: Failure,
    pub reason: Option<Reason>,
}

impl From<Failure> for End {
    fn from(failure: Failure) -> Self {
        Self {
            failure,
            reason: None,
        }
    }
}

pub struct Outcome {
    pub video: Report,
    pub audio: Totals,
    pub sync: SyncEstimate,
}

// The owner UI is the foreground loop. The transfer consumes Session, so
// every return or unwind invalidates both the deck and the endpoint grant.
#[cfg(windows)]
pub fn run(
    role: Role,
    transfer: impl FnOnce(Session) -> Video + Send + 'static,
) -> Result<Outcome, End> {
    supervise(role, transfer, crate::deck::run, crate::wasapi::run_audio)
}

pub(super) fn supervise(
    role: Role,
    transfer: impl FnOnce(Session) -> Video + Send + 'static,
    controls: impl FnOnce(Role, Handle, &Audio) -> Controls,
    endpoint: impl FnOnce(&Audio) -> Result<Vec<Mark>, Error> + Send + 'static,
) -> Result<Outcome, End> {
    let (session, handle) = Session::new(role);
    let audio = Audio::new(role, handle.clone());
    let video = Builder::new()
        .spawn(move || transfer(session))
        .map_err(|_| Failure::At(Stage::Setup))?;
    let worker = audio.clone();
    let sound = Builder::new().spawn(move || {
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| endpoint(&worker)))
            .unwrap_or(Err(Error::CleanupUnconfirmed));
        if result.is_err() {
            // The endpoint worker cannot be recreated during this session.
            // Keep view and pad usable and disallow further route choices.
            worker.finish(Err(Error::CleanupUnconfirmed));
        }
        result
    });
    if sound.is_err() {
        audio.finish(Err(Error::CleanupUnconfirmed));
    }
    let ui = controls(role, handle.clone(), &audio);
    // Covers UI creation failure and early return as well as Disconnect.
    handle.stop();
    audio.stop();

    // Do not block the window on a join or wait indefinitely for a driver.
    // The launcher exits after this one attempt, including cleanup failure.
    let deadline = Instant::now() + JOIN_LIMIT;
    let video = join(video, deadline);
    let sound = match sound {
        Ok(thread) => join(thread, deadline)?,
        Err(_) => Err(Error::Device),
    };
    let video = video?;
    // A worker startup error opens no device. Keep it in the failure
    // counters without masking the transport result. An uncertain stop
    // after opening a route takes precedence over all other outcomes.
    let marks = match sound {
        Err(Error::Device) => Vec::new(),
        Ok(marks) if audio.status().state != AudioState::Unconfirmed => marks,
        _ => return Err(Failure::Cleanup.into()),
    };
    if matches!(video, Err(Failure::Cleanup)) {
        return Err(Failure::Cleanup.into());
    }
    ui.map_err(|_| Failure::At(Stage::Setup))?;
    // Only the completed transport can attest a stop or revocation.
    let video = video.map_err(|failure| End {
        failure,
        reason: handle.reason(),
    })?;
    let totals = audio.panel.lock().unwrap().totals;
    let sync = SyncEstimate::measure(&marks, &video.frames);
    Ok(Outcome {
        video,
        audio: totals,
        sync,
    })
}

fn join<T>(worker: JoinHandle<T>, deadline: Instant) -> Result<T, Failure> {
    while !worker.is_finished() {
        if Instant::now() >= deadline {
            return Err(Failure::Cleanup);
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    worker.join().map_err(|_| Failure::Cleanup)
}

/// A software timing observation for each submitted block joined to the
/// corresponding video tick. Paint is not presentation and pending frames
/// do not account for the hardware's downstream delay.
#[derive(Default, Debug, PartialEq, Eq)]
pub struct SyncEstimate {
    pub matched: u64,
    pub peak_offset_us: u64,
    pub peak_drift_us: u64,
}

impl SyncEstimate {
    /// Compare only with the offline reference limits. Missing paint
    /// observations cannot establish that an entire run was in bounds.
    pub fn within_reference(&self, submitted: u64) -> Option<bool> {
        if self.peak_offset_us > 20_000 || self.peak_drift_us > 5_000 {
            Some(false)
        } else {
            (submitted > 0 && self.matched == submitted).then_some(true)
        }
    }

    pub(super) fn measure(marks: &[Mark], mut frames: &[Frame]) -> Self {
        let mut summary = Self::default();
        let mut baseline = None;
        for marker in marks {
            while frames.first().is_some_and(|frame| frame.tick < marker.tick) {
                frames = &frames[1..];
            }
            let Some(offset) = frames
                .first()
                .filter(|frame| frame.tick == marker.tick)
                .and_then(|frame| frame.paint_us)
                .and_then(|paint| marker.paint_offset(paint))
            else {
                continue;
            };
            let first = match baseline {
                Some((epoch, first)) if marker.epoch == epoch => first,
                _ => {
                    baseline = Some((marker.epoch, offset));
                    offset
                }
            };
            summary.matched += 1;
            summary.peak_offset_us = summary.peak_offset_us.max(offset.unsigned_abs());
            summary.peak_drift_us = summary.peak_drift_us.max(offset.abs_diff(first));
        }
        summary
    }
}
