//! Explicit native menu; no WebView command or address input is exposed.
use std::{
    sync::{Arc, Mutex},
    thread,
};
use stream_io_laptop_shell::session_state::{Completion, SessionState};
use stream_io_native_session::{Role, desktop};
use tauri::{
    App, WebviewWindowBuilder, Wry,
    menu::{Menu, MenuItem, Submenu},
};

type State = Arc<Mutex<SessionState>>;

pub fn attach<'a>(
    app: &'a App<Wry>,
    builder: WebviewWindowBuilder<'a, Wry, App<Wry>>,
) -> tauri::Result<(WebviewWindowBuilder<'a, Wry, App<Wry>>, State)> {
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
        true,
        None::<&str>,
    )?;
    let disconnect = MenuItem::with_id(app, "disconnect-pair", "Disconnect", true, None::<&str>)?;
    let group = Submenu::with_items(
        app,
        "Native session (no media)",
        true,
        &[&pairing, &connect, &disconnect],
    )?;
    let menu = Menu::with_items(app, &[&group])?;
    let state: State = Arc::new(Mutex::new(SessionState::default()));
    let event_state = state.clone();
    let builder =
        builder
            .menu(menu)
            .on_menu_event(move |window, event| match event.id().as_ref() {
                "manage-pair" => desktop::manage(Role::Laptop),
                "connect-pair" => {
                    let token = event_state.lock().unwrap().start();
                    let Some(token) = token else {
                        return;
                    };
                    let _ = window.set_title("Stream I/O — Connecting");
                    let window = window.clone();
                    let state = event_state.clone();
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
                                }
                                Completion::Failed => {
                                    let _ = target.set_title("Stream I/O — Connection failed");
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
