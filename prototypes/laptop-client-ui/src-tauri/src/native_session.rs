//! Explicit native menu; no WebView command or address input is exposed.
use std::{
    sync::{Arc, Mutex},
    thread,
};
use stream_io_laptop_shell::session_state::{Completion, SessionState};
use stream_io_native_session::{LaptopPairing, Role, desktop, laptop_pairing};
use tauri::{
    App, WebviewWindowBuilder, Wry,
    menu::{Menu, MenuItem, Submenu},
};

type State = Arc<Mutex<SessionState>>;

fn saved_pairing() -> LaptopPairing {
    use std::path::{Component, Prefix};
    let Ok(dir) = desktop::directory() else {
        return LaptopPairing::Unreadable;
    };
    // Never follow a UNC profile supplied through LOCALAPPDATA on launch.
    match dir.components().next() {
        Some(Component::Prefix(root))
            if matches!(root.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_)) =>
        {
            laptop_pairing(&dir)
        }
        _ => LaptopPairing::Unreadable,
    }
}

fn label(pairing: LaptopPairing) -> &'static str {
    match pairing {
        LaptopPairing::Missing => "No pairing saved on this laptop",
        LaptopPairing::Approved => "Approved here — PC availability unchecked",
        LaptopPairing::Revoked => "Pairing revoked on this laptop",
        LaptopPairing::Unreadable => "Cannot read local pairing — check and refresh",
    }
}

#[derive(Clone)]
struct PairingMenu {
    status: MenuItem<Wry>,
    connect: MenuItem<Wry>,
}

impl PairingMenu {
    fn update(&self, state: &State, pairing: LaptopPairing) -> tauri::Result<()> {
        let approved = pairing == LaptopPairing::Approved;
        let enabled = state.lock().unwrap().can_connect(approved);
        self.connect.set_enabled(enabled)?;
        self.status.set_text(label(pairing))
    }
}

pub fn attach<'a>(
    app: &'a App<Wry>,
    builder: WebviewWindowBuilder<'a, Wry, App<Wry>>,
) -> tauri::Result<(WebviewWindowBuilder<'a, Wry, App<Wry>>, State)> {
    let saved = saved_pairing();
    let status = MenuItem::with_id(app, "pair-status", label(saved), false, None::<&str>)?;
    let refresh = MenuItem::with_id(
        app,
        "refresh-pair",
        "Refresh local pairing",
        true,
        None::<&str>,
    )?;
    let pairing = MenuItem::with_id(
        app,
        "manage-pair",
        "Approve or revoke pairing…",
        true,
        None::<&str>,
    )?;
    let connect = MenuItem::with_id(
        app,
        "connect-pair",
        "Connect to paired gaming PC",
        saved == LaptopPairing::Approved,
        None::<&str>,
    )?;
    let disconnect = MenuItem::with_id(app, "disconnect-pair", "Disconnect", true, None::<&str>)?;
    let group = Submenu::with_items(
        app,
        "Native session (no media)",
        true,
        &[&status, &refresh, &pairing, &connect, &disconnect],
    )?;
    let menu = Menu::with_items(app, &[&group])?;
    let state: State = Arc::new(Mutex::new(SessionState::default()));
    let event_state = state.clone();
    let items = PairingMenu { status, connect };
    let builder =
        builder
            .menu(menu)
            .on_menu_event(move |window, event| match event.id().as_ref() {
                "manage-pair" | "refresh-pair" => {
                    if event.id().as_ref() == "manage-pair" {
                        desktop::manage(Role::Laptop);
                    }
                    let _ = items.update(&event_state, saved_pairing());
                }
                "connect-pair" => {
                    // A queued menu event can outlive the displayed approval.
                    let saved = saved_pairing();
                    let token = event_state
                        .lock()
                        .unwrap()
                        .start(saved == LaptopPairing::Approved);
                    let _ = items.update(&event_state, saved);
                    let Some(token) = token else {
                        return;
                    };
                    let _ = window.set_title("Stream I/O — Connecting");
                    let window = window.clone();
                    let state = event_state.clone();
                    let items = items.clone();
                    thread::spawn(move || {
                        let result = (|| {
                            let dir = desktop::directory()?;
                            stream_io_native_session::connect(&dir, &token, || {
                                let state = state.clone();
                                let token = token.clone();
                                let target = window.clone();
                                let _ = window.run_on_main_thread(move || {
                                    let eligible = state.lock().unwrap().may_show_connected(&token);
                                    if eligible {
                                        let _ =
                                            target.set_title("Stream I/O — Connected (no media)");
                                    }
                                });
                            })
                        })();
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
