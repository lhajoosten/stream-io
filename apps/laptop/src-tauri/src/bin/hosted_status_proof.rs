//! Separate local proof of a payload-closed host-to-WebView status path.

#![cfg_attr(windows, windows_subsystem = "windows")]

use std::{
    error::Error,
    ffi::c_void,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

use tauri::{
    Url, WebviewWindow, WebviewWindowBuilder, generate_context,
    webview::{NewWindowResponse, PageLoadEvent},
};

mod hosted_shell_proof;
#[path = "../offline_navigation.rs"]
mod offline_navigation;

type Trial<T> = Result<T, Box<dyn Error>>;

#[link(name = "user32")]
unsafe extern "system" {
    fn GetWindowThreadProcessId(window: isize, process: *mut u32) -> u32;
    fn GetAncestor(window: isize, flags: u32) -> isize;
}

#[link(name = "ole32")]
unsafe extern "system" {
    fn CoTaskMemFree(memory: *const c_void);
}

/// Microsoft owns the Source string allocation contract; this scope frees it.
struct SourceMemory(*const c_void);
impl Drop for SourceMemory {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { CoTaskMemFree(self.0) };
        }
    }
}

#[derive(Clone, Copy)]
enum Status {
    Ready,
    Playing,
}

impl Status {
    fn json(self) -> &'static str {
        match self {
            Self::Ready => r#"{"type":"streamio.fixed-preview.status","state":"ready"}"#,
            Self::Playing => r#"{"type":"streamio.fixed-preview.status","state":"playing"}"#,
        }
    }
}

fn exact_identity(label: &str, hwnd: isize, expected_main: isize) -> bool {
    label == "main" && hwnd != 0 && hwnd == expected_main
}

fn eligible(label: &str, hwnd: isize, expected_main: isize, url: &Url) -> bool {
    exact_identity(label, hwnd, expected_main) && offline_navigation::allow_embedded_navigation(url)
}

/// Read only a live COM Source allocation (or a known test buffer).
unsafe fn bounded_source(raw: *const u16) -> Trial<String> {
    if raw.is_null() {
        return Err("missing native document source".into());
    }
    // Source is a COM-allocated, NUL-terminated string. Stop at NUL and
    // reject whole strings beyond the fixed budget; never scan arbitrarily.
    let mut units = Vec::new();
    for index in 0..64 {
        let unit = unsafe { *raw.add(index) };
        if unit == 0 {
            return Ok(String::from_utf16(&units)?);
        }
        units.push(unit);
    }
    Err("native document source exceeded the fixed bound".into())
}

fn owned(handle: isize) -> bool {
    let mut process = 0;
    let thread = unsafe { GetWindowThreadProcessId(handle, &mut process) };
    thread != 0 && process == std::process::id()
}

fn preflight(window: &WebviewWindow, expected_main: isize) -> Trial<()> {
    let hwnd = window.hwnd()?.0 as isize;
    if !owned(hwnd) || !exact_identity(window.label(), hwnd, expected_main) {
        return Err("status target is not the exact owned embedded main WebView".into());
    }
    Ok(())
}

fn post_statuses(window: &WebviewWindow, expected_main: isize) -> Trial<()> {
    preflight(window, expected_main)?;
    let target = window.clone();
    window.with_webview(move |platform| {
        let deliver = || -> Trial<()> {
            preflight(&target, expected_main)?;
            // Controller, Source, settings read, and send stay on Tauri's
            // owning WebView thread; do not retain or export a COM pointer.
            let controller = platform.controller();
            let mut web_parent = Default::default();
            unsafe { controller.ParentWindow(&mut web_parent)? };
            let web_parent_hwnd = web_parent.0 as isize;
            const GA_ROOT: u32 = 2;
            if !owned(web_parent_hwnd)
                || unsafe { GetAncestor(web_parent_hwnd, GA_ROOT) } != expected_main
            {
                return Err("platform controller is not attached to the owned main root".into());
            }
            let core = unsafe { controller.CoreWebView2()? };
            let settings = unsafe { core.Settings()? };
            let mut messages = Default::default();
            unsafe { settings.IsWebMessageEnabled(&mut messages)? };
            if !messages.as_bool() {
                return Err("existing WebView web messages are unavailable".into());
            }

            // Keep the COM core and each source allocation on this thread;
            // only fixed status literals are sent after revalidating the target.
            let post = || -> Trial<()> {
                for status in [Status::Ready, Status::Playing] {
                    let mut source = Default::default();
                    let result = unsafe { core.Source(&mut source) };
                    let _allocation = SourceMemory(source.0.cast());
                    result?;
                    let url = Url::parse(&unsafe { bounded_source(source.0)? })?;
                    let hwnd = target.hwnd()?.0 as isize;
                    if !owned(hwnd) || !eligible(target.label(), hwnd, expected_main, &url) {
                        return Err("native document source no longer matches main".into());
                    }

                    // Reuse the locked pointer wrapper type, not the Source
                    // allocation. The stack-owned buffer is a fixed JSON
                    // literal plus terminator; no user or runtime interpolation.
                    let mut text: Vec<u16> = status.json().encode_utf16().chain([0]).collect();
                    source.0 = text.as_mut_ptr();
                    unsafe { core.PostWebMessageAsJson(source)? };
                }
                Ok(())
            };
            post()?;
            Ok(())
        };
        if deliver().is_err() {
            std::process::exit(1);
        }
    })?;
    Ok(())
}

