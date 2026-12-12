//! The graphical launcher owns at most one worker. Only fixed labels and
//! validated counters may leave this module, never commands or diagnostics.
use super::{Report, Trial, WATCHDOG, report::Reason, supervisor};
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU8, Ordering},
    },
    thread::{self, JoinHandle},
};

// Native outputs, distinct paints, drops, stalls, local elapsed 100 ns units,
// timing verdict (only for a complete attempt).
type Playback = (i64, i64, i64, i64, i64, Option<bool>);
// Requested windowed mode, authenticated, received all pictures, playback.
type Observations = (bool, bool, bool, Option<Playback>);
pub type Snapshot = (&'static str, Option<Observations>);

pub(super) fn result(report: Report) -> Snapshot {
    let reason = match report.reason {
        Reason::Cleanup => return ("cleanup", None),
        Reason::Launch => return ("launch", None),
        Reason::Invalid => return ("invalid", None),
        Reason::Complete => "complete",
        Reason::Cancelled => "cancelled",
        Reason::Timeout => "timeout",
        Reason::Receiver => "receiver",
        Reason::Decoder => "decoder",
        Reason::Missing => "missing",
    };
    let playback = report.summary.map(|s| {
        (
            s.verified,
            s.blits,
            s.drops,
            s.stalls,
            s.elapsed,
            (report.reason == Reason::Complete).then_some(s.within),
        )
    });
    (
        reason,
        Some((
            report.windowed,
            report.laptop.connected,
            report.laptop.received,
            playback,
        )),
    )
}

#[derive(Default)]
struct Signals {
    stop: AtomicBool,
    stage: AtomicU8,
}

impl Signals {
    fn status(&self) -> Snapshot {
        let stage = if self.stop.load(Ordering::Acquire) {
            "stopping"
        } else {
            match self.stage.load(Ordering::Relaxed) {
                0 => "checking",
                1 => "approval",
                2 => "connected",
                _ => "received",
            }
        };
        (stage, None)
    }
}

fn approved(signals: Arc<Signals>) -> Snapshot {
    let Some(trial) = Trial::from_owner_args() else {
        return ("configuration", None);
    };
    // Share the normal laptop's nonblocking reservation across windows.
    // The receiver still obtains consent and rechecks enrollment itself.
    #[cfg(all(windows, not(feature = "loopback-fixture")))]
    let Some(_reservation) = crate::desktop::directory()
        .ok()
        .filter(|dir| dir.is_absolute() && super::local(dir))
        .and_then(|dir| crate::policy::reserve_setup(&dir).ok())
    else {
        return ("unavailable", None);
    };
    signals.stage.store(1, Ordering::Relaxed);
    let monitor = Arc::clone(&signals);
    result(supervisor::run(
        trial,
        WATCHDOG,
        || signals.stop.load(Ordering::Acquire),
        move |receipt| {
            if receipt.connected {
                monitor
                    .stage
                    .store(if receipt.received { 3 } else { 2 }, Ordering::Relaxed);
            }
        },
    ))
}

/// Serialize access in the shell. The worker never needs the UI lock.
/// The report must be cleared before starting a fresh approved attempt.
#[derive(Default)]
pub struct Window {
    worker: Option<(Arc<Signals>, JoinHandle<Snapshot>)>,
    last: Option<Snapshot>,
    closed: bool,
    blocked: bool,
}

impl Window {
    fn begin(&mut self, work: impl FnOnce(Arc<Signals>) -> Snapshot + Send + 'static) {
        if self.worker.is_some() || self.last.is_some() || self.closed || self.blocked {
            return;
        }
        let signals = Arc::new(Signals::default());
        let next = Arc::clone(&signals);
        match thread::Builder::new().spawn(move || work(next)) {
            Ok(worker) => self.worker = Some((signals, worker)),
            Err(_) => self.last = Some(("launch", None)),
        }
    }

    fn stop(&self) {
        if let Some((signals, _)) = &self.worker {
            signals.stop.store(true, Ordering::Release);
        }
    }

    fn status(&mut self) -> Snapshot {
        if let Some((signals, worker)) = &self.worker {
            if !worker.is_finished() {
                return signals.status();
            }
            if let Some((_, worker)) = self.worker.take() {
                let snapshot = worker.join().unwrap_or(("cleanup", None));
                self.blocked = snapshot.0 == "cleanup";
                self.last = Some(snapshot);
            }
        }
        self.last.unwrap_or(if self.closed {
            ("halted", None)
        } else if self.blocked {
            ("blocked", None)
        } else {
            ("idle", None)
        })
    }

    pub fn command(&mut self, name: &str) -> Option<Snapshot> {
        match name {
            "setup_start" => self.begin(approved),
            // IPC may deliver Stop before the in-flight Start reaches this
            // lock. Fence this window so no delayed Start can launch later,
            // even after Clear. Normal cancellation remains repeatable.
            "setup_stop" if self.worker.is_none() && self.last.is_none() && !self.blocked => {
                self.closed = true;
            }
            "setup_stop" => self.stop(),
            "setup_clear" => self.last = None,
            "setup_status" => (),
            _ => return None,
        }
        Some(self.status())
    }

    /// The first close while busy requests cancellation. Keep the window
    /// alive until teardown is confirmed or explicitly reported uncertain.
    pub fn allow_close(&mut self) -> bool {
        if self.worker.is_some() {
            self.stop();
            self.status();
            return false;
        }
        self.closed = true;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        sync::mpsc,
        time::{Duration, Instant},
    };

    fn finish(window: &mut Window) -> Snapshot {
        let deadline = Instant::now() + Duration::from_secs(5);
        while window.worker.is_some() {
            assert!(Instant::now() < deadline);
            window.status();
            thread::yield_now();
        }
        window.status()
    }

    #[test]
    fn only_explicit_start_and_no_overlap_even_during_stop() {
        let mut window = Window::default();
        for action in ["setup_status", "setup_clear"] {
            assert_eq!(window.command(action), Some(("idle", None)));
        }
        assert_eq!(window.command("start --laptop private"), None);
        for close in [false, true] {
            let (send, receive) = mpsc::sync_channel(0);
            let (release, wait) = mpsc::sync_channel(0);
            window.begin(move |signals| {
                for stage in 1..=3 {
                    signals.stage.store(stage, Ordering::Relaxed);
                    send.send(()).unwrap();
                    wait.recv().unwrap();
                }
                assert!(signals.stop.load(Ordering::Acquire));
                ("cancelled", None)
            });
            for stage in ["approval", "connected", "received"] {
                receive.recv_timeout(Duration::from_secs(5)).unwrap();
                assert_eq!(window.command("setup_start"), Some((stage, None)));
                if stage != "received" {
                    release.send(()).unwrap();
                }
            }
            if close {
                assert!(!window.allow_close());
            } else {
                window.command("setup_stop");
            }
            for action in ["setup_start", "setup_stop", "setup_clear"] {
                assert_eq!(window.command(action), Some(("stopping", None)));
            }
            release.send(()).unwrap();
            assert_eq!(finish(&mut window), ("cancelled", None));
            assert_eq!(window.command("setup_start"), Some(("cancelled", None)));
            assert_eq!(window.command("setup_clear"), Some(("idle", None)));
        }
        assert!(window.allow_close());
        assert_eq!(window.command("setup_start"), Some(("halted", None)));
    }

    #[test]
    fn stop_arriving_before_start_prevents_a_delayed_launch() {
        let mut window = Window::default();
        for action in [
            "setup_stop",
            "setup_stop",
            "setup_clear",
            "setup_start",
            "setup_status",
        ] {
            assert_eq!(window.command(action), Some(("halted", None)));
            assert!(window.worker.is_none());
        }
        assert!(window.allow_close());
    }

    #[test]
    fn uncertain_cleanup_never_rearms_even_after_clear() {
        let mut window = Window::default();
        window.begin(|_| result(Report::empty(true, Reason::Cleanup)));
        assert_eq!(finish(&mut window), ("cleanup", None));
        assert_eq!(window.command("setup_clear"), Some(("blocked", None)));
        assert_eq!(window.command("setup_start"), Some(("blocked", None)));
    }
}
