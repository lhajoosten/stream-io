//! Hosted-only geometry experiment. The default laptop app does not build it.

#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(not(windows))]
compile_error!("The native layout experiment is Windows-only.");

use std::{env, error::Error, fs, os::windows::fs::MetadataExt, path::PathBuf, ptr};

use tauri::{
    PhysicalPosition, PhysicalSize, generate_context,
    webview::{NewWindowResponse, WebviewBuilder},
    window::WindowBuilder,
};

#[path = "../offline_navigation.rs"]
mod offline_navigation;
use offline_navigation::allow_demo_navigation;

type ProbeResult<T> = Result<T, Box<dyn Error>>;

const WS_CHILD: u32 = 0x4000_0000;
const WS_VISIBLE: u32 = 0x1000_0000;
const SS_BLACKRECT: u32 = 0x0000_0004;
const GAP: u32 = 8;
const MARKER: &str = "PASS hosted Tauri split layout";
const STATIC: [u16; 7] = [83, 84, 65, 84, 73, 67, 0];

#[repr(C)]
#[derive(Default)]
struct Rect {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}

#[repr(C)]
#[derive(Default)]
struct Point {
    x: i32,
    y: i32,
}

#[link(name = "user32")]
unsafe extern "system" {
    fn CreateWindowExW(
        ex_style: u32,
        class: *const u16,
        title: *const u16,
        style: u32,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
        parent: isize,
        menu: isize,
        instance: isize,
        parameter: *const std::ffi::c_void,
    ) -> isize;
    fn GetParent(window: isize) -> isize;
    fn GetWindowRect(window: isize, rect: *mut Rect) -> i32;
    fn ScreenToClient(window: isize, point: *mut Point) -> i32;
    fn IsWindowVisible(window: isize) -> i32;
    fn GetWindowThreadProcessId(window: isize, process: *mut u32) -> u32;
}

fn owned(window: isize) -> bool {
    let mut process = 0;
    let thread = unsafe { GetWindowThreadProcessId(window, &mut process) };
    thread != 0 && process == std::process::id()
}

/// This extra binary runs only from a throwaway hosted shell smoke directory.
fn scratch() -> ProbeResult<PathBuf> {
    if env::var("GITHUB_ACTIONS").as_deref() != Ok("true")
        || env::var("RUNNER_ENVIRONMENT").as_deref() != Ok("github-hosted")
        || env::var("RUNNER_OS").as_deref() != Ok("Windows")
        || env::args_os().count() != 1
    {
        return Err("only disposable hosted Windows geometry is allowed".into());
    }
    let root = env::current_dir()?;
    let temp = PathBuf::from(env::var_os("RUNNER_TEMP").ok_or("missing runner temp")?);
    let name = root
        .file_name()
        .and_then(|part| part.to_str())
        .unwrap_or("");
    let suffix = name.strip_prefix("stream-io-shell-smoke-").unwrap_or("");
    let metadata = fs::symlink_metadata(&root)?;
    if !metadata.is_dir()
        || metadata.file_attributes() & 0x400 != 0
        || root.canonicalize()?.parent() != Some(temp.canonicalize()?.as_path())
        || suffix.len() != 32
        || !suffix.bytes().all(|byte| byte.is_ascii_hexdigit())
    {
        return Err("invalid scratch root".into());
    }
    Ok(root)
}

/// Ask Win32 for the actual native child bounds in the parent coordinate space.
fn compare_native_bounds(
    window: isize,
    parent: isize,
    x: i32,
    width: i32,
    height: i32,
) -> ProbeResult<()> {
    let mut rect = Rect::default();
    let mut origin = Point::default();
    let mut corner = Point::default();
    // Only our newly created child and parent are involved.
    unsafe {
        if window == 0
            || !owned(window)
            || GetParent(window) != parent
            || IsWindowVisible(window) == 0
            || GetWindowRect(window, &mut rect) == 0
        {
            return Err("expected visible owned sibling".into());
        }
        origin.x = rect.left;
        origin.y = rect.top;
        corner.x = rect.right;
        corner.y = rect.bottom;
        if ScreenToClient(parent, &mut origin) == 0 || ScreenToClient(parent, &mut corner) == 0 {
            return Err("could not measure native sibling".into());
        }
    }
    if (origin.x, origin.y, corner.x, corner.y) != (x, 0, x + width, height) {
        return Err("unexpected native sibling geometry".into());
    }
    Ok(())
}

fn run(root: PathBuf) -> ProbeResult<()> {
    tauri::Builder::default()
        .setup(move |app| {
            let config = &app.config().app.windows[0];
            // Startup setup, not a synchronous command or menu/event callback.
            let window = WindowBuilder::from_config(app, config)?.build()?;
            let parent = window.hwnd()?.0 as isize;
            let size = window.inner_size()?;
            if !owned(parent)
                || !(640..=8192).contains(&size.width)
                || !(300..=4320).contains(&size.height)
            {
                return Err("invalid owned parent geometry".into());
            }
            let midpoint = size.width / 2;
            let web_size = PhysicalSize::new(midpoint - GAP / 2, size.height);
            let origin = PhysicalPosition::new(0, 0);
            let builder = WebviewBuilder::from_config(config)
                .on_navigation(allow_demo_navigation)
                .on_new_window(|_, _| NewWindowResponse::Deny)
                .on_download(|_, _| false);
            let view = window.add_child(builder, origin, web_size)?;
            if view.size()? != web_size || view.position()? != origin {
                return Err("unexpected WebView child bounds".into());
            }

            let x = i32::try_from(midpoint + GAP / 2)?;
            let width = i32::try_from(size.width - midpoint - GAP / 2)?;
            let height = i32::try_from(size.height)?;
            // The built-in STATIC class has no app-supplied callback. Win32
            // destroys this test-only child when the owned parent closes.
            let sibling = unsafe {
                CreateWindowExW(
                    0,
                    STATIC.as_ptr(),
                    ptr::null(),
                    WS_CHILD | WS_VISIBLE | SS_BLACKRECT,
                    x,
                    0,
                    width,
                    height,
                    parent,
                    0,
                    0,
                    ptr::null(),
                )
            };
            compare_native_bounds(sibling, parent, x, width, height)?;
            let mut receipt = fs::OpenOptions::new()
                .create_new(true)
                .write(true)
                .open(root.join("tauri-layout-receipt"))?;
            std::io::Write::write_all(&mut receipt, MARKER.as_bytes())?;
            Ok(())
        })
        .run(generate_context!())?;
    Ok(())
}

fn main() -> ProbeResult<()> {
    run(scratch()?)
}
