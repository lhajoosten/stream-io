//! An authenticated test request precedes each short, view-only media session.
//! The grant exists only in the installed worker. A request never carries a
//! display, executable, path, duration, or permission to change the pairing.
use super::{
    Events, IO_TIMEOUT, Profile, Result, Role, Route, collection::Pair, open_client_while,
    open_host_while, receive,
};
use crate::{ListenerExpired, close_client_inner, close_host_inner, write_record};
use std::io::Read;
use std::time::Duration;

const OPEN: &[u8; 4] = b"TS01";
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TestRate {
    Standard,
    High,
}

impl TestRate {
    fn request(self) -> &'static [u8; 4] {
        match self {
            Self::Standard => b"T060",
            Self::High => b"T120",
        }
    }
    fn parse(tag: &[u8; 4]) -> Result<Self> {
        [Self::Standard, Self::High]
            .into_iter()
            .find(|rate| rate.request() == tag)
            .ok_or_else(|| "invalid test rate".into())
    }
    fn bitrate(self) -> super::share::Bitrate {
        match self {
            Self::Standard => super::share::Bitrate::Default,
            Self::High => super::share::Bitrate::Mbps120,
        }
    }
    pub fn override_mbps(self) -> Option<u32> {
        self.bitrate().mbps()
    }
}

/// Single-use ticket consumed by Share. Only an authenticated request can create one.
pub struct TestRun {
    pub(super) binding: [u8; 32],
    pub(super) role: Role,
    pub(super) rate: TestRate,
}
impl TestRun {
    pub fn selection(&self) -> super::DesktopSelection {
        super::DesktopSelection {
            panel: super::share::Panel::H1440,
            rate: self.rate.bitrate(),
        }
    }

    pub fn rate(&self) -> TestRate {
        self.rate
    }
}

impl Pair {
    pub fn test_request(
        &self,
        requested: Option<TestRate>,
        stopped: impl Fn() -> bool + Sync,
    ) -> Result<TestRun> {
        loop {
            if stopped() {
                return Err("tests stopped".into());
            }
            let outcome = Self::controlled(&stopped, |events| {
                self.negotiate(requested, &stopped, events)
            });
            // Every listen budget is measured from Control creation. Recreate it on expiry.
            match outcome {
                Err(e) if self.role == Role::Host && e.is::<ListenerExpired>() => continue,
                result => return result,
            }
        }
    }

    fn negotiate(
        &self,
        requested: Option<TestRate>,
        stopped: &dyn Fn() -> bool,
        mut control: Events<'_>,
    ) -> Result<TestRun> {
        let current = |p: &Profile| !stopped() && p.binding() == self.binding;
        let rate = match (self.role, requested) {
            (Role::Host, None) => self.negotiate_host(&mut control, &current)?,
            (Role::Laptop, Some(rate)) => {
                self.negotiate_laptop(rate, stopped, &control, &current)?
            }
            _ => return Err("invalid test role".into()),
        };
        Ok(TestRun {
            binding: self.binding,
            role: self.role,
            rate,
        })
    }
    fn negotiate_host(
        &self,
        control: &mut Events<'_>,
        current: &impl Fn(&Profile) -> bool,
    ) -> Result<TestRate> {
        let (profile, mut stream, id) = open_host_while(
            &self.dir,
            Duration::from_secs(300),
            OPEN,
            crate::HostOptions {
                route: Route::Discovery,
                status: control,
                log: None,
            },
            current,
        )?;
        evidence_phase!(Exchange);
        stream.sock.phase(IO_TIMEOUT, IO_TIMEOUT);
        let mut tag = [0; 4];
        stream.read_exact(&mut tag)?;
        let rate = TestRate::parse(&tag)?;
        let mut session = [0; 16];
        stream.read_exact(&mut session)?;
        if session != id || !current(&profile) {
            return Err("stale test request".into());
        }
        evidence_phase!(Close);
        receive(&mut stream, b"CLOS", &id)?;
        close_host_inner(&profile, stream, id, control)?;
        Ok(rate)
    }

    fn negotiate_laptop(
        &self,
        rate: TestRate,
        stopped: &dyn Fn() -> bool,
        control: &Events<'_>,
        current: &impl Fn(&Profile) -> bool,
    ) -> Result<TestRate> {
        let profile = Profile::load(&self.dir, Role::Laptop)?;
        if !current(&profile) {
            return Err("pair changed".into());
        }
        let (profile, mut stream, id) = open_client_while(
            profile,
            stopped,
            OPEN,
            crate::ClientOptions {
                fail_on_contention: true,
                route: Route::Discovery,
                control: Some(control),
            },
        )?;
        evidence_phase!(Exchange);
        profile.try_authorized(|| write_record(&mut stream, rate.request(), &id))?;
        evidence_phase!(Close);
        close_client_inner(&profile, stream, id, control)?;
        Ok(rate)
    }
}

#[test]
fn only_two_view_only_requests_are_supported() {
    for rate in [TestRate::Standard, TestRate::High] {
        assert_eq!(TestRate::parse(rate.request()).unwrap(), rate);
        let ticket = TestRun {
            binding: [0; 32],
            role: Role::Laptop,
            rate,
        };
        let selection = ticket.selection();
        assert_eq!(selection.height_and_fps(), (1440, 120));
        assert_eq!(
            selection.mbps(),
            match rate {
                TestRate::Standard => 60,
                TestRate::High => 120,
            }
        );
    }
    for tag in [b"T240", b"H141", b"PLY1", b"TS01"] {
        assert!(TestRate::parse(tag).is_err());
    }
}
