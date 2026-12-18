#![cfg_attr(all(windows, not(test)), windows_subsystem = "windows")]

#[cfg(not(windows))]
compile_error!("The laptop shell is currently qualified only on Windows.");

use tauri::{Context, Wry, generate_context};
#[cfg(not(feature = "private-fixed-preview"))]
use tauri::{WebviewWindowBuilder, webview::NewWindowResponse};

mod embedded_page;
mod native_page;
#[cfg(not(feature = "private-fixed-preview"))]
mod native_session;
mod offline_navigation;
#[cfg(feature = "private-fixed-preview")]
mod private_fixed_preview;
#[cfg(any(not(feature = "private-fixed-preview"), test))]
use offline_navigation::allow_embedded_navigation;

fn shell_context() -> Context<Wry> {
    generate_context!(assets = native_page::PAGE)
}

#[cfg(not(feature = "private-fixed-preview"))]
fn main() {
    tauri::Builder::default()
        .setup(|app| {
            let config = &app.config().app.windows[0];
            let builder = WebviewWindowBuilder::from_config(app, config)?;
            let (builder, state) = native_session::attach(app, builder)?;
            let window = builder
                .on_navigation(allow_embedded_navigation)
                .on_new_window(|_, _| NewWindowResponse::Deny)
                .on_download(|_, _| false)
                .build()?;
            native_session::install_close(&window, state);
            Ok(())
        })
        .run(shell_context())
        .expect("could not run the Stream I/O laptop shell");
}

#[cfg(feature = "private-fixed-preview")]
fn main() {
    private_fixed_preview::run(shell_context()).expect("could not run the private fixed preview");
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;
    use tauri::{
        Url,
        utils::{
            assets::AssetKey,
            config::{FrontendDist, WebviewUrl},
        },
    };

    #[test]
    fn exact_embedded_origin_and_paths_only() {
        for good in [
            "https://tauri.localhost/",
            "https://tauri.localhost/index.html",
        ] {
            assert!(allow_embedded_navigation(&Url::parse(good).unwrap()));
        }
        for bad in [
            "http://tauri.localhost/",
            "https://tauri.localhost:4000/",
            "https://tauri.localhost.example.invalid/",
            "https://example.invalid/",
            "https://user@tauri.localhost/",
            "https://tauri.localhost/other",
            "https://tauri.localhost/?address=host",
            "https://tauri.localhost/#other",
            "http://127.0.0.1:5173/",
            "about:blank",
            "file:///C:/Windows/",
        ] {
            assert!(
                !allow_embedded_navigation(&Url::parse(bad).unwrap()),
                "{bad}"
            );
        }
    }

    #[test]
    fn shell_config_is_local_and_has_no_permissions() {
        let context = shell_context();
        let config = context.config();
        assert_eq!(config.identifier, "nl.lucjoosten.stream-io.laptop-demo");
        assert!(
            matches!(&config.build.frontend_dist, Some(FrontendDist::Directory(path))
            if path == Path::new("../dist-native"))
        );
        assert_eq!(config.app.windows.len(), 1);
        let window = &config.app.windows[0];
        assert_eq!(window.label, "main");
        assert!(!window.create);
        assert!(!window.drag_drop_enabled);
        assert!(window.use_https_scheme);
        assert!(matches!(&window.url, WebviewUrl::App(path) if path == Path::new("index.html")));
        assert!(!config.app.with_global_tauri);
        assert!(config.app.security.capabilities.is_empty());
        assert!(
            !Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("capabilities")
                .exists()
        );
        assert!(config.build.dev_url.is_none());
        assert!(!config.bundle.active);
        assert!(config.bundle.external_bin.is_none());
        let csp = config.app.security.csp.as_ref().unwrap().to_string();
        assert!(
            csp.split(';')
                .any(|directive| directive.trim() == "connect-src 'none'")
        );
    }

    #[test]
    fn shell_context_serves_only_connection_instructions() {
        let context = shell_context();
        let assets = context.assets();
        assert_eq!(assets.iter().count(), 2);
        assert!(assets.get(&AssetKey::from("/setup.js")).is_none());
        assert!(assets.get(&AssetKey::from("/setup.css")).is_none());
        let html = assets.get(&AssetKey::from("/index.html")).unwrap();
        let html = std::str::from_utf8(&html).unwrap();
        assert!(html.contains("Connect to your gaming PC"));
        assert!(html.contains("Confirm both devices"));
        assert!(html.contains("Stop or try again"));
        let (_, steps) = html.split_once("Wait for laptop").unwrap();
        let (_, end) = steps.split_once("Connect to paired gaming PC").unwrap();
        assert!(end.contains("60 seconds"));
        assert!(end.contains("Disconnect"));
        assert!(end.contains("<strong>Stop</strong>"));
        assert!(end.contains("Wait for laptop"));
        assert!(html.contains("Refresh local pairing"));
        assert!(html.contains("Rename this PC"));
        assert!(html.contains("disconnect first"));
        assert!(html.contains("Forget this PC"));
        assert!(!html.contains("<script"));
        assert!(!html.contains("<button"));
        assert!(!html.contains("<form"));
        assert!(assets.get(&AssetKey::from("/session.css")).is_some());
    }
}
