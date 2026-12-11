//! Test-only example compiled against the separately pinned Wry source and lock.
use std::{
    cell::Cell,
    error::Error,
    fs::{File, OpenOptions},
    io::Write,
    num::NonZeroIsize,
    path::PathBuf,
    rc::Rc,
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Foundation::{CO_E_NOTINITIALIZED, HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM},
        Graphics::Gdi::MapWindowPoints,
        System::{
            Com::{APTTYPE, APTTYPE_MAINSTA, APTTYPE_STA, APTTYPEQUALIFIER, CoGetApartmentType},
            LibraryLoader::GetModuleHandleW,
        },
        UI::WindowsAndMessaging::*,
    },
    core::{PCWSTR, w},
};
use wry::{
    NewWindowResponse, PageLoadEvent, PermissionResponse, Rect, WebContext, WebView,
    WebViewBuilder, WebViewBuilderExtWindows, WebViewExtWindows,
    dpi::{PhysicalPosition, PhysicalSize},
    raw_window_handle::{HandleError, HasWindowHandle, WindowHandle, Win32WindowHandle},
};

pub(crate) type TestResult<T = ()> = Result<T, Box<dyn Error>>;
const CLASS: PCWSTR = w!("StreamIOFixtureWindow");
const CARD: &str = r#"<!doctype html><meta charset="utf-8">
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; form-action 'none'; base-uri 'none'">
<title>Stream I/O fixture</title><p>Embedded controls fixture</p>
<button type="button">Sample control (no action)</button>"#;

unsafe extern "system" fn window_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

pub(crate) struct OwnedWindow(pub(crate) HWND);
impl Drop for OwnedWindow {
    fn drop(&mut self) {
        unsafe { let _ = DestroyWindow(self.0); }
    }
}
impl HasWindowHandle for OwnedWindow {
    fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
        let handle = NonZeroIsize::new(self.0.0 as isize).ok_or(HandleError::Unavailable)?;
        Ok(unsafe { WindowHandle::borrow_raw(Win32WindowHandle::new(handle).into()) })
    }
}

