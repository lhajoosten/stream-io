//! Test permission is held by one worker for the selected display. Its
//! cancellation latch is never reset, even between independent requests.
use super::{
    Codec, CompletedAttempt, Counts, DesktopReply, Failure, History, Output, Role, Selection,
    Stage, counts, failed, metrics, reports,
};
use std::{
    sync::atomic::{AtomicBool, Ordering},
    time::Instant,
};
use stream_io_native_session::live::{
    DesktopTrace, Endpoint, Share, ShareLength, TestRate, TestRun, collection::Pair, list_displays,
};

pub(super) fn series(
    share: Share,
    rate: Option<TestRate>,
    inventory: Codec,
    adapter: u32,
    stop: &AtomicBool,
) -> Result<Output, Failure> {
    let role = share.endpoint.role();
    let pair = Pair::installed(role).map_err(|_| Failure::At(Stage::Approval))?;
    let stopped = || stop.load(Ordering::Acquire);
    run_series(role, stop, || {
        let request = pair.test_request(rate, stopped).map_err(|_| {
            if stopped() {
                Failure::Cancelled
            } else {
                Failure::At(Stage::Connection)
            }
        })?;
        if stopped() {
            return Err(Failure::Cancelled);
        }
        if let Endpoint::Host(display) = &share.endpoint {
            let current = list_displays(&inventory.executable, inventory.pin, adapter)?;
            if !current
                .iter()
                .any(|d| d.endpoint == *display && (d.width, d.height) == (2560, 1440))
            {
                return Err(Failure::At(Stage::Setup));
            }
        }
        let selection = Selection {
            collect: true,
            settings: request.selection(),
            length: ShareLength::Trial,
        };
        Ok(attempt(share.clone(), selection, Some(request), stop))
    })
}

// Preserve the session outcome independently of the presentation and
// collection status. A failed report sync does not invalidate a clean run.
pub(super) struct Attempt {
    completed: bool,
    reply: DesktopReply,
    history: Box<History>,
}

impl Attempt {
    fn new(result: Result<Counts, Failure>, history: Box<History>) -> Self {
        Self {
            completed: result.is_ok(),
            reply: match result {
                Ok(counts) => DesktopReply::Complete(Box::new(counts.into_v1())),
                Err(reason) => failed(reason, false),
            },
            history,
        }
    }

    pub(super) fn into_output(self) -> Output {
        Output::Result(self.reply, self.history)
    }
}

fn run_series(
    role: Role,
    stop: &AtomicBool,
    mut next: impl FnMut() -> Result<Attempt, Failure>,
) -> Result<Output, Failure> {
    loop {
        let attempt = next()?;
        // A lost display can surface as a codec or pipe failure. Only a
        // completed run confirms the helper finished its final route checks.
        if role == Role::Laptop || stop.load(Ordering::Acquire) || !attempt.completed {
            return Ok(attempt.into_output());
        }
    }
}

