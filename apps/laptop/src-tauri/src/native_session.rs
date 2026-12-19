//! Explicit native menu; no WebView command or address input is exposed.
use std::{
    path::PathBuf,
    sync::{Arc, Mutex},
    thread,
};
use stream_io_laptop_shell::session_state::{
    Action, Completion, Outcome, SessionState, Stop, Token,
};
use stream_io_native_session::{LaptopPairing, Preset, SavedPc, desktop};
use tauri::{
    App, Manager, WebviewWindowBuilder, Window, Wry,
    menu::{IsMenuItem, Menu, MenuItem, Submenu},
    webview::PageLoadEvent,
};

type State = Arc<Mutex<SessionState<SavedPc>>>;

fn directory() -> Option<PathBuf> {
    desktop::directory().ok()
}

fn saved_pairing() -> SavedPc {
    directory().map_or_else(SavedPc::unreadable, |dir| SavedPc::load(&dir))
}

fn label(pc: &SavedPc) -> String {
    match pc.status() {
        LaptopPairing::Missing => "No pairing saved · Open First Run".into(),
        LaptopPairing::Approved => format!(
            "“{}” — Saved here — PC availability unchecked",
            pc.name().unwrap()
        ),
        LaptopPairing::Revoked => "Pairing revoked on this laptop".into(),
        LaptopPairing::Unreadable => "Cannot read local pairing — check and refresh".into(),
    }
}

fn playback_label(pc: &SavedPc) -> String {
    if pc.status() != LaptopPairing::Approved {
        return "Playback history · No verified local pairing".into();
    }
    let preset = directory().and_then(|dir| pc.saved_playback(&dir));
    playback_history(preset)
}

fn playback_history(preset: Option<Preset>) -> String {
    match preset {
        Some(preset) => format!(
            "Last saved playback request · {} · 1080p60 · {} Mbps",
            preset.name(),
            preset.bps() / 1_000_000
        ),
        None => "Playback history · No saved request available".into(),
    }
}

// Only literal messages cross into the page. No commands, peer data, profile
// values or error strings. Updating one persistent node preserves focus.
macro_rules! notice {
    ($message:literal) => {
        concat!(
            r#"(() => { const node = document.getElementById("connection"); const text = ""#,
            $message,
            r#""; if (node && node.textContent !== text) node.textContent = text; })()"#
        )
    };
}

fn pairing_notice(pc: &SavedPc) -> &'static str {
    match pc.status() {
        LaptopPairing::Missing => {
            notice!(
                "Open First Run on both devices. Enter the code on the laptop, then refresh pairing here."
            )
        }
        LaptopPairing::Revoked => {
            notice!("Revoked here. Open First Run on both devices to pair with a fresh code.")
        }
        LaptopPairing::Unreadable => {
            notice!("Cannot check approval. Check local files and refresh pairing.")
        }
        LaptopPairing::Approved => {
            notice!(
                "Approval saved here. Choose Test setup to recheck this laptop. PC availability not checked."
            )
        }
    }
}

fn result_notice(completion: Completion, action: Action, pc: &SavedPc) -> Option<&'static str> {
    Some(match completion {
        Completion::Ignore | Completion::Closed => return None,
        Completion::Cancelled => {
            notice!("Connection cancelled. Check the PC before starting a new test.")
        }
        Completion::Disconnected => {
            notice!("Disconnected. Start a new wait on the PC to test again.")
        }
        Completion::HostStopped => notice!(
            "The gaming PC ended the test. Ask the owner to start a new wait before connecting again."
        ),
        Completion::CloseFailed => {
            notice!("Stopped here. Close was not confirmed by both devices. Check the PC.")
        }
        Completion::PairingChanged => pairing_notice(pc),
        other => failure_notice(other, action),
    })
}

fn failure_notice(completion: Completion, action: Action) -> &'static str {
    match completion {
        Completion::TimedOut if action == Action::Connect => notice!(
            "Connection timed out. Check both devices and restart the host wait before Retry."
        ),
        Completion::Lost if action == Action::Connect => {
            notice!("Connection lost. Check both approvals and restart the host wait before Retry.")
        }
        Completion::Failed if action == Action::Connect => notice!(
            "Could not connect. Check both approvals and restart the host wait before Retry."
        ),
        Completion::TimedOut => notice!("Retry timed out. Check both devices before a new test."),
        Completion::Lost => {
            notice!("Connection lost after retry. Check both devices before a new test.")
        }
        Completion::Failed => notice!("Retry failed. Check both approvals before a new test."),
        _ => unreachable!("only failure completions reach this function"),
    }
}

struct AttemptResult {
    action: Action,
    outcome: Outcome,
}

