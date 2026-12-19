//! Single-use synthetic trials and separately authorized display sharing.
mod approval;
mod series;
pub use series::{TestRate, TestRun};
pub mod collection;
mod decoder;
mod diagnostics;
mod engine;
mod evidence;
pub use evidence::{Cause, EncoderCategory, EncoderStage, Incident, Operation};
pub mod gameplay;
mod inventory;
mod network;
mod pending;
mod pipeline;
mod recovery;
mod share;
mod supervisor;
mod timing;
mod trace;
mod transfer;
mod transport;
mod wire;

use self::{approval::Approved, decoder::Receipt, supervisor::Watch, wire::Stream};
use super::{
    Events, IO_TIMEOUT, Profile, Result, Role, Route, SessionId, close_client_inner,
    close_host_inner, open_client_while, open_host_while, receive, record,
};
pub use approval::{Preset, Request};
pub use diagnostics::{EncoderObservation, Interruption, Limit, Step};
pub use engine::EngineActivity;
pub use inventory::{DisplayChoice, list_displays};
pub use network::NetworkMetrics;
pub use recovery::{Recovery, Retry};
pub use share::{
    BitrateSelection, DesktopSelection, Display, Endpoint, Panel as DesktopProfile, Share,
    ShareLength, WindowSelection,
};
use std::time::Duration;
pub use timing::{Probe, Timing};
pub use trace::DesktopTrace;
pub use transport::TransportMeasurements;
pub use wire::Frame;

const LISTEN: Duration = Duration::from_secs(60);

/// Local to one trial. Never negotiated over the wire or saved with a preset.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum Presenter {
    #[default]
    Reference,
    /// Opt-in DXGI presentation for synthetic laptop playback only.
    D3d11,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    Approval,
    Setup,
    Connection,
    Encode,
    Transfer,
    Decode,
    Completion,
    Save,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Failure {
    At(Stage),
    Timeout(Stage),
    Interrupted(Interruption),
    /// View-only host. Streaming means the first frame passed the local
    /// checks and SEND/HERE barrier, not that it was displayed.
    DesktopEncode {
        streaming: bool,
        observation: EncoderObservation,
    },
    Cancelled,
    ViewerClosed,
    /// The installed gaming PC could not bind its UDP discovery port.
    HostDiscoveryPortInUse,
    /// The local D3D11 test decoder explicitly reported a presenter failure.
    D3d11Unavailable,
    /// The local D3D11 test decoder confirmed device loss.
    D3d11DeviceLost,
    Cleanup,
}

/// Decoded pictures without a DXGI acceptance, counted once by local reason.
#[derive(Debug, Copy, Clone, PartialEq, Eq, Default)]
pub struct GpuMisses {
    pub readiness: usize,
    pub busy: usize,
    pub occluded: usize,
    pub hidden: usize,
    pub superseded: usize,
    pub other: usize,
}

/// Local video slot waits and matched DXGI frame statistics. Redraws
/// are excluded. Observations do not establish physical display times.
#[derive(Debug, Copy, Clone, PartialEq, Eq, Default)]
pub struct PresentationStats {
    /// Includes immediate polls.
    pub wait_p95_us: u64,
    /// Disjoint subsets of readiness misses.
    pub expired: usize,
    pub wake_limit: usize,
    /// Distinct accepted video presents matched to frame statistics.
    pub observed: usize,
    /// Valid gaps between observations in continuous statistics.
    pub intervals: usize,
    /// Gap in refresh periods. Zero only when there are no intervals.
    pub refresh_p95: u32,
}

#[derive(Debug)]
pub struct Report {
    /// Synthetic quality preference. Installed display sharing uses the
    /// independently approved profile and bitrate.
    pub preset: Preset,
    /// Interprets frame markers on the laptop. The host has no local markers
    /// and always uses Reference, independent of the laptop's selection.
    pub presenter: Presenter,
    /// Only available on the laptop after a successful D3D11 trial.
    pub gpu_misses: Option<GpuMisses>,
    /// Present with gpu_misses, even if DXGI provided no observations.
    pub presentation_stats: Option<PresentationStats>,
    /// Local synthetic codec process only. None without valid samples.
    pub engine_activity: Option<EngineActivity>,
    /// Local TCP RTT estimate at trial or window completion, when available.
    pub tcp_rtt_us: Option<u32>,
    /// Local outgoing TCP bytes retransmitted between PRE and POST snapshots.
    /// None outside synthetic trials and installed desktop windows, for
    /// unavailable samples or a counter decrease.
    pub retransmitted_bytes: Option<u32>,
    pub saved: bool,
    pub frames: Vec<Frame>,
    pub timing: Timing,
}

impl Request {
    /// Call on a dedicated native worker. Every private-LAN run uses a
    /// fresh local confirmation. Cancellation is polled after the dialog.
    pub fn run(self, cancel: impl Fn() -> bool) -> std::result::Result<Report, Failure> {
        supervisor::run(
            self.approved(approval::MotionReview::Native, &cancel)?,
            cancel,
        )
    }

    fn approved(
        self,
        review: approval::MotionReview,
        cancel: &impl Fn() -> bool,
    ) -> std::result::Result<Approved, Failure> {
        if cancel() {
            return Err(Failure::Cancelled);
        }
        let approved = self
            .approve(review)
            .map_err(|_| Failure::At(Stage::Approval))?;
        if cancel() {
            return Err(Failure::Cancelled);
        }
        Ok(approved)
    }
}

fn tcp_summary(
    before: Option<(u32, Option<u32>)>,
    after: Option<(u32, Option<u32>)>,
) -> (Option<u32>, Option<u32>) {
    let retransmitted = before
        .zip(after)
        .and_then(|(start, end)| end.0.checked_sub(start.0));
    (retransmitted, after.and_then(|sample| sample.1))
}

#[test]
fn tcp_summary_uses_only_the_final_rtt_and_checked_byte_deltas() {
    let before = Some((42, Some(99)));
    assert_eq!(tcp_summary(before, Some((42, None))), (Some(0), None));
    assert_eq!(
        tcp_summary(before, Some((1042, Some(17)))),
        (Some(1000), Some(17))
    );
    assert_eq!(tcp_summary(before, Some((0, Some(17)))), (None, Some(17)));
    assert_eq!(tcp_summary(None, before), (None, Some(99)));
    assert_eq!(tcp_summary(before, None), (None, None));
}

use transfer::transfer;
