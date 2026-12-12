//! Explicit native menu; no WebView command or address input is exposed.
use std::{
    path::PathBuf,
    sync::{Arc, Mutex},
    thread,
};
use stream_io_laptop_shell::session_state::{Completion, SessionState};
use stream_io_native_session::{LaptopPairing, Role, SavedPc, desktop};
use tauri::{
    App, WebviewWindowBuilder, Wry,
    menu::{Menu, MenuItem, Submenu},
};

type State = Arc<Mutex<SessionState>>;

fn directory() -> Option<PathBuf> {
    use std::path::{Component, Prefix};
    let dir = desktop::directory().ok()?;
    // Never follow a UNC profile supplied through LOCALAPPDATA.
    match dir.components().next() {
        Some(Component::Prefix(root))
            if matches!(root.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_)) =>
        {
            Some(dir)
        }
        _ => None,
    }
}

fn saved_pairing() -> SavedPc {
    directory().map_or_else(SavedPc::unreadable, |dir| SavedPc::load(&dir))
}

fn label(pc: &SavedPc) -> String {
    match pc.status() {
        LaptopPairing::Missing => "No pairing saved on this laptop".into(),
        LaptopPairing::Approved => format!(
            "“{}” — Approved here — PC availability unchecked",
            pc.name().unwrap()
        ),
        LaptopPairing::Revoked => "Pairing revoked on this laptop".into(),
        LaptopPairing::Unreadable => "Cannot read local pairing — check and refresh".into(),
    }
}

#[derive(Clone)]
struct PairingMenu {
    displayed: Arc<Mutex<SavedPc>>,
    status: MenuItem<Wry>,
    connect: MenuItem<Wry>,
    manage: MenuItem<Wry>,
    rename: MenuItem<Wry>,
    forget: MenuItem<Wry>,
}

impl PairingMenu {
    fn update(&self, state: &State, pc: SavedPc) -> tauri::Result<()> {
        let approved = pc.status() == LaptopPairing::Approved;
        let idle = state.lock().unwrap().idle();
        self.status.set_text(label(&pc))?;
        *self.displayed.lock().unwrap() = pc;
        self.connect.set_enabled(idle && approved)?;
        self.manage.set_enabled(idle && !approved)?;
        self.rename.set_enabled(idle && approved)?;
        self.forget.set_enabled(idle && approved)?;
        self.forget.set_text(if idle {
            "Forget this PC…"
        } else {
            "Disconnect before forgetting this PC"
        })
    }

    fn review(&self, state: &State, action: &str, owner: Option<isize>) {
        if !state.lock().unwrap().begin_review() {
            desktop::disconnect_first();
            return;
        }
        let pc = saved_pairing();
        let current = pc == *self.displayed.lock().unwrap();
        match (action, current, directory(), pc.status()) {
            ("manage-pair", true, Some(_), status) if status != LaptopPairing::Approved => {
                desktop::manage(Role::Laptop);
            }
            ("rename-pair", true, Some(dir), LaptopPairing::Approved) if owner.is_some() => {
                desktop::rename_pc(owner.unwrap(), &pc, &dir);
            }
            ("forget-pair", true, Some(dir), LaptopPairing::Approved) => {
                desktop::forget_pc(&pc, &dir, || state.lock().unwrap().may_apply_review());
            }
            _ => desktop::changed(),
        }
        state.lock().unwrap().end_review();
        let _ = self.update(state, saved_pairing());
    }
}

pub fn attach<'a>(
    app: &'a App<Wry>,
    builder: WebviewWindowBuilder<'a, Wry, App<Wry>>,
) -> tauri::Result<(WebviewWindowBuilder<'a, Wry, App<Wry>>, State)> {
    let saved = saved_pairing();
    let approved = saved.status() == LaptopPairing::Approved;
    let status = MenuItem::with_id(app, "pair-status", label(&saved), false, None::<&str>)?;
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
        "Approve or recover pairing…",
        !approved,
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
    let disconnect = MenuItem::with_id(app, "disconnect-pair", "Disconnect", true, None::<&str>)?;
    let group = Submenu::with_items(
        app,
        "Native session (no media)",
        true,
        &[
            &status,
            &refresh,
            &manage,
            &rename,
            &connect,
            &disconnect,
            &forget,
        ],
    )?;
    let menu = Menu::with_items(app, &[&group])?;
    let state: State = Arc::new(Mutex::new(SessionState::default()));
    let event_state = state.clone();
    let items = PairingMenu {
        displayed: Arc::new(Mutex::new(saved)),
        status,
        connect,
        manage,
        rename,
        forget,
    };
    let builder =
        builder
            .menu(menu)
            .on_menu_event(move |window, event| match event.id().as_ref() {
                "manage-pair" | "rename-pair" | "forget-pair" => {
                    items.review(
                        &event_state,
                        event.id().as_ref(),
                        window.hwnd().ok().map(|h| h.0 as isize),
                    );
                }
                "refresh-pair" => {
                    let _ = items.update(&event_state, saved_pairing());
                }
                "connect-pair" => {
                    // A queued menu event can outlive even an approved-to-approved rotation.
                    let pc = saved_pairing();
                    let current = pc == *items.displayed.lock().unwrap();
                    if !current
                        || pc.status() != LaptopPairing::Approved
                        || !event_state.lock().unwrap().idle()
                    {
                        let _ = items.update(&event_state, pc);
                        return;
                    }
                    let Some(attempt) = directory().and_then(|dir| pc.begin_connection(&dir).ok())
                    else {
                        let _ = items.update(&event_state, saved_pairing());
                        desktop::changed();
                        return;
                    };
                    let token = event_state.lock().unwrap().start(true);
                    let _ = items.update(&event_state, pc);
                    let Some(token) = token else { return };
                    let _ = window.set_title("Stream I/O — Connecting");
                    let window = window.clone();
                    let state = event_state.clone();
                    let items = items.clone();
                    thread::spawn(move || {
                        let result = attempt.connect(&token, || {
                            let state = state.clone();
                            let token = token.clone();
                            let target = window.clone();
                            let _ = window.run_on_main_thread(move || {
                                let eligible = state.lock().unwrap().may_show_connected(&token);
                                if eligible {
                                    let _ = target.set_title("Stream I/O — Connected (no media)");
                                }
                            });
                        });
                        let target = window.clone();
                        let _ = window.run_on_main_thread(move || {
                            let completion = state.lock().unwrap().complete(&token, result.is_ok());
                            match completion {
                                Completion::Ignore => (),
                                Completion::Closed => {
                                    let _ = target.close();
                                }
                                Completion::Disconnected => {
                                    let _ = target.set_title("Stream I/O — Disconnected");
                                    let _ = items.update(&state, saved_pairing());
                                }
                                Completion::Failed => {
                                    let _ = target.set_title("Stream I/O — Connection failed");
                                    let _ = items.update(&state, saved_pairing());
                                }
                            }
                        });
                    });
                }
                "disconnect-pair" => {
                    let cancelled = event_state.lock().unwrap().disconnect();
                    if cancelled {
                        let _ = window.set_title("Stream I/O — Disconnecting");
                    }
                }
                _ => (),
            });
    Ok((builder, state))
}

pub fn install_close(window: &tauri::WebviewWindow, state: State) {
    let _ = window.set_title("Stream I/O — Disconnected");
    window.on_window_event(move |event| {
        if let tauri::WindowEvent::CloseRequested { api, .. } = event {
            let pending = state.lock().unwrap().close_requested();
            if pending {
                api.prevent_close();
            }
        }
    });
}