#[derive(Clone)]
struct PairingMenu {
    displayed: Arc<Mutex<SavedPc>>,
    last_notice: Arc<Mutex<Option<&'static str>>>,
    retry: MenuItem<Wry>,
    disconnect: MenuItem<Wry>,
    status: MenuItem<Wry>,
    playback: MenuItem<Wry>,
    connect: MenuItem<Wry>,
    manage: MenuItem<Wry>,
    setup: MenuItem<Wry>,
    rename: MenuItem<Wry>,
    forget: MenuItem<Wry>,
}

impl PairingMenu {
    fn announce(&self, window: &Window, script: &'static str) {
        *self.last_notice.lock().unwrap() = Some(script);
        if let Some(view) = window.get_webview_window("main") {
            let _ = view.eval(script);
        }
    }

    fn refresh(&self, window: &Window, state: &State) {
        let pc = saved_pairing();
        let changed = pc != *self.displayed.lock().unwrap();
        if changed && state.lock().unwrap().idle() {
            self.announce(window, pairing_notice(&pc));
        }
        let _ = self.update(state, pc);
    }

    fn update(&self, state: &State, pc: SavedPc) -> tauri::Result<()> {
        let approved = pc.status() == LaptopPairing::Approved;
        let (idle, retry) = {
            let mut session = state.lock().unwrap();
            session.refresh(&pc);
            (
                session.idle(),
                session.can_start(Action::Retry, approved.then_some(&pc)),
            )
        };
        self.status.set_text(label(&pc))?;
        self.playback.set_text(playback_label(&pc))?;
        *self.displayed.lock().unwrap() = pc;
        self.update_actions(idle, approved, retry)
    }

    fn update_actions(&self, idle: bool, approved: bool, retry: bool) -> tauri::Result<()> {
        self.connect.set_enabled(idle && approved && !retry)?;
        self.retry.set_enabled(retry)?;
        self.manage.set_enabled(idle && !approved)?;
        self.update_approved_actions(idle && approved)?;
        self.forget.set_text(if idle {
            "Forget this PC…"
        } else {
            "Disconnect before forgetting this PC"
        })
    }

    fn update_approved_actions(&self, enabled: bool) -> tauri::Result<()> {
        self.setup.set_enabled(enabled)?;
        self.rename.set_enabled(enabled)?;
        self.forget.set_enabled(enabled)
    }

    fn review(&self, window: &Window, state: &State, action: &str) {
        let owner = window.hwnd().ok().map(|h| h.0 as isize);
        if !state.lock().unwrap().begin_review() {
            desktop::disconnect_first();
            return;
        }
        let pc = saved_pairing();
        let handoff = self.review_action(state, action, owner, pc);
        state.lock().unwrap().end_review();
        if let Some((choice, reviewed)) = handoff {
            let current = saved_pairing();
            let script = match choice {
                _ if reviewed != current => {
                    notice!("Pairing changed. Refresh and check both devices before testing.")
                }
                None => {
                    notice!("Setup unavailable. Check your profile and approval before retrying.")
                }
                Some(true) => notice!(
                    "On the PC, choose Wait for laptop. Then use Native session to connect here."
                ),
                Some(false) => pairing_notice(&current),
            };
            let _ = self.update(state, current);
            self.announce(window, script);
        } else {
            self.refresh(window, state);
        }
    }

    fn review_action(
        &self,
        state: &State,
        action: &str,
        owner: Option<isize>,
        pc: SavedPc,
    ) -> Option<(Option<bool>, SavedPc)> {
        let current = pc == *self.displayed.lock().unwrap();
        let mut handoff = None;
        match (action, current, directory(), pc.status()) {
            ("manage-pair", true, Some(dir), status) if status != LaptopPairing::Approved => {
                if let Some(approved) = desktop::pair_pc()
                    && state.lock().unwrap().may_apply_review()
                {
                    handoff = Some((desktop::test_setup(&approved, &dir), approved));
                }
            }
            ("setup-pair", true, Some(dir), LaptopPairing::Approved) => {
                handoff = Some((desktop::test_setup(&pc, &dir), pc));
            }
            ("rename-pair", true, Some(dir), LaptopPairing::Approved) if owner.is_some() => {
                desktop::rename_pc(owner.unwrap(), &pc, &dir);
            }
            ("forget-pair", true, Some(dir), LaptopPairing::Approved) => {
                desktop::forget_pc(&pc, &dir, || state.lock().unwrap().may_apply_review());
            }
            _ => desktop::changed(),
        }
        handoff
    }

