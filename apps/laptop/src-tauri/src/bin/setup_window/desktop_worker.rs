//! Test permission is held by one worker for the selected display. Its
//! cancellation latch is never reset, even between independent requests.
use super::{
    Codec, DesktopReply, Failure, Output, Profile, Role, Selection, Stage, counts, failed, metrics,
    reports,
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
            profile: Profile::P1440_120,
            length: ShareLength::Trial,
            override_mbps: request.rate().override_mbps(),
        };
        attempt(share.clone(), selection, Some(request), stop)
    })
}

fn run_series(
    role: Role,
    stop: &AtomicBool,
    mut next: impl FnMut() -> Result<Output, Failure>,
) -> Result<Output, Failure> {
    loop {
        let result = next()?;
        // A lost display can surface as a codec or pipe failure. Only a
        // completed run confirms the helper finished its final route checks.
        if role == Role::Laptop
            || stop.load(Ordering::Acquire)
            || !matches!(result, Output::Result(DesktopReply::Complete(_), _))
        {
            return Ok(result);
        }
    }
}

pub(super) fn attempt(
    share: Share,
    selection: Selection,
    ticket: Option<TestRun>,
    stop: &AtomicBool,
) -> Result<Output, Failure> {
    let Selection {
        collect,
        profile,
        length,
        override_mbps,
    } = selection;
    let role = share.endpoint.role();
    let start = Instant::now();
    let cancelled = || stop.load(Ordering::Acquire);
    let (height, fps) = profile.height_and_fps();
    let pair = collect.then(|| stream_io_native_session::live::collection::Pair::installed(role));
    let mut trace = if collect {
        DesktopTrace::collecting()
    } else {
        DesktopTrace::default()
    };
    let result = if let Some(ticket) = ticket {
        share.run_test(ticket, cancelled, &mut trace)
    } else {
        share.run_window_traced(length, height, fps, override_mbps, cancelled, &mut trace)
    };
    let elapsed = start.elapsed();
    let (gap, span) = result.as_ref().map_or((None, None), |(report, _)| {
        metrics::capture_gaps(role, report)
    });
    let mut history = Box::new((
        trace.total(),
        trace.summary(),
        trace
            .events()
            .skip(trace.events().len().saturating_sub(256))
            .collect(),
        gap,
        span,
        trace.maxima().collect(),
        None,
    ));
    let reply = match result {
        Ok((report, transport)) => DesktopReply::Complete(Box::new(counts(
            role, profile, length, report, elapsed, &transport,
        ))),
        Err(reason) => failed(reason, false),
    };
    if let Some(pair) = pair {
        let mbps = override_mbps.unwrap_or(if fps == 120 { 60 } else { 8 });
        history.6 = Some(
            pair.and_then(|pair| {
                reports::collect(
                    &pair,
                    role,
                    (height, fps, mbps, length.seconds()),
                    &reply,
                    &history,
                    &trace,
                    cancelled,
                )
            })
            .unwrap_or("error"),
        );
    }
    Ok(Output::Result(reply, history))
}

#[cfg(test)]
mod tests {
    use super::*;
    use stream_io_native_session::live::EncoderObservation;

    fn output(reply: DesktopReply) -> Output {
        Output::Result(reply, Box::default())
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
            let mut first = Some(output(failed(reason, false)));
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
                Ok(output(DesktopReply::Complete(Box::default())))
            });
            assert!(matches!(
                result,
                Ok(Output::Result(DesktopReply::Complete(_), _))
            ));
            assert_eq!(runs, expected);
        }
    }
}
