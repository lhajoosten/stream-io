//! Pairing, motion and desktop workers are mutually exclusive. Check pairing
//! on the active worker immediately before every native approval.
use super::{
    DesktopReply, Failure, Live, Recovery, Reply, Role, Stage, State, desktop::Desktop, ordinal,
    reviewed,
};
use std::{
    sync::atomic::Ordering,
    thread::{self, JoinHandle},
};
#[cfg(windows)]
use stream_io_native_session::first_run::{home_manage, home_status};

pub struct Home {
    live: Live,
    manager: Option<JoinHandle<()>>,
    desktop: Option<Box<Desktop>>,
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
            _ => ordinal(action.strip_prefix("home_adapter_")?).map(Self::Adapter),
        }
    }
}

fn run_motion(
    request: super::Request,
    retry: Option<super::Retry>,
    stop: std::sync::Arc<std::sync::atomic::AtomicBool>,
    motion: Option<std::sync::Arc<super::desktop::Motion>>,
    status: impl FnOnce(Role) -> &'static str,
) -> (super::Outcome, Recovery) {
    // Recheck local pairing for every Start, including retries.
    if stop.load(Ordering::Acquire) {
        return (Err(Failure::Cancelled), Recovery::None);
    }
    if status(request.role) != "paired" {
        return (Err(Failure::At(Stage::Approval)), Recovery::None);
    }
    match motion {
        // Only the pinned hardware home uses the explicit
        // in-app Start as approval for one synthetic attempt.
        Some(pin) if pin.matches(&request) => {
            request.run_home_motion(retry, || stop.load(Ordering::Acquire))
        }
        Some(_) => (Err(Failure::At(Stage::Approval)), Recovery::None),
        None => reviewed(request, retry, stop),
    }
}

impl Home {
    pub(super) fn new(live: Live) -> Self {
        Self {
            desktop: Desktop::installed(&live.owner).map(Box::new),
            live,
            manager: None,
        }
    }

    pub(super) fn initialization(&self) -> &'static str {
        match (self.live.owner.role, self.desktop.is_some()) {
            (Role::Host, true) => {
                "window.__SETUP_LIVE__ = 'host'; window.__STREAM_HOME__ = true; window.__STREAM_DESKTOP__ = true;"
            }
            (Role::Laptop, true) => {
                "window.__SETUP_LIVE__ = 'laptop'; window.__STREAM_HOME__ = true; window.__STREAM_DESKTOP__ = true;"
            }
            (Role::Host, false) => "window.__SETUP_LIVE__ = 'host'; window.__STREAM_HOME__ = true;",
            (Role::Laptop, false) => {
                "window.__SETUP_LIVE__ = 'laptop'; window.__STREAM_HOME__ = true;"
            }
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
        if action.starts_with("desktop_") {
            return self.desktop_command(action, status);
        }
        let desktop_busy = self.desktop.as_ref().is_some_and(|d| d.busy());
        if action.starts_with("home_") {
            let action = Action::parse(action)?;
            if desktop_busy {
                return Some(Reply::Home("busy"));
            }
            let poll = matches!(action, Action::Status);
            let reply = self.pairing(action, status, manage);
            if !poll || reply != "paired" {
                self.forget_displays();
            }
            return Some(Reply::Home(reply));
        }
        if self.manager.is_some() || desktop_busy {
            return None;
        }
        let motion = self.desktop.as_ref().map(|kit| kit.motion.clone());
        let reply = self
            .live
            .command(action, move |request, retry, stop| {
                run_motion(request, retry, stop, motion, status)
            })
            .map(|reply| Reply::Live(Box::new(reply)));
        if !matches!(self.live.state, State::Ready) {
            self.forget_displays();
        }
        reply
    }

    fn desktop_command(
        &mut self,
        action: &str,
        status: impl FnOnce(Role) -> &'static str + Send + 'static,
    ) -> Option<Reply> {
        let desktop = self.desktop.as_mut()?;
        if matches!(action, "desktop_export" | "desktop_host_export") {
            let role = self.live.owner.role;
            return ((role == Role::Laptop) == (action == "desktop_export")
                && self.manager.is_none()
                && !desktop.busy()
                && matches!(self.live.state, State::Ready))
            .then_some(Reply::Export(role, super::export));
        }
        let (reply, history) =
            desktop.command(action, &self.live, self.manager.is_some(), status)?;
        if matches!(reply, DesktopReply::State("cleanup")) {
            self.live.state = State::Closed;
        }
        Some(Reply::Desktop(reply, history))
    }

    fn forget_displays(&mut self) {
        if let Some(desktop) = &mut self.desktop {
            desktop.forget_displays();
        }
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
            return self.open_manager(role, manage);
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

    fn open_manager(
        &mut self,
        role: Role,
        manage: impl FnOnce(Role) + Send + 'static,
    ) -> &'static str {
        let Ok(worker) = thread::Builder::new().spawn(move || manage(role)) else {
            return "unavailable";
        };
        self.manager = Some(worker);
        "busy"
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
        self.manager.is_none()
            && self.desktop.as_mut().is_none_or(|d| d.allow_close())
            && self.live.allow_close()
    }
}

#[cfg(test)]
#[path = "home_tests.rs"]
mod tests;