    fn connect(&self, window: &Window, state: &State, action: Action) {
        if !state.lock().unwrap().idle() {
            return;
        }
        let pc = saved_pairing();
        // Compare both the menu snapshot and, for Retry, the previous attempt.
        // Refreshing or approving another PC must never retarget a queued Retry.
        if pc != *self.displayed.lock().unwrap() {
            self.announce(window, pairing_notice(&pc));
            let _ = self.update(state, pc);
            return;
        }
        let approved = (pc.status() == LaptopPairing::Approved).then_some(pc.clone());
        if !state.lock().unwrap().can_start(action, approved.as_ref()) {
            return;
        }
        let Some(attempt) = directory().and_then(|dir| pc.begin_connection(&dir).ok()) else {
            let current = saved_pairing();
            self.announce(
                window,
                if current == pc {
                    notice!("Cannot start. Check other laptop windows and refresh pairing.")
                } else {
                    pairing_notice(&current)
                },
            );
            let _ = self.update(state, current);
            return;
        };
        let Some(token) = state.lock().unwrap().start(action, approved) else {
            return;
        };
        let _ = self.update(state, pc);
        let _ = self.disconnect.set_text("Cancel connection");
        let _ = self.disconnect.set_enabled(true);
        self.announce(
            window,
            match action {
                Action::Connect => {
                    notice!("Connecting to the saved PC. Choose Cancel connection to stop.")
                }
                Action::Retry => {
                    notice!("Retrying the same PC once. Choose Cancel connection to stop.")
                }
            },
        );

        let worker_window = window.clone();
        let worker_state = state.clone();
        let worker_token = token.clone();
        let items = self.clone();
        let worker = thread::Builder::new().spawn(move || {
            let (window, state, token) = (worker_window, worker_state, worker_token);
            // Each reservation is consumed exactly once, with a new profile
            // read and full mutual authentication inside the transport.
            let result = attempt.connect(&token, || {
                let state = state.clone();
                let token = token.clone();
                let target = window.clone();
                let items = items.clone();
                let _ = window.run_on_main_thread(move || {
                    if state.lock().unwrap().connected(&token) {
                        let _ = items.disconnect.set_text("Disconnect");
                        items.announce(
                            &target,
                            notice!("Connected (no media). Choose Disconnect to finish."),
                        );
                    }
                });
            });
            let outcome = match result {
                Ok(()) => Outcome::Clean,
                Err(error) if error.is::<stream_io_native_session::HostStopped>() => {
                    Outcome::HostStopped
                }
                Err(error) => Outcome::failure(error.as_ref()),
            };
            let target = window.clone();
            let _ = window.run_on_main_thread(move || {
                items.finish(&target, &state, &token, AttemptResult { action, outcome });
            });
        });
        if worker.is_err() {
            // The unstarted closure (including the reservation) has dropped.
            self.finish(
                window,
                state,
                &token,
                AttemptResult {
                    action,
                    outcome: Outcome::Failed,
                },
            );
        }
    }

    fn menu_event(&self, window: &Window, event_state: &State, id: &str) {
        let items = self;
        match id {
            "manage-pair" | "setup-pair" | "rename-pair" | "forget-pair" => {
                items.review(window, event_state, id);
            }
            "refresh-pair" => items.refresh(window, event_state),
            "connect-pair" => items.connect(window, event_state, Action::Connect),
            "retry-pair" => items.connect(window, event_state, Action::Retry),
            "disconnect-pair" => {
                let phase = event_state.lock().unwrap().disconnect();
                if let Some(stop) = phase {
                    let _ = items.disconnect.set_enabled(false);
                    items.announce(
                        window,
                        if stop == Stop::Disconnect {
                            notice!("Disconnecting. Wait for the test to finish.")
                        } else {
                            notice!("Cancelling. Wait for the attempt to finish.")
                        },
                    );
                }
            }
            _ => (),
        }
    }

    fn finish(&self, window: &Window, state: &State, token: &Token, result: AttemptResult) {
        let AttemptResult { action, outcome } = result;
        let pc = saved_pairing();
        let completion = state.lock().unwrap().complete(token, outcome, &pc);
        if completion == Completion::Closed {
            let _ = window.close();
        } else if let Some(script) = result_notice(completion, action, &pc) {
            let _ = self.disconnect.set_enabled(false);
            let _ = self.disconnect.set_text("Disconnect");
            let _ = self.update(state, pc);
            self.announce(window, script);
        }
    }
}

fn pairing_menu(app: &App<Wry>, items: &[&dyn IsMenuItem<Wry>]) -> tauri::Result<Menu<Wry>> {
    let group = Submenu::with_items(app, "&Native session (no media)", true, items)?;
    Menu::with_items(app, &[&group])
}

