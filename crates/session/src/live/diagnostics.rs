//! Bounded local evidence for interrupted sessions. A step names
//! work in progress, never a diagnosis of the other endpoint.
use super::{Failure, IO_TIMEOUT, Stage};
use std::time::Instant;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum EncoderObservation {
    ExitError,
    ExitUsage,
    ExitUnsupported,
    ExitMismatch,
    ExitOther,
    Deadline(Limit),
    /// No failed helper exit or supervisor deadline confirmed.
    Interrupted,
}

impl EncoderObservation {
    // video-share's Exit contract. The supervisor handles cancellation
    // separately. Do not retain native stderr or arbitrary process codes.
    pub(super) fn failed_exit(code: Option<i32>) -> Self {
        match code {
            Some(1) => Self::ExitError,
            Some(2) => Self::ExitUsage,
            Some(3) => Self::ExitUnsupported,
            Some(4) => Self::ExitMismatch,
            _ => Self::ExitOther,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Step {
    EncoderRead,
    EncoderDrain,
    Send,
    Ack,
    DrainAck,
    Receive,
    DecoderWrite,
    DecoderDrain,
    Reply,
    Close,
}

impl Step {
    pub fn stage(self) -> Stage {
        match self {
            Self::EncoderRead | Self::EncoderDrain => Stage::Encode,
            Self::Send | Self::Ack | Self::DrainAck | Self::Receive | Self::Reply => {
                Stage::Transfer
            }
            Self::DecoderWrite | Self::DecoderDrain => Stage::Decode,
            Self::Close => Stage::Completion,
        }
    }

    pub fn code(self) -> &'static str {
        match self {
            Self::EncoderRead => "encoder_read",
            Self::EncoderDrain => "encoder_drain",
            Self::Send => "send",
            Self::Ack => "ack",
            Self::DrainAck => "drain_ack",
            Self::Receive => "receive",
            Self::DecoderWrite => "decoder_write",
            Self::DecoderDrain => "decoder_drain",
            Self::Reply => "reply",
            Self::Close => "close",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Limit {
    Inactivity,
    Total,
    /// The socket timed out before either supervised limit was observed.
    Socket,
}

impl Limit {
    pub fn code(self) -> &'static str {
        match self {
            Self::Inactivity => "inactivity",
            Self::Total => "total",
            Self::Socket => "socket",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Interruption {
    pub step: Step,
    /// The immediately preceding completed operation, if observed. Neither
    /// writing the decoder pipe nor receiving an ACK confirms a paint.
    pub last: Option<Step>,
    pub limit: Option<Limit>,
}

pub(super) struct Progress {
    pub stage: Stage,
    step: Option<Step>,
    last: Option<Step>,
    end: Instant,
    idle: Instant,
}

impl Progress {
    pub fn new(limit: Instant) -> Self {
        Self {
            stage: Stage::Setup,
            step: None,
            last: None,
            end: limit,
            idle: limit,
        }
    }

    pub fn phase(&mut self, start: Instant, end: Instant) {
        self.end = end;
        self.idle = start + IO_TIMEOUT;
    }

    pub fn advance(&mut self, stage: Stage, step: Option<Step>, at: Instant) {
        self.stage = stage;
        self.last = self.step;
        self.step = step;
        self.idle = at + IO_TIMEOUT;
    }

    // Keep the first expiring deadline even if a poll sees both expired.
    // The absolute budget wins a tie and is never reset by frame progress.
    pub fn expired(&self, now: Instant) -> Option<Limit> {
        if self.end <= self.idle && now >= self.end {
            Some(Limit::Total)
        } else if now >= self.idle {
            Some(Limit::Inactivity)
        } else {
            None
        }
    }

    pub fn failure(&self, limit: Option<Limit>) -> Failure {
        if let Some(step) = self.step {
            Failure::Interrupted(Interruption {
                step,
                last: self.last,
                limit,
            })
        } else if limit.is_some() {
            Failure::Timeout(self.stage)
        } else {
            Failure::At(self.stage)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::live::ShareLength;
    use std::time::Duration;

    #[test]
    fn encoder_exit_details_are_limited_to_known_share_categories() {
        use EncoderObservation::*;
        for (code, expected) in [
            (Some(1), ExitError),
            (Some(2), ExitUsage),
            (Some(3), ExitUnsupported),
            (Some(4), ExitMismatch),
            (Some(42), ExitOther),
            (Some(i32::MIN), ExitOther),
            (None, ExitOther),
        ] {
            assert_eq!(EncoderObservation::failed_exit(code), expected);
        }
    }

    #[test]
    fn uninterrupted_progress_still_reaches_the_transfer_and_close_limit() {
        let start = Instant::now();
        let end = start + ShareLength::Trial.transfer();
        let mut progress = Progress::new(end);
        progress.phase(start, end);
        for seconds in 0..29 {
            let at = start + Duration::from_secs(seconds);
            assert_eq!(progress.expired(at), None);
            progress.advance(Stage::Transfer, Some(Step::Ack), at);
        }
        progress.advance(
            Stage::Transfer,
            Some(Step::DrainAck),
            end - Duration::from_secs(1),
        );
        progress.advance(
            Stage::Completion,
            Some(Step::Close),
            end - Duration::from_millis(1),
        );
        assert_eq!(progress.expired(end - Duration::from_nanos(1)), None);
        let limit = progress.expired(end);
        assert_eq!(limit, Some(Limit::Total));
        assert_eq!(
            progress.failure(limit),
            Failure::Interrupted(Interruption {
                step: Step::Close,
                last: Some(Step::DrainAck),
                limit,
            })
        );
    }

    #[test]
    fn inactivity_records_the_incomplete_step_even_if_a_poll_is_late() {
        let start = Instant::now();
        let end = start + ShareLength::Trial.transfer();
        for (last, step) in [
            (None, Step::EncoderRead),
            (Some(Step::Send), Step::Ack),
            (Some(Step::Receive), Step::DecoderWrite),
            (Some(Step::DecoderWrite), Step::DecoderDrain),
            (Some(Step::Send), Step::DrainAck),
        ] {
            let mut progress = Progress::new(end);
            if let Some(previous) = last {
                progress.advance(previous.stage(), last, start);
            }
            progress.advance(step.stage(), Some(step), start);
            assert_eq!(
                progress.expired(start + IO_TIMEOUT - Duration::from_nanos(1)),
                None
            );
            let limit = progress.expired(start + IO_TIMEOUT);
            assert_eq!(limit, Some(Limit::Inactivity));
            assert_eq!(progress.expired(end), limit);
            assert_eq!(
                progress.failure(limit),
                Failure::Interrupted(Interruption { step, last, limit })
            );
        }
    }
}
