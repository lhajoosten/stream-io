#![cfg_attr(all(windows, not(test)), windows_subsystem = "windows")]

#[cfg(not(any(windows, test)))]
compile_error!("The setup window requires Windows.");

#[path = "setup_window/control.rs"]
mod control;

#[cfg(windows)]
#[path = "../offline_navigation.rs"]
mod offline_navigation;

#[cfg(windows)]
use offline_navigation::allow_embedded_navigation;
#[cfg(windows)]
use std::{
    borrow::Cow,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
};

#[cfg(windows)]
use tauri::{
    Assets, Context, Url, WebviewWindowBuilder, WindowEvent, Wry, generate_context,
    ipc::InvokeBody,
    utils::{
        assets::{AssetKey, AssetsIter, CspHash},
        config::Csp,
    },
    webview::NewWindowResponse,
};

// The IPC-enabled window serves its own setup assets.
#[cfg(windows)]
struct SetupPage;
#[cfg(windows)]
const FILES: [(&str, &[u8]); 3] = [
    (
        "/index.html",
        include_bytes!("../../../dist-setup/index.html"),
    ),
    ("/setup.js", include_bytes!("../../../dist-setup/setup.js")),
    (
        "/setup.css",
        include_bytes!("../../../dist-setup/setup.css"),
    ),
];

#[cfg(windows)]
impl Assets<Wry> for SetupPage {
    fn get(&self, key: &AssetKey) -> Option<Cow<'_, [u8]>> {
        FILES
            .iter()
            .find(|(path, _)| *path == key.as_ref())
            .map(|(_, bytes)| Cow::Borrowed(*bytes))
    }

    fn iter(&self) -> Box<AssetsIter<'_>> {
        Box::new(
            FILES
                .into_iter()
                .map(|(path, bytes)| (Cow::Borrowed(path), Cow::Borrowed(bytes))),
        )
    }

    fn csp_hashes(&self, _: &AssetKey) -> Box<dyn Iterator<Item = CspHash<'_>> + '_> {
        Box::new(std::iter::empty())
    }
}

#[cfg(windows)]
fn context(title: &str) -> Context<Wry> {
    let mut context = generate_context!(assets = SetupPage);
    let config = context.config_mut();
    config.identifier = "nl.lucjoosten.stream-io.setup-window".into();
    config.app.windows[0].title = title.into();
    config.app.windows[0].width = 860.0;
    // The pinned WebView2 bridge maps the in-process IPC protocol to this
    // exact origin. No remote endpoints or Tauri plugin permissions.
    config.app.security.csp = Some(Csp::Policy(
        "default-src 'none'; script-src 'self'; style-src 'self'; connect-src https://ipc.localhost; object-src 'none'; base-uri 'none'; frame-src 'none'; form-action 'none'".into()
    ));
    context
}

#[cfg(windows)]
fn allowed(label: &str, url: &Url, body: &InvokeBody) -> bool {
    label == "main"
        && allow_embedded_navigation(url)
        && matches!(body, InvokeBody::Json(value) if value.as_object().is_some_and(|o| o.is_empty()))
}

