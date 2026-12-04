//! Explicit native menu; no WebView command or address input is exposed.
use std::{
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread,
};
use tauri::{
    App, WebviewWindowBuilder, Wry,
    menu::{Menu, MenuItem, Submenu},
};

pub type Active = Arc<Mutex<Option<Arc<AtomicBool>>>>;

pub fn attach<'a>(
    app: &App,
    builder: WebviewWindowBuilder<'a, Wry>,
) -> tauri::Result<(WebviewWindowBuilder<'a, Wry>, Active, Arc<AtomicBool>)> {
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
    let active: Active = Arc::new(Mutex::new(None));
    let closing = Arc::new(AtomicBool::new(false));
    let event_active = active.clone();
    let event_closing = closing.clone();
    let builder =
        builder
            .menu(menu)
            .on_menu_event(move |window, event| match event.id().as_ref() {
                "connect-pair" => {
                    let mut guard = event_active.lock().unwrap();
                    if guard.is_some() {
                        return;
                    }
                    let cancel = Arc::new(AtomicBool::new(false));
                    *guard = Some(cancel.clone());
                    let _ = window.set_title("Stream I/O — Connecting");
                    let window = window.clone();
                    let state = event_active.clone();
                    let closing = event_closing.clone();
                    thread::spawn(move || {
                        let result = (|| {
                            let dir = std::env::var_os("STREAM_IO_PAIR_DIR")
                                .ok_or("missing STREAM_IO_PAIR_DIR")?;
                            let profile =
                                stream_io_native_session::Profile::load(&PathBuf::from(dir))?;
                            stream_io_native_session::connect(&profile, &cancel, |id| {
                                let guard = state.lock().unwrap();
                                if !cancel.load(Ordering::Acquire)
                                    && guard.as_ref().is_some_and(|c| Arc::ptr_eq(c, &cancel))
                                {
                                    let _ =
                                        window.set_title(&format!("Stream I/O — Connected ({id})"));
                                }
                            })
                        })();
                        let mut guard = state.lock().unwrap();
                        if guard.as_ref().is_some_and(|c| Arc::ptr_eq(c, &cancel)) {
                            *guard = None;
                            let title = if result.is_ok() {
                                "Stream I/O — Disconnected"
                            } else {
                                "Stream I/O — Connection failed"
                            };
                            let _ = window.set_title(title);
                        }
                        drop(guard);
                        if closing.load(Ordering::Acquire) {
                            let _ = window.close();
                        }
                    });
                }
                "disconnect-pair" => {
                    if let Some(cancel) = event_active.lock().unwrap().as_ref() {
                        cancel.store(true, Ordering::Release);
                        let _ = window.set_title("Stream I/O — Disconnecting");
                    }
                }
                _ => (),
            });
    Ok((builder, active, closing))
}

pub fn install_close(window: &tauri::WebviewWindow, active: Active, closing: Arc<AtomicBool>) {
    window.on_window_event(move |event| {
        if let tauri::WindowEvent::CloseRequested { api, .. } = event {
            if let Some(cancel) = active.lock().unwrap().as_ref() {
                api.prevent_close();
                closing.store(true, Ordering::Release);
                cancel.store(true, Ordering::Release);
            }
        }
    });
}
