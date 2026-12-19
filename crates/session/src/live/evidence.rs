//! Allowlisted facts about the first local interruption. Never serialize
//! error text, raw TLS records, session identifiers or native stderr.
use serde::{Deserialize, Serialize};
use std::{
    error::Error,
    io::{Error as IoError, ErrorKind},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Operation {
    Approval,
    Setup,
    Connect,
    Greeting,
    StartHelper,
    DisplayBarrier,
    EncoderRead,
    EncoderDrain,
    Send,
    Ack,
    ReceiveProbe,
    ReceiveFrame,
    DecoderSlot,
    DecoderWrite,
    Reply,
    DecoderDrain,
    VerifyReceipt,
    Close,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Cause {
    Cancelled,
    IdleDeadline,
    TotalDeadline,
    HelperExit,
    SocketTimeout,
    ConnectionReset,
    ConnectionAborted,
    ConnectionRefused,
    BrokenPipe,
    UnexpectedEof,
    WriteZero,
    NotConnected,
    PermissionDenied,
    AddressInUse,
    HostUnreachable,
    NetworkUnreachable,
    InvalidData,
    Io,
    Tls,
    PeerClosedBeforeAck,
    InvalidAck,
    InvalidRecord,
    InvalidProbe,
    InvalidTick,
    InvalidTotal,
    WrongBitrate,
    InvalidTimestamp,
    InvalidSize,
    InvalidPicture,
    SourceOverrun,
    Clock,
    TimingOrder,
    InvalidReceipt,
    ApprovalChanged,
    DisplayWait,
    EncoderTrailingData,
    EncoderStopped,
    DiscoveryExpired,
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Incident {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub encoder_category: Option<EncoderCategory>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub encoder_stage: Option<EncoderStage>,
    pub operation: Operation,
    pub cause: Cause,
    pub os_error: Option<i32>,
    pub operation_us: u64,
    pub helper_exit: Option<u8>,
    pub last_sent: Option<u32>,
    pub last_ack: Option<u32>,
    pub last_received: Option<u32>,
    pub last_reply: Option<u32>,
    pub tcp_rtt_us: Option<u32>,
    pub tcp_retransmitted_bytes: Option<u32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EncoderCategory {
    Error,
    Unsupported,
    Mismatch,
}

// Match only fixed native labels. Never retain arbitrary helper output.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum EncoderStage {
    H264MissingSample,
    OutputSequence,
    CompressedSize,
    CompressedBufferLayout,
    H264AnnexBMarkers,
    UnexpectedInputStream,
    InputCreditOverflow,
    UnmatchedOutput,
    DisplayTextureChanged,
    ShareLength,
    DisplayStaleBeforeSubmit,
    DisplayConvert,
    DisplayFrame,
    AcquireDisplayFrame,
    ReleaseDisplayFrame,
    DisplayMonitorChanged,
    WrapNv12Dxgi,
    #[serde(rename = "nv12-2d-buffer")]
    Nv12Buffer2d,
    Nv12BufferLength,
    Nv12SetLength,
    CreateInputSample,
    AddDxgiBuffer,
    InputPts,
    InputDuration,
    ProcessDxgiInput,
    DeviceRemoved,
    SustainedTimeout,
    EndOfStream,
    CommandDrain,
    IncompleteLiveDrain,
    LiveTimeout,
    LiveWrite,
    Share,
    Other,
}

pub(super) fn encoder_failure(line: &[u8]) -> Option<(EncoderCategory, EncoderStage)> {
    use serde::de::value::{Error, StrDeserializer};
    let text = std::str::from_utf8(line.strip_suffix(b"\r").unwrap_or(line)).ok()?;
    let (category, stage) = text.strip_prefix("category=")?.split_once(" stage=")?;
    if stage.is_empty()
        || !stage
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
    {
        return None;
    }
    let category = EncoderCategory::deserialize(StrDeserializer::<Error>::new(category)).ok()?;
    let stage = EncoderStage::deserialize(StrDeserializer::<Error>::new(stage))
        .unwrap_or(EncoderStage::Other);
    Some((category, stage))
}

fn io_cause(e: &IoError) -> Cause {
    if e.get_ref().is_some_and(|inner| inner.is::<rustls::Error>()) {
        return Cause::Tls;
    }
    match e.kind() {
        ErrorKind::TimedOut | ErrorKind::WouldBlock => Cause::SocketTimeout,
        ErrorKind::ConnectionReset => Cause::ConnectionReset,
        ErrorKind::ConnectionAborted => Cause::ConnectionAborted,
        ErrorKind::ConnectionRefused => Cause::ConnectionRefused,
        ErrorKind::BrokenPipe => Cause::BrokenPipe,
        ErrorKind::UnexpectedEof => Cause::UnexpectedEof,
        kind => local_io_cause(kind),
    }
}

fn local_io_cause(kind: ErrorKind) -> Cause {
    match kind {
        ErrorKind::WriteZero => Cause::WriteZero,
        ErrorKind::NotConnected => Cause::NotConnected,
        ErrorKind::PermissionDenied => Cause::PermissionDenied,
        ErrorKind::AddrInUse => Cause::AddressInUse,
        ErrorKind::HostUnreachable => Cause::HostUnreachable,
        ErrorKind::NetworkUnreachable => Cause::NetworkUnreachable,
        ErrorKind::InvalidData => Cause::InvalidData,
        _ => Cause::Io,
    }
}

pub(super) fn classify(error: &(dyn Error + 'static)) -> (Cause, Option<i32>) {
    if let Some(frame) = error.downcast_ref::<super::wire::FrameError>() {
        return (frame_cause(frame), None);
    }
    if error.is::<super::decoder::ReceiptError>() {
        return (Cause::InvalidReceipt, None);
    }
    if let Some(timing) = error.downcast_ref::<super::timing::TimingError>() {
        return (timing_cause(timing), None);
    }
    if let Some(transfer) = error.downcast_ref::<super::transfer::TransferError>() {
        return (transfer_cause(transfer), None);
    }
    if let Some(io) = error.downcast_ref::<IoError>() {
        return (io_cause(io), io.raw_os_error());
    }
    if error.is::<rustls::Error>() {
        return (Cause::Tls, None);
    }
    if error.is::<crate::ListenerExpired>() {
        return (Cause::DiscoveryExpired, None);
    }
    if let Some(failure) = error.downcast_ref::<crate::SessionFailure>() {
        return (
            match failure {
                crate::SessionFailure::UnexpectedRecord => Cause::InvalidRecord,
                crate::SessionFailure::AuthorizationWithdrawn
                | crate::SessionFailure::ApprovalChanged => Cause::ApprovalChanged,
            },
            None,
        );
    }
    (Cause::Unknown, None)
}

fn transfer_cause(transfer: &super::transfer::TransferError) -> Cause {
    use super::transfer::TransferError;
    match transfer {
        TransferError::PeerClosedBeforeAck => Cause::PeerClosedBeforeAck,
        TransferError::EncoderReaderStopped | TransferError::DisplaySourceEnded => {
            Cause::EncoderStopped
        }
        TransferError::EncoderTrailingData => Cause::EncoderTrailingData,
        TransferError::DisplayWaitExpired => Cause::DisplayWait,
    }
}

fn frame_cause(frame: &super::wire::FrameError) -> Cause {
    use super::wire::FrameError;
    match frame {
        FrameError::InvalidTick => Cause::InvalidTick,
        FrameError::InvalidTotal => Cause::InvalidTotal,
        FrameError::WrongBitrate => Cause::WrongBitrate,
        FrameError::InvalidTimestamp => Cause::InvalidTimestamp,
        FrameError::InvalidSize => Cause::InvalidSize,
        FrameError::InvalidPicture => Cause::InvalidPicture,
        FrameError::SourceOverrun => Cause::SourceOverrun,
    }
}

fn timing_cause(timing: &super::timing::TimingError) -> Cause {
    use super::timing::{ProtocolError, TimingError};
    match timing {
        TimingError::Clock(_) => Cause::Clock,
        TimingError::Protocol(ProtocolError::Ack) => Cause::InvalidAck,
        TimingError::Protocol(ProtocolError::Record) => Cause::InvalidRecord,
        TimingError::Protocol(ProtocolError::Probe) => Cause::InvalidProbe,
        TimingError::Order(_) => Cause::TimingOrder,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn transfer_failure_types_preserve_reported_causes() {
        use super::super::transfer::TransferError;
        for (error, cause) in [
            (
                TransferError::PeerClosedBeforeAck,
                Cause::PeerClosedBeforeAck,
            ),
            (TransferError::EncoderReaderStopped, Cause::EncoderStopped),
            (TransferError::DisplaySourceEnded, Cause::EncoderStopped),
            (
                TransferError::EncoderTrailingData,
                Cause::EncoderTrailingData,
            ),
            (TransferError::DisplayWaitExpired, Cause::DisplayWait),
        ] {
            assert_eq!(classify(&error), (cause, None));
        }
    }

    #[test]
    fn timing_failure_types_preserve_reported_causes() {
        use super::super::timing::{ClockError, OrderError, ProtocolError, TimingError};
        for (error, cause) in [
            (
                TimingError::Clock(ClockError::ClockDiscontinuity),
                Cause::Clock,
            ),
            (TimingError::Protocol(ProtocolError::Ack), Cause::InvalidAck),
            (
                TimingError::Protocol(ProtocolError::Record),
                Cause::InvalidRecord,
            ),
            (
                TimingError::Protocol(ProtocolError::Probe),
                Cause::InvalidProbe,
            ),
            (
                TimingError::Order(OrderError::InvalidPipelineTiming),
                Cause::TimingOrder,
            ),
        ] {
            assert_eq!(classify(&error), (cause, None));
        }
    }

    #[test]
    fn decoder_failures_are_classified_by_type() {
        use super::super::decoder::ReceiptError;
        for error in [
            ReceiptError::UnexpectedTick,
            ReceiptError::InvalidFrame,
            ReceiptError::UnexpectedReceipt,
            ReceiptError::FrameMismatch,
            ReceiptError::CountMismatch,
        ] {
            assert_eq!(classify(&error), (Cause::InvalidReceipt, None));
            let unrelated: Box<dyn Error> = error.to_string().into();
            assert_eq!(classify(unrelated.as_ref()), (Cause::Unknown, None));
        }
    }

    #[test]
    fn distinguishes_transport_protocol_and_local_errors_without_raw_text() {
        let reset = IoError::from(ErrorKind::ConnectionReset);
        assert_eq!(classify(&reset), (Cause::ConnectionReset, None));
        let tls = IoError::new(
            ErrorKind::InvalidData,
            rustls::Error::General("private".into()),
        );
        assert_eq!(classify(&tls), (Cause::Tls, None));
        let raw = IoError::from_raw_os_error(10054);
        assert_eq!(classify(&raw).1, Some(10054));
        for (failure, reason) in [
            (
                crate::SessionFailure::UnexpectedRecord,
                Cause::InvalidRecord,
            ),
            (
                crate::SessionFailure::AuthorizationWithdrawn,
                Cause::ApprovalChanged,
            ),
            (
                crate::SessionFailure::ApprovalChanged,
                Cause::ApprovalChanged,
            ),
        ] {
            assert_eq!(classify(&failure), (reason, None));
        }
        for (msg, reason) in [
            ("invalid tick", Cause::Unknown),
            ("unexpected acknowledgment", Cause::Unknown),
            ("unexpected session record", Cause::Unknown),
            ("private path", Cause::Unknown),
        ] {
            let error: Box<dyn Error> = msg.into();
            assert_eq!(classify(error.as_ref()), (reason, None));
        }
    }
}