fn check_fixed_guards() -> Trial<()> {
    let good = Url::parse("https://tauri.localhost/")?;
    if !eligible("main", 1, 1, &good)
        || eligible("decoy", 1, 1, &good)
        || eligible("main", 2, 1, &good)
        || eligible("main", 0, 0, &good)
    {
        return Err("unexpected status target guard result".into());
    }
    for uri in [
        "about:blank",
        "http://tauri.localhost/",
        "https://tauri.localhost.example.invalid/",
        "https://tauri.localhost:4000/",
        "https://user@tauri.localhost/",
        "https://tauri.localhost/other",
        "https://tauri.localhost/?next=main",
        "https://tauri.localhost/#seen",
    ] {
        if eligible("main", 1, 1, &Url::parse(uri)?) {
            return Err("unexpected status source guard result".into());
        }
    }
    let mut invalid_bound = vec![b'a' as u16; 64];
    invalid_bound.push(0);
    if unsafe {
        bounded_source(std::ptr::null()).is_ok() || bounded_source(invalid_bound.as_ptr()).is_ok()
    } {
        return Err("unexpected native source memory guard result".into());
    }
    Ok(())
}

fn verify_audit_assets(index: &[u8], script: &[u8]) -> Trial<()> {
    let html = std::str::from_utf8(index)?;
    if !html.contains("<h1>Fixed preview status audit</h1>")
        || !html.contains("Fixed preview audit listener ready")
        || !html.contains("src=\"./audit.js\"")
        || html.contains("Connect to your gaming PC")
        || script != include_bytes!("../../../hosted-status-assets/dist/audit.js")
    {
        return Err("compiled hosted audit assets do not match the fixed fixture".into());
    }
    Ok(())
}

fn verify_audit_context(context: &tauri::Context<tauri::Wry>) -> Trial<()> {
    use tauri::utils::config::FrontendDist;

    let config = context.config();
    if config.product_name.as_deref() != Some("Stream I/O Hosted Status Audit")
        || !matches!(&config.build.frontend_dist, Some(FrontendDist::Directory(path))
            if path == std::path::Path::new("../hosted-status-assets/dist"))
    {
        return Err("compiled Tauri context is not the fixed hosted audit".into());
    }
    let index = context
        .assets()
        .get(&"index.html".into())
        .ok_or("compiled hosted audit index is missing")?;
    let script = context
        .assets()
        .get(&"audit.js".into())
        .ok_or("compiled hosted audit script is missing")?;
    verify_audit_assets(index.as_ref(), script.as_ref())
}

fn verify_decoy(
    app: &tauri::App,
    config: &tauri::utils::config::WindowConfig,
    hwnd: isize,
) -> Trial<()> {
    // A real, same-origin sibling must remain ineligible. It never
    // receives an event, is hidden, and is closed during setup.
    let mut decoy = config.clone();
    decoy.label = "status-decoy".into();
    decoy.visible = false;
    let decoy = WebviewWindowBuilder::from_config(app, &decoy)?
        .on_navigation(offline_navigation::allow_embedded_navigation)
        .on_new_window(|_, _| NewWindowResponse::Deny)
        .on_download(|_, _| false)
        .build()?;
    let decoy_hwnd = decoy.hwnd()?.0 as isize;
    if decoy_hwnd == hwnd || !owned(decoy_hwnd) || post_statuses(&decoy, hwnd).is_ok() {
        return Err("auxiliary WebView was not rejected".into());
    }
    decoy.close()?;

    Ok(())
}

fn main() -> Trial<()> {
    hosted_shell_proof::scratch()?;
    check_fixed_guards()?;
    // The pinned codegen reads conventional tauri.conf.json and merges TAURI_CONFIG.
    // Prove the resulting embedded config and assets before creating any HWND.
    let context = generate_context!();
    verify_audit_context(&context)?;

    tauri::Builder::default()
        .setup(|app| {
            let config = &app.config().app.windows[0];
            let loaded = Arc::new(AtomicBool::new(false));
            let finished = Arc::clone(&loaded);
            let main = WebviewWindowBuilder::from_config(app, config)?
                .on_navigation(offline_navigation::allow_embedded_navigation)
                .on_new_window(|_, _| NewWindowResponse::Deny)
                .on_download(|_, _| false)
                .on_page_load(move |_, payload| {
                    if matches!(payload.event(), PageLoadEvent::Finished)
                        && offline_navigation::allow_embedded_navigation(payload.url())
                    {
                        finished.store(true, Ordering::Release);
                    }
                })
                .build()?;
            let hwnd = main.hwnd()?.0 as isize;
            if !owned(hwnd) {
                return Err("status main is not owned".into());
            }

            verify_decoy(app, config, hwnd)?;

            // Do not block or construct a window in a page-load callback.
            // Wait off-thread for bounded page readiness, then dispatch to
            // the owned WebView thread using the pinned platform API.
            thread::Builder::new().spawn(move || {
                let deadline = Instant::now() + Duration::from_secs(8);
                while !loaded.load(Ordering::Acquire) {
                    if Instant::now() >= deadline {
                        std::process::exit(1);
                    }
                    thread::sleep(Duration::from_millis(20));
                }
                if post_statuses(&main, hwnd).is_err() {
                    std::process::exit(1);
                }
            })?;
            Ok(())
        })
        .run(context)?;
    Ok(())
}
