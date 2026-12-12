//! A pairing dialog and a live trial are mutually exclusive. The controller
//! owns both workers and only checks local pairing while the trial is idle
//! or on the trial's own thread immediately before native approval.
use super::{Failure, Live, Recovery, Reply, Role, Stage, State, reviewed};
use std::{
    sync::atomic::Ordering,
    thread::{self, JoinHandle},
};
#[cfg(windows)]
use stream_io_native_session::first_run::{home_manage, home_status};

pub struct Home {
    live: Live,
    manager: Option<JoinHandle<()>>,
}

enum Action {
    Status,
    Manage,
    Adapter(u32),
}

impl Action {
    fn parse(action: &str) -> Option<Self> {
        match action {
            "home_status" => Some(Self::Status),
            "home_manage" => Some(Self::Manage),
            _ => {
                let digits = action.strip_prefix("home_adapter_")?;
                let index = match digits.as_bytes() {
                    [d @ b'0'..=b'9'] => d - b'0',
                    [b'1', d @ b'0'..=b'5'] => 10 + (d - b'0'),
                    _ => return None,
                };
                Some(Self::Adapter(index.into()))
            }
        }
    }
}

impl Home {
    pub(super) fn new(live: Live) -> Self {
        Self {
            live,
            manager: None,
        }
    }

    pub(super) fn initialization(&self) -> &'static str {
        match self.live.owner.role {
            Role::Host => "window.__SETUP_LIVE__ = 'host'; window.__STREAM_HOME__ = true;",
            Role::Laptop => "window.__SETUP_LIVE__ = 'laptop'; window.__STREAM_HOME__ = true;",
        }
    }

    pub(super) fn command(&mut self, action: &str) -> Option<Reply> {
        #[cfg(not(windows))]
        let (home_status, home_manage) = (|_| "unavailable", |_| ());
        self.dispatch(action, home_status, home_manage)
    }

    fn dispatch(
        &mut self,
        action: &str,
        status: impl FnOnce(Role) -> &'static str + Send + 'static,
        manage: impl FnOnce(Role) + Send + 'static,
    ) -> Option<Reply> {
        if action.starts_with("home_") {
            let action = Action::parse(action)?;
            return Some(Reply::Home(self.pairing(action, status, manage)));
        }
        if self.manager.is_some() {
            return None;
        }
        self.live
            .command(action, move |request, retry, stop| {
                // An earlier snapshot is never permission. Recheck even for
                // retries, then retain every check in Request::run_reviewed.
                if stop.load(Ordering::Acquire) {
                    return (Err(Failure::Cancelled), Recovery::None);
                }
                if status(request.role) != "paired" {
                    return (Err(Failure::At(Stage::Approval)), Recovery::None);
                }
                reviewed(request, retry, stop)
            })
            .map(|reply| Reply::Live(Box::new(reply)))
    }

    fn pairing(
        &mut self,
        action: Action,
        status: impl FnOnce(Role) -> &'static str,
        manage: impl FnOnce(Role) + Send + 'static,
    ) -> &'static str {
        // Only a poll or close can consume a dialog. A delayed second
        // Manage cannot silently reopen it before the UI sees the result.
        if matches!(action, Action::Status) {
            self.reap_manager();
        }
        if self.manager.is_some() {
            return "busy";
        }
        match self.live.state {
            State::Ready => (),
            State::Closed => return "unavailable",
            State::Running(..) | State::Ended(..) => return "busy",
        }
        let role = self.live.owner.role;
        if matches!(action, Action::Manage) {
            let Ok(worker) = thread::Builder::new().spawn(move || manage(role)) else {
                return "unavailable";
            };
            self.manager = Some(worker);
            return "busy";
        }
        match status(role) {
            "paired" => {
                if let Action::Adapter(index) = action {
                    self.live.owner.adapter = index;
                }
                "paired"
            }
            "unpaired" => "unpaired",
            "review" => "review",
            _ => "unavailable",
        }
    }

    fn reap_manager(&mut self) {
        if let Some(worker) = self.manager.take_if(|worker| worker.is_finished())
            && worker.join().is_err()
        {
            self.live.state = State::Closed;
        }
    }

    pub(super) fn allow_close(&mut self) -> bool {
        self.reap_manager();
        self.manager.is_none() && self.live.allow_close()
    }
}

#[cfg(test)]
#[path = "home_tests.rs"]
mod tests;
