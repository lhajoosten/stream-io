use super::*;

#[test]
fn malformed_stderr_and_foreign_events_leave_no_trace() {
    let recorder = Recorder::new();
    let mut input = vec![b'x'; 100_000];
    input.extend_from_slice(b"SIO1 1 1 30 0\nSIO1 5 1 0 0\nSIO1 1 10 5 1\nSIO1 1 -1 4 0\nSIO1 1 +1 4 0\nSIO1 2 0 4 1\nSIO1 1 0 4294967296 0\nSIO1 4 1 0 2\nSIO1 11 0 1 1\nSIO1 1 1 5 0 private\nSIO1 1 0 50 0\r\nSIO1 4 4 0 3\nSIO1 2 4 3 0");
    recorder.read(&input[..], true, 10);
    let trace = recorder.finish();
    assert_eq!(
        trace.events().collect::<Vec<_>>(),
        [(1, 0, 50, 0), (4, 4, 0, 3)]
    );
    assert_eq!(trace.summary().6, 3);
}

#[test]
fn received_order_and_summary_survive_eviction() {
    let recorder = Recorder::new();
    recorder.read(&b"SIO1 8 0 0 1\nSIO1 8 1 0 2\nSIO1 8 2 0 3\nSIO1 9 2 0 0\nSIO1 10 2 92000 0\nSIO1 9 3 0 0\n"[..], false, 900);
    for tick in 0..300 {
        recorder.event(13, tick, Duration::from_micros(20), 0);
    }
    let trace = recorder.finish();
    assert_eq!(trace.total(), 306);
    assert_eq!(trace.events().count(), 256);
    assert_eq!(trace.events().next(), Some((13, 44, 20, 0)));
    assert_eq!(trace.events().last(), Some((13, 299, 20, 0)));
    assert_eq!(trace.summary(), (2, 92000, 1, 1, 1, 0, 0));
    assert_eq!(
        trace.maxima().collect::<Vec<_>>(),
        [(10, 2, 92000, 0), (13, 0, 20, 0)]
    );
}

#[test]
fn delayed_ack_and_interrupted_second_picture_keep_their_own_ticks() {
    let recorder = Recorder::new();
    let at = Instant::now();
    let us = |n| at + Duration::from_micros(n);
    recorder.sent(0, at, us(50));
    recorder.sent(4, us(1000), us(1300));
    recorder.acked(us(5100), Some(Duration::from_micros(3700)));
    let trace = recorder.finish();
    assert_eq!(
        trace.events().collect::<Vec<_>>(),
        [
            (11, 0, 50, 1),
            (17, 0, 50, 1),
            (11, 4, 300, 2),
            (17, 0, 1300, 2),
            (16, 0, 3700, 2),
            (12, 0, 5100, 1)
        ]
    );
    assert_eq!(trace.summary().5, 2);
}

#[test]
fn collected_trial_retains_extended_history_and_only_derived_correlation() {
    let recorder = Recorder::collecting();
    recorder.identify(&[5; 16], [1; 32]);
    for tick in 0..1800 {
        for code in 1..=3 {
            recorder.event(code, tick, Duration::ZERO, 0);
        }
    }
    let trace = recorder.finish();
    assert_eq!(trace.events().count(), 5400);
    assert_ne!(trace.attempt.unwrap().0, [5; 16]);
}

#[test]
fn first_failure_survives_shutdown_and_preserves_partial_progress() {
    use crate::live::{Cause, Operation};
    let recorder = Recorder::collecting();
    recorder.tcp_before(Some((81, Some(300))));
    recorder.event(13, 8, Duration::ZERO, 0);
    recorder.event(15, 7, Duration::ZERO, 0);
    recorder.begin(Operation::Reply);
    recorder.error(&std::io::Error::from(std::io::ErrorKind::ConnectionReset));
    recorder.begin(Operation::Close);
    recorder.interrupt(Cause::Cancelled, None);
    recorder.tcp_end(Some((117, Some(200))));
    let incident = recorder.finish().incident().unwrap();
    assert_eq!(incident.cause, Cause::ConnectionReset);
    assert_eq!(incident.operation, Operation::Reply);
    assert_eq!(
        (incident.last_received, incident.last_reply),
        (Some(8), Some(7))
    );
    assert_eq!(
        (incident.tcp_retransmitted_bytes, incident.tcp_rtt_us),
        (Some(36), Some(200))
    );
}

#[test]
fn encoder_category_survives_either_eof_order_without_replacing_the_cause() {
    use crate::live::{Cause, EncoderCategory, EncoderStage};
    let line = b"category=error stage=display-stale-before-submit\r\n";
    for early in [true, false] {
        let recorder = Recorder::collecting();
        if early {
            recorder.read(&line[..], true, 1800);
        }
        recorder.interrupt(Cause::UnexpectedEof, None);
        if !early {
            recorder.read(&line[..], true, 1800);
        }
        recorder.read(&b"category=mismatch stage=command-drain\n"[..], true, 1800);
        let incident = recorder.finish().incident().unwrap();
        assert_eq!(incident.cause, Cause::UnexpectedEof);
        assert_eq!(incident.encoder_category, Some(EncoderCategory::Error));
        assert_eq!(
            incident.encoder_stage,
            Some(EncoderStage::DisplayStaleBeforeSubmit)
        );
    }
}

#[test]
fn only_complete_host_failure_lines_supply_allowlisted_fields() {
    use crate::live::{Cause, EncoderCategory, EncoderStage};
    let recorder = Recorder::collecting();
    recorder.read(&b"category=error stage=share\n"[..], false, 1);
    recorder.read(
        &b"category=error stage=share private\ncategory=error stage=share"[..],
        true,
        1,
    );
    recorder.read(&b"category=unsupported stage=unknown-device\n"[..], true, 1);
    recorder.interrupt(Cause::HelperExit, None);
    let incident = recorder.finish().incident().unwrap();
    assert_eq!(
        incident.encoder_category,
        Some(EncoderCategory::Unsupported)
    );
    assert_eq!(incident.encoder_stage, Some(EncoderStage::Other));
}

#[test]
fn desktop_encoder_mismatches_retain_the_native_guard_name() {
    use crate::live::{Cause, EncoderCategory, EncoderStage};
    for (stage, expected) in [
        ("h264-missing-sample", EncoderStage::H264MissingSample),
        ("output-sequence", EncoderStage::OutputSequence),
        ("compressed-size", EncoderStage::CompressedSize),
        (
            "compressed-buffer-layout",
            EncoderStage::CompressedBufferLayout,
        ),
        ("h264-annex-b-markers", EncoderStage::H264AnnexBMarkers),
        (
            "unexpected-input-stream",
            EncoderStage::UnexpectedInputStream,
        ),
        ("input-credit-overflow", EncoderStage::InputCreditOverflow),
        ("unmatched-output", EncoderStage::UnmatchedOutput),
        (
            "display-texture-changed",
            EncoderStage::DisplayTextureChanged,
        ),
        ("share-length", EncoderStage::ShareLength),
    ] {
        let recorder = Recorder::collecting();
        recorder.interrupt(Cause::UnexpectedEof, None);
        recorder.read(
            format!("category=mismatch stage={stage}\r\n").as_bytes(),
            true,
            1800,
        );
        let incident = recorder.finish().incident().unwrap();
        assert_eq!(incident.encoder_category, Some(EncoderCategory::Mismatch));
        assert_eq!(incident.encoder_stage, Some(expected), "{stage}");
    }
}