pub fn attach<'a>(
    app: &'a App<Wry>,
    builder: WebviewWindowBuilder<'a, Wry, App<Wry>>,
) -> tauri::Result<(WebviewWindowBuilder<'a, Wry, App<Wry>>, State)> {
    let saved = saved_pairing();
    let approved = saved.status() == LaptopPairing::Approved;
    let initial_notice = Some(pairing_notice(&saved));
    let status = MenuItem::with_id(app, "pair-status", label(&saved), false, None::<&str>)?;
    let playback = MenuItem::with_id(
        app,
        "pair-playback",
        playback_label(&saved),
        false,
        None::<&str>,
    )?;
    let refresh = MenuItem::with_id(
        app,
        "refresh-pair",
        "Refresh local pairing",
        true,
        None::<&str>,
    )?;
    let manage = MenuItem::with_id(
        app,
        "manage-pair",
        "Pairing instructions and recovery…",
        !approved,
        None::<&str>,
    )?;
    let setup = MenuItem::with_id(
        app,
        "setup-pair",
        "Resume · Test setup (no media)…",
        approved,
        None::<&str>,
    )?;
    let rename = MenuItem::with_id(
        app,
        "rename-pair",
        "Rename this PC…",
        approved,
        None::<&str>,
    )?;
    let forget = MenuItem::with_id(
        app,
        "forget-pair",
        "Forget this PC…",
        approved,
        None::<&str>,
    )?;
    let connect = MenuItem::with_id(
        app,
        "connect-pair",
        "Connect to paired gaming PC",
        approved,
        None::<&str>,
    )?;
    let retry = MenuItem::with_id(app, "retry-pair", "Retry this PC once", false, None::<&str>)?;
    let disconnect = MenuItem::with_id(app, "disconnect-pair", "Disconnect", false, None::<&str>)?;
    let menu = pairing_menu(
        app,
        &[
            &status,
            &playback,
            &refresh,
            &manage,
            &setup,
            &rename,
            &connect,
            &retry,
            &disconnect,
            &forget,
        ],
    )?;
    let state: State = Arc::new(Mutex::new(SessionState::default()));
    let event_state = state.clone();
    let items = PairingMenu {
        displayed: Arc::new(Mutex::new(saved)),
        last_notice: Arc::new(Mutex::new(initial_notice)),
        retry,
        disconnect,
        status,
        playback,
        connect,
        manage,
        setup,
        rename,
        forget,
    };
    let last_notice = items.last_notice.clone();
    let builder = builder
        .menu(menu)
        .on_page_load(move |view, payload| {
            if payload.event() == PageLoadEvent::Finished {
                let script = *last_notice.lock().unwrap();
                if let Some(script) = script {
                    let _ = view.eval(script);
                }
            }
        })
        .on_menu_event(move |window, event| {
            items.menu_event(window, &event_state, event.id().as_ref())
        });
    Ok((builder, state))
}

pub fn install_close(window: &tauri::WebviewWindow, state: State) {
    let _ = window.set_title("Stream I/O — Connection test (no media)");
    window.on_window_event(move |event| {
        if let tauri::WindowEvent::CloseRequested { api, .. } = event {
            let pending = state.lock().unwrap().close_requested();
            if pending {
                api.prevent_close();
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_persistent_status_and_no_repeat_retry_prompt() {
        let html = include_str!("native/index.html");
        assert_eq!(html.matches("role=\"status\"").count(), 1);
        assert!(html.contains("id=\"connection\" role=\"status\" aria-atomic=\"true\""));
        assert!(!html.contains("<script"));
        assert!(html.contains("Retry this PC once"));
        assert!(html.contains("Cancel connection"));
        for step in [
            "First Run",
            "Test setup",
            "return home",
            "Screen, audio and input stay off",
            "private LAN",
            "Show code",
            "Enter code",
        ] {
            assert!(html.contains(step));
        }

        let pc = SavedPc::unreadable();
        for action in [Action::Connect, Action::Retry] {
            for completion in [Completion::TimedOut, Completion::Lost, Completion::Failed] {
                let script = result_notice(completion, action, &pc).unwrap();
                assert!(script.contains("getElementById(\"connection\")"));
                assert!(script.contains("node.textContent !== text"));
                assert!(!script.contains("focus("));
                assert_eq!(script.contains("before Retry"), action == Action::Connect);
            }
            assert!(result_notice(Completion::Ignore, action, &pc).is_none());
            assert!(result_notice(Completion::Closed, action, &pc).is_none());
            assert_eq!(
                result_notice(Completion::PairingChanged, action, &pc),
                Some(pairing_notice(&pc))
            );
        }
    }

    #[test]
    fn saved_request_is_labeled_as_history_in_the_native_menu_only() {
        for (preset, name, rate) in [
            (Preset::Balanced, "Balanced", 8),
            (Preset::LowLatency, "Low Latency", 5),
            (Preset::HighQuality, "High Quality", 12),
        ] {
            assert_eq!(
                playback_history(Some(preset)),
                format!("Last saved playback request · {name} · 1080p60 · {rate} Mbps")
            );
        }
        assert!(playback_history(None).contains("No saved request available"));
        assert!(!playback_label(&SavedPc::unreadable()).contains("Mbps"));
    }
}
