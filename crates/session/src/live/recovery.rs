//! A setup window may offer one reviewed retry after confirmed local teardown.
//! The token identifies the original target. It never grants permission.
use super::{
    Approved, Failure, Presenter, Preset, Profile, Report, Request, Role, Stage,
    approval::MotionReview, supervisor,
};
use crate::{LaptopPairing, SavedPc};
use std::path::PathBuf;

pub enum Recovery {
    None,
    Revoked,
    Unverified,
    Review(Retry),
}

/// Opaque, non-cloneable and consumed even on a failed or cancelled retry.
pub struct Retry {
    binding: [u8; 32],
    dir: PathBuf,
    role: Role,
    presenter: Presenter,
    requested: Option<Preset>,
    resolved: Preset,
    saved_only: bool,
}

impl Retry {
    /// A presenter change requires a new trial, even for Saved.
    pub fn presenter(&self) -> Presenter {
        self.presenter
    }

    /// None means look up Saved again. A changed value must fail review.
    pub fn requested(&self) -> Option<Preset> {
        self.requested
    }

    pub fn can_repeat(&self) -> bool {
        !self.saved_only
    }

    pub fn can_restore(&self) -> bool {
        self.role == Role::Laptop && self.requested.is_some()
    }

    fn accepts(&self, approved: &Approved) -> bool {
        let request = &approved.request;
        self.binding == approved.binding
            && self.role == request.role
            && self.presenter == request.presenter
            && self.dir == approved.dir
            && !request.save_working
            && ((self.can_repeat()
                && request.preset == self.requested
                && approved.preset == self.resolved)
                || (self.can_restore() && request.preset.is_none()))
    }

    // Inspect only this endpoint's current policy. Never guess why a peer
    // stopped or treat these checks as permission to start a new session.
    fn local_access(&self) -> Result<(), Recovery> {
        let saved = SavedPc::for_role(&self.dir, self.role);
        match saved.status() {
            LaptopPairing::Approved => (),
            LaptopPairing::Revoked => return Err(Recovery::Revoked),
            LaptopPairing::Missing | LaptopPairing::Unreadable => return Err(Recovery::Unverified),
        }
        let profile = Profile::load(&self.dir, self.role).map_err(|_| Recovery::Unverified)?;
        if profile.binding() != self.binding || profile.try_authorized(|| Ok(())).is_err() {
            return Err(Recovery::Unverified);
        }
        Ok(())
    }

    fn after(mut self, failed: Failure, first: bool) -> Recovery {
        let stage = match failed {
            Failure::At(at) | Failure::Timeout(at) => at,
            Failure::Interrupted(observation) => observation.step.stage(),
            Failure::D3d11Unavailable | Failure::D3d11DeviceLost => {
                return self.local_access().err().unwrap_or(Recovery::None);
            }
            Failure::Cancelled
            | Failure::DesktopEncode { .. }
            | Failure::ViewerClosed
            | Failure::HostDiscoveryPortInUse
            | Failure::Cleanup => {
                return Recovery::None;
            }
        };
        if let Err(access) = self.local_access() {
            return access;
        }
        if !first || matches!(stage, Stage::Approval | Stage::Save) {
            return Recovery::None;
        }
        let timeout = timed_out(failed);
        self.saved_only = !timeout && !matches!(stage, Stage::Connection | Stage::Transfer);
        if self.can_repeat() || self.can_restore() {
            Recovery::Review(self)
        } else {
            Recovery::None
        }
    }
}

fn timed_out(failed: Failure) -> bool {
    match failed {
        Failure::Timeout(_) => true,
        Failure::Interrupted(observation) => observation.limit.is_some(),
        _ => false,
    }
}

impl Request {
    /// Each invocation runs at most once and must pass fresh approval. A
    /// retry may repeat the same request or explicitly choose Saved instead.
    pub fn run_reviewed(
        self,
        retry: Option<Retry>,
        cancel: impl Fn() -> bool,
    ) -> (Result<Report, Failure>, Recovery) {
        self.run_motion(MotionReview::Native, retry, cancel)
    }

    /// The installed hardware home must call this only after a fresh
    /// local Start live test or Start retry decision. This approval is
    /// for generated motion only. It never grants desktop access.
    pub fn run_home_motion(
        self,
        retry: Option<Retry>,
        cancel: impl Fn() -> bool,
    ) -> (Result<Report, Failure>, Recovery) {
        self.run_motion(MotionReview::Home, retry, cancel)
    }

    fn run_motion(
        self,
        review: MotionReview,
        retry: Option<Retry>,
        cancel: impl Fn() -> bool,
    ) -> (Result<Report, Failure>, Recovery) {
        let approved = match self.approved(review, &cancel) {
            Ok(approved) => approved,
            Err(error) => {
                let recovery = match (error, retry) {
                    (Failure::At(Stage::Approval), Some(pin)) => {
                        pin.local_access().err().unwrap_or(Recovery::None)
                    }
                    _ => Recovery::None,
                };
                return (Err(error), recovery);
            }
        };
        let first = retry.is_none();
        if let Some(pin) = &retry {
            if !pin.accepts(&approved) {
                return (Err(Failure::At(Stage::Approval)), Recovery::Unverified);
            }
            if let Err(access) = pin.local_access() {
                return (Err(Failure::At(Stage::Approval)), access);
            }
        }
        if cancel() {
            return (Err(Failure::Cancelled), Recovery::None);
        }
        let pin = Retry {
            binding: approved.binding,
            dir: approved.dir.clone(),
            role: approved.request.role,
            presenter: approved.request.presenter,
            requested: approved.request.preset,
            resolved: approved.preset,
            saved_only: false,
        };
        let result = supervisor::run(approved, &cancel);
        let recovery = match result {
            Err(failure) if !cancel() => pin.after(failure, first),
            _ => Recovery::None,
        };
        (result, recovery)
    }
}