fn pump() {
    let mut msg = MSG::default();
    // This dedicated GUI thread only owns fixture and WebView2 windows.
    for _ in 0..64 {
        unsafe {
            if !PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                break;
            }
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}

pub(crate) fn wait_for(mut condition: impl FnMut() -> bool) -> TestResult {
    let deadline = Instant::now() + Duration::from_secs(2);
    loop {
        pump();
        if condition() {
            return Ok(());
        }
        if Instant::now() >= deadline {
            return Err("window predicate timed out".into());
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

pub(crate) fn owned_panel(panel: HWND, parent: HWND) -> bool {
    let mut owner = 0;
    unsafe {
        GetWindowThreadProcessId(panel, Some(&mut owner)) != 0
            && owner == std::process::id()
            && GetAncestor(panel, GA_PARENT) == parent
    }
}

pub(crate) fn client(parent: HWND) -> TestResult<(i32, i32)> {
    let mut rect = RECT::default();
    unsafe { GetClientRect(parent, &mut rect)?; }
    Ok((rect.right, rect.bottom))
}

pub(crate) fn bounds(panel: HWND, parent: HWND) -> TestResult<[i32; 4]> {
    let mut screen = RECT::default();
    unsafe { GetWindowRect(panel, &mut screen)?; }
    let mut corners = [
        POINT { x: screen.left, y: screen.top },
        POINT { x: screen.right, y: screen.bottom },
    ];
    unsafe { MapWindowPoints(None, Some(parent), &mut corners); }
    Ok([corners[0].x, corners[0].y, corners[1].x, corners[1].y])
}

pub(crate) fn layout(
    stage: &str,
    parent: HWND,
    web_child: HWND,
    swatch: HWND,
    webview: &WebView,
    receipt: &mut Vec<String>,
) -> TestResult<(i32, i32)> {
    let (width, height) = client(parent)?;
    if width < 100 || height < 100 || web_child == swatch
        || !owned_panel(web_child, parent) || !owned_panel(swatch, parent)
    {
        return Err("invalid or unowned fixture geometry".into());
    }
    let midpoint = width / 2;
    let left = [0, 0, midpoint - 4, height];
    let right = [midpoint + 4, 0, width, height];
    webview.set_bounds(Rect {
        position: PhysicalPosition::new(0, 0).into(),
        size: PhysicalSize::new((midpoint - 4) as u32, height as u32).into(),
    })?;
    unsafe {
        SetWindowPos(swatch, None, right[0], 0, width - right[0], height,
                     SWP_NOACTIVATE | SWP_NOZORDER)?;
    }
    wait_for(|| unsafe {
        IsWindowVisible(web_child).as_bool() && IsWindowVisible(swatch).as_bool()
            && bounds(web_child, parent).is_ok_and(|v| v == left)
            && bounds(swatch, parent).is_ok_and(|v| v == right)
    })?;
    receipt.push(format!("geometry {stage} parent={width}x{height} web={left:?} swatch={right:?}"));
    Ok((width, height))
}

fn mark(journal: &mut File, phase: &'static [u8]) -> TestResult {
    // All call sites supply one fixed LF-terminated label. File is unbuffered.
    journal.write_all(phase)?;
    Ok(())
}

pub(crate) fn create_parent() -> TestResult<(OwnedWindow, HINSTANCE)> {
    let module = unsafe { GetModuleHandleW(None)? }.into();
    let class = WNDCLASSW { lpfnWndProc: Some(window_proc), hInstance: module,
                            lpszClassName: CLASS, ..Default::default() };
    if unsafe { RegisterClassW(&class) } == 0 {
        return Err("cannot register fixture class".into());
    }
    let parent = OwnedWindow(unsafe {
        CreateWindowExW(WINDOW_EX_STYLE::default(), CLASS, w!("Stream I/O geometry fixture"),
                        WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN, 60, 60, 760, 500,
                        None, None, Some(module), None)?
    });
    Ok((parent, module))
}

pub(crate) fn unregister_parent(module: HINSTANCE) -> TestResult {
    unsafe { UnregisterClassW(CLASS, Some(module))?; }
    Ok(())
}

pub(crate) fn build_card(
    parent: &OwnedWindow,
    context: &mut WebContext,
    load_flag: Rc<Cell<bool>>,
    receipt: &mut Vec<String>,
) -> TestResult<WebView> {
    let builder = WebViewBuilder::new_with_web_context(context)
        .with_html(CARD)
        .with_incognito(true)
        .with_devtools(false)
        .with_default_context_menus(false)
        .with_permission_handler(|_| PermissionResponse::Deny)
        .with_on_page_load_handler(move |event, url| {
            if matches!(event, PageLoadEvent::Finished) && url == "about:blank" {
                load_flag.set(true);
            }
        })
        .with_focused(false)
        .with_navigation_handler(|url| url == "about:blank")
        .with_new_window_req_handler(|_, _| NewWindowResponse::Deny)
        .with_download_started_handler(|_, _| false);
    let start = Instant::now();
    let webview = builder.build_as_child(parent)?;
    receipt.push(format!("Wry build_ms={}", start.elapsed().as_millis()));
    Ok(webview)
}

pub(crate) fn resize_parent(parent_handle: HWND) -> TestResult {
    unsafe {
        SetWindowPos(parent_handle, None, 0, 0, 840, 560,
                     SWP_NOMOVE | SWP_NOACTIVATE | SWP_NOZORDER)?;
    }
    Ok(())
}

pub(crate) fn reset_child_rects(
    webview: &WebView, parent_handle: HWND, web_child: HWND, swatch_handle: HWND,
) -> TestResult {
    // Deliberately perturb the two children after restore so success requires
    // actual reapplication, not just observing rectangles left by the resize.
    webview.set_bounds(Rect {
        position: PhysicalPosition::new(0, 0).into(),
        size: PhysicalSize::new(12, 12).into(),
    })?;
    unsafe { SetWindowPos(swatch_handle, None, 20, 20, 12, 12, SWP_NOACTIVATE | SWP_NOZORDER)?; }
    wait_for(|| bounds(web_child, parent_handle).is_ok_and(|r| r == [0, 0, 12, 12])
        && bounds(swatch_handle, parent_handle).is_ok_and(|r| r == [20, 20, 32, 32]))?;
    Ok(())
}

// Observe the caller's COM state without initializing or changing its apartment.
fn apartment_label() -> &'static str {
    let (mut apartment, mut qualifier) = (APTTYPE::default(), APTTYPEQUALIFIER::default());
    match unsafe { CoGetApartmentType(&mut apartment, &mut qualifier) } {
        Ok(()) if apartment == APTTYPE_STA || apartment == APTTYPE_MAINSTA => "sta",
        Ok(()) => "non_sta",
        Err(error) if error.code() == CO_E_NOTINITIALIZED => "not_initialized",
        Err(_) => "query_failed",
    }
}

fn run(profile: PathBuf, receipt: &mut Vec<String>, journal: &mut File) -> TestResult {
    let (parent, module) = create_parent()?;
    let parent_handle = parent.0;
    // The native STATIC black-rectangle style paints one synthetic solid fill.
    const SS_BLACKRECT: WINDOW_STYLE = WINDOW_STYLE(0x0004);
    let swatch = OwnedWindow(unsafe {
        CreateWindowExW(WINDOW_EX_STYLE::default(), w!("STATIC"), PCWSTR::null(),
                        WS_CHILD | WS_VISIBLE | SS_BLACKRECT, 1, 1, 10, 10,
                        Some(parent_handle), None, Some(module), None)?
    });
    let swatch_handle = swatch.0;
    mark(journal, b"native_windows_ready\n")?;
    let mut context = WebContext::new(Some(profile));
    let loaded = Rc::new(Cell::new(false));
    journal.write_all(format!("webview_build_entered:{}\n", apartment_label()).as_bytes())?;
    let webview = build_card(&parent, &mut context, Rc::clone(&loaded), receipt)?;
    journal.write_all(format!("webview_built:{}\n", apartment_label()).as_bytes())?;
    let mut web_child = HWND::default();
    unsafe {
        webview.controller().ParentWindow(&mut web_child)?;
        let _ = ShowWindow(parent_handle, SW_SHOWNOACTIVATE);
    }
    mark(journal, b"card_wait_entered\n")?;
    wait_for(|| loaded.get())?;
    mark(journal, b"card_ready\n")?;
    receipt.push("geometry literal card loaded".to_owned());
    let initial = layout("initial", parent_handle, web_child, swatch_handle, &webview, receipt)?;
    mark(journal, b"initial_layout_ready\n")?;
    resize_parent(parent_handle)?;
    let resized = layout("resized", parent_handle, web_child, swatch_handle, &webview, receipt)?;
    if initial.0 == resized.0 || initial.1 == resized.1 {
        return Err("expected two distinct client extents".into());
    }
    mark(journal, b"resized_layout_ready\n")?;
    unsafe { let _ = ShowWindow(parent_handle, SW_MINIMIZE); }
    wait_for(|| unsafe { IsIconic(parent_handle).as_bool() })?;
    receipt.push("geometry minimized".to_owned());
    mark(journal, b"minimized\n")?;
    unsafe { let _ = ShowWindow(parent_handle, SW_RESTORE); }
    wait_for(|| unsafe { !IsIconic(parent_handle).as_bool() })?;
    reset_child_rects(&webview, parent_handle, web_child, swatch_handle)?;
    let restored = layout("restored", parent_handle, web_child, swatch_handle, &webview, receipt)?;
    if restored != resized {
        return Err("restored parent did not recover its post-resize client size".into());
    }
    mark(journal, b"restored_layout_ready\n")?;
    mark(journal, b"webview_drop_entered\n")?;
    drop(webview);
    mark(journal, b"webview_dropped\n")?;
    drop(swatch);
    drop(parent);
    wait_for(|| unsafe {
        !IsWindow(Some(web_child)).as_bool() && !IsWindow(Some(swatch_handle)).as_bool()
            && !IsWindow(Some(parent_handle)).as_bool()
    })?;
    unregister_parent(module)?;
    mark(journal, b"owned_handles_closed\n")?;
    receipt.push("PASS: same-window geometry and owned handle teardown".to_owned());
    Ok(())
}

fn main() -> TestResult {
    // All paths derive from the runner's new scratch directory.
    let root = std::env::var_os("STREAM_IO_GEOMETRY_ROOT")
        .map(PathBuf::from).ok_or("missing disposable fixture root")?;
    let mut journal = OpenOptions::new().write(true).create_new(true).open(root.join("phase"))?;
    mark(&mut journal, b"entered\n")?;
    let runtime = wry::webview_version()?;
    if runtime.len() > 32 || runtime.split('.').count() != 4 ||
        !runtime.split('.').all(|part| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit()))
    {
        return Err("unexpected WebView2 version".into());
    }
    mark(&mut journal, b"runtime_ready\n")?;
    let mut receipt = vec![format!("WebView2 {runtime}")];
    run(root.join("profile"), &mut receipt, &mut journal)?;
    // No success bytes exist until both owned child windows and the parent are gone.
    let mut file = OpenOptions::new().write(true).create_new(true).open(root.join("receipt"))?;
    writeln!(file, "{}", receipt.join("\n"))?;
    drop(file);
    mark(&mut journal, b"receipt_written\n")?;
    Ok(())
}