#[cfg(windows)]
fn main() {
    use control::{Controller, DesktopReply, Reply};
    let controller = Controller::new(std::env::args_os().skip(1));
    let script = controller.initialization();
    let title = controller.title();
    let state = Arc::new(Mutex::new(controller));
    let handler = Arc::clone(&state);
    tauri::Builder::default()
        .invoke_handler(move |invoke| {
            let view = invoke.message.webview_ref();
            // Drop the state lock before responding. A delayed poll
            // reply must not keep Stop from reaching the worker.
            let reply = if view
                .url()
                .is_ok_and(|url| allowed(view.label(), &url, invoke.message.payload()))
            {
                handler
                    .lock()
                    .ok()
                    .and_then(|mut window| window.command(invoke.message.command()))
            } else {
                None
            };
            match reply {
                Some(Reply::Export(role, export)) => {
                    tauri::async_runtime::spawn_blocking(move || match export(role) {
                        Ok(counts) => invoke.resolver.resolve(counts),
                        Err(_) => invoke.resolver.reject("Diagnostics export unavailable"),
                    });
                }
                Some(Reply::Replay(reply)) => invoke.resolver.resolve(reply),
                Some(Reply::Live(reply)) => invoke.resolver.resolve(*reply),
                Some(Reply::Home(reply)) => invoke.resolver.resolve(reply),
                Some(Reply::Desktop(reply, history)) => {
                    match reply {
                        DesktopReply::State(label) => invoke.resolver.resolve((label, (), history)),
                        DesktopReply::Failed(label, stage) => {
                            invoke.resolver.resolve((label, stage, history))
                        }
                        DesktopReply::Encode(label, streaming, detail) => invoke
                            .resolver
                            .resolve((label, ("encode", streaming, detail), history)),
                        DesktopReply::Listed(list) => invoke.resolver.resolve(("listed", list)),
                        DesktopReply::Complete(counts) => {
                            invoke.resolver.resolve(("complete", counts, history))
                        }
                    }
                }
                None => invoke.resolver.reject("Setup action unavailable"),
            }
            true
        })
        .setup(move |app| {
            let opened = AtomicBool::new(false);
            let window = WebviewWindowBuilder::from_config(app, &app.config().app.windows[0])?
                .initialization_script(script)
                .incognito(true)
                .devtools(false)
                .on_navigation(move |url| {
                    allow_embedded_navigation(url) && !opened.swap(true, Ordering::Relaxed)
                })
                .on_new_window(|_, _| NewWindowResponse::Deny)
                .on_download(|_, _| false)
                .build()?;
            window.on_window_event(move |event| {
                if let WindowEvent::CloseRequested { api, .. } = event
                    && !state.lock().is_ok_and(|mut window| window.allow_close())
                {
                    api.prevent_close();
                }
            });
            Ok(())
        })
        .run(context(title))
        .expect("could not run the setup window");
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn only_argument_free_invocations_from_the_main_page() {
        let json = |body: &str| InvokeBody::Json(body.parse().unwrap());
        let index = Url::parse("https://tauri.localhost/index.html").unwrap();
        assert!(allowed("main", &index, &json("{}")));
        assert!(!allowed("other", &index, &json("{}")));
        for arg in [r#"{"argv":["private"]}"#, "null", "[]", "true", "1"] {
            assert!(!allowed("main", &index, &json(arg)));
        }
        assert!(!allowed("main", &index, &InvokeBody::Raw(Vec::new())));
        for origin in [
            "http://tauri.localhost/",
            "https://tauri.localhost.example.invalid/",
            "https://tauri.localhost:4191/",
            "https://tauri.localhost/?run",
            "https://tauri.localhost/#run",
            "https://tauri.localhost/setup.js",
            "file:///index.html",
        ] {
            assert!(!allowed("main", &Url::parse(origin).unwrap(), &json("{}")));
        }
    }

    #[test]
    fn setup_only_context() {
        let context = context("Stream I/O");
        let config = context.config();
        let window = &config.app.windows[0];
        assert_eq!(window.title, "Stream I/O");
        // The native dialogs load this same embedded group icon by ID.
        assert!(context.default_window_icon().is_some());
        let icon = tauri::image::Image::from_icon_resource(32512u16, 32, 32).unwrap();
        assert!(
            icon.rgba()
                .chunks_exact(4)
                .any(|pixel| pixel == [86, 217, 198, 255])
        );
        assert_eq!(config.app.windows.len(), 1);
        assert!(window.use_https_scheme && !window.create && !window.drag_drop_enabled);
        assert_eq!(window.label, "main");
        assert!(!config.app.with_global_tauri);
        assert!(config.app.security.capabilities.is_empty());
        assert!(config.build.dev_url.is_none());
        assert!(config.bundle.external_bin.is_none());
        assert!(
            config
                .app
                .security
                .csp
                .as_ref()
                .unwrap()
                .to_string()
                .contains("connect-src https://ipc.localhost;")
        );
        let assets = context.assets();
        assert_eq!(assets.iter().count(), 3);
        let html = assets.get(&AssetKey::from("/index.html")).unwrap();
        let html = std::str::from_utf8(&html).unwrap();
        assert!(html.contains("<title>Stream I/O · Setup test</title>"));
        for name in ["/setup.js", "/setup.css"] {
            assert!(html.contains(name) && assets.get(&AssetKey::from(name)).is_some());
        }
    }
}
