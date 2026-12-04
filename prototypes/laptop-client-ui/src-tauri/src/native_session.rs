//! Explicit native menu; no WebView command or address input is exposed.
use std::{
    path::PathBuf,
    sync::{Arc, Mutex},
    thread,
};
use stream_io_laptop_shell::session_state::{Completion, SessionState};
use tauri::{
    App, WebviewWindowBuilder, Wry,
    menu::{Menu, MenuItem, Submenu},
};

type State = Arc<Mutex<SessionState>>;

pub fn attach<'a>(
    app: &'a App<Wry>,
    builder: WebviewWindowBuilder<'a, Wry, App<Wry>>,
) -> tauri::Result<(WebviewWindowBuilder<'a, Wry, App<Wry>>, State)> {
    let connect = MenuItem::with_id(
        app,
        "connect-pair",
        "Connect to paired GameDesktop",
        true,
        None::<&str>,
    )?;
    let disconnect = MenuItem::with_id(app, "disconnect-pair", "Disconnect", true, None::<&str>)?;
    let group = Submenu::with_items(app, "Session", true, &[&connect, &disconnect])?;
    let menu = Menu::with_items(app, &[&group])?;
    let state: State = Arc::new(Mutex::new(SessionState::default()));
    let event_state = state.clone();
    let builder =
        builder
            .menu(menu)
            .on_menu_event(move |window, event| match event.id().as_ref() {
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
                            let dir = std::env::var_os("STREAM_IO_PAIR_DIR")
                                .ok_or("missing STREAM_IO_PAIR_DIR")?;
                            let profile =
                                stream_io_native_session::Profile::load(&PathBuf::from(dir))?;
                            stream_io_native_session::connect(&profile, &token, |id| {
                                let state = state.clone();
                                let token = token.clone();
                                let target = window.clone();
                                let id = id.to_owned();
                                let _ = window.run_on_main_thread(move || {
                                    let eligible = state.lock().unwrap().may_show_connected(&token);
                                    if eligible {
                                        let _ = target
                                            .set_title(&format!("Stream I/O — Connected ({id})"));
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
    window.on_window_event(move |event| {
        if let tauri::WindowEvent::CloseRequested { api, .. } = event {
            let pending = state.lock().unwrap().close_requested();
            if pending {
                api.prevent_close();
            }
        }
    });
}