pub(super) fn attempt(
    share: Share,
    selection: Selection,
    ticket: Option<TestRun>,
    stop: &AtomicBool,
) -> Attempt {
    let Selection {
        collect,
        settings,
        length,
    } = selection;
    let role = share.endpoint.role();
    let start = Instant::now();
    let cancelled = || stop.load(Ordering::Acquire);
    let profile = settings.profile();
    let pair = collect.then(|| stream_io_native_session::live::collection::Pair::installed(role));
    let mut trace = if collect {
        DesktopTrace::collecting()
    } else {
        DesktopTrace::default()
    };
    let result = if let Some(ticket) = ticket {
        share.run_test(ticket, cancelled, &mut trace)
    } else {
        share.run_selected_traced(length, settings, cancelled, &mut trace)
    };
    let elapsed = start.elapsed();
    let (gap, span) = result.as_ref().map_or((None, None), |(report, _)| {
        metrics::capture_gaps(role, report)
    });
    let history = Box::new(History {
        observed: trace.total(),
        summary: trace.summary(),
        events: trace
            .events()
            .skip(trace.events().len().saturating_sub(256))
            .collect(),
        capture_gap: gap,
        paint_span_us: span,
        maxima: trace.maxima().collect(),
        collection: None,
    });
    let mut attempt = Attempt::new(
        result.map(|(report, transport)| {
            counts(
                role,
                profile,
                length,
                CompletedAttempt {
                    report,
                    elapsed,
                    transport: &transport,
                },
            )
        }),
        history,
    );
    if let Some(pair) = pair {
        attempt.history.collection = Some(
            pair.and_then(|pair| {
                let (height, fps) = settings.height_and_fps();
                let mbps = settings.mbps();
                reports::collect(
                    &pair,
                    reports::Collection {
                        role,
                        settings: (height, fps, mbps, length.seconds()),
                        reply: &attempt.reply,
                        history: &attempt.history,
                        trace: &trace,
                    },
                    cancelled,
                )
            })
            .unwrap_or("error"),
        );
    }
    attempt
}

#[cfg(test)]
mod tests {
    use super::*;
    use stream_io_native_session::live::EncoderObservation;

    fn completed() -> Attempt {
        Attempt::new(Ok(Counts::default()), Box::default())
    }

    #[test]
    fn second_run_failure_returns_its_own_diagnostics_and_ends_the_grant() {
        let mut history = Box::<History>::default();
        history.observed = 7;
        history.collection = Some("pending");
        let mut first = completed();
        first.history.collection = Some("error");
        let mut attempts = [
            first,
            Attempt::new(Err(Failure::At(Stage::Transfer)), history.clone()),
        ]
        .into_iter();
        let result = run_series(Role::Host, &AtomicBool::new(false), || {
            Ok(attempts.next().expect("unexpected third request"))
        });
        assert!(
            matches!(result, Ok(Output::Result(DesktopReply::Failed("failed", "transfer"), saved)) if saved == history)
        );
    }

    #[test]
    fn request_errors_after_success_end_the_series() {
        for reason in [
            Failure::At(Stage::Connection),
            Failure::At(Stage::Setup),
            Failure::At(Stage::Approval),
            Failure::Cancelled,
        ] {
            let mut attempts = [Ok(completed()), Err(reason)].into_iter();
            let result = run_series(Role::Host, &AtomicBool::new(false), || {
                attempts.next().expect("unexpected third request")
            });
            assert!(matches!(result, Err(error) if error == reason));
        }
    }

    #[test]
    fn failed_host_attempt_never_waits_for_another_request() {
        for reason in [
            Failure::DesktopEncode {
                streaming: false,
                observation: EncoderObservation::ExitUnsupported,
            },
            Failure::DesktopEncode {
                streaming: true,
                observation: EncoderObservation::ExitUnsupported,
            },
            Failure::At(Stage::Transfer),
            Failure::Timeout(Stage::Completion),
            Failure::Cancelled,
            Failure::Cleanup,
        ] {
            let mut first = Some(Attempt::new(Err(reason), Box::default()));
            let result = run_series(Role::Host, &AtomicBool::new(false), || {
                Ok(first.take().expect("unexpected second request"))
            });
            assert!(
                matches!(result, Ok(Output::Result(reply, _)) if reply == failed(reason, false))
            );
        }
    }

    #[test]
    fn only_a_running_host_repeats_completed_attempts() {
        for (role, expected) in [(Role::Host, 2), (Role::Laptop, 1)] {
            let stop = AtomicBool::new(false);
            let mut runs = 0;
            let result = run_series(role, &stop, || {
                runs += 1;
                assert!(runs <= expected);
                if runs == 2 {
                    stop.store(true, Ordering::Release);
                }
                Ok(completed())
            });
            assert!(matches!(
                result,
                Ok(Output::Result(DesktopReply::Complete(_), _))
            ));
            assert_eq!(runs, expected);
        }
    }
}
