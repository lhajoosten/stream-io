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
        use super::wire::FrameError;
        let cause = match frame {
            FrameError::InvalidTick => Cause::InvalidTick,
            FrameError::InvalidTotal => Cause::InvalidTotal,
            FrameError::WrongBitrate => Cause::WrongBitrate,
            FrameError::InvalidTimestamp => Cause::InvalidTimestamp,
            FrameError::InvalidSize => Cause::InvalidSize,
            FrameError::InvalidPicture => Cause::InvalidPicture,
            FrameError::SourceOverrun => Cause::SourceOverrun,
        };
        return (cause, None);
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
    let cause = match error.to_string().as_str() {
        "peer closed before acknowledgment" => Cause::PeerClosedBeforeAck,
        "unexpected acknowledgment" => Cause::InvalidAck,
        "unexpected session record" => Cause::InvalidRecord,
        "unexpected probe" => Cause::InvalidProbe,
        "clock discontinuity" | "clock unavailable" | "reversed host clock" => Cause::Clock,
        "unordered send"
        | "unexpected first stamp"
        | "invalid closing stamp"
        | "unexpected prior stamp"
        | "overlapping probe"
        | "unordered probe"
        | "invalid pipeline timing"
        | "codec outside clock probes"
        | "probe count" => Cause::TimingOrder,
        "unexpected decoder tick"
        | "invalid frame receipt"
        | "unexpected decoder receipt"
        | "frame mismatch"
        | "receipt count mismatch" => Cause::InvalidReceipt,
        "authorization withdrawn" | "approval changed" => Cause::ApprovalChanged,
        "display wait expired" => Cause::DisplayWait,
        "encoder trailing data" => Cause::EncoderTrailingData,
        "display source ended" | "encoder reader stopped" => Cause::EncoderStopped,
        _ => Cause::Unknown,
    };
    (cause, None)
}

#[cfg(test)]
mod tests {
    use super::*;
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
        for (msg, reason) in [
            ("invalid tick", Cause::Unknown),
            ("unexpected acknowledgment", Cause::InvalidAck),
            ("private path", Cause::Unknown),
        ] {
            let error: Box<dyn Error> = msg.into();
            assert_eq!(classify(error.as_ref()), (reason, None));
        }
    }
}
