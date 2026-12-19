//! Local disposable geometry experiment. The default laptop app does not build it.

#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(not(windows))]
compile_error!("The native layout experiment is Windows-only.");

use std::{error::Error, fs, path::PathBuf, ptr};

use tauri::{
    PhysicalPosition, PhysicalSize, Rect as TauriRect, Webview, generate_context,
    webview::{NewWindowResponse, WebviewBuilder},
    window::WindowBuilder,
};

#[path = "../hosted_menu_intent.rs"]
mod hosted_menu_intent;
mod hosted_shell_proof;
#[path = "../offline_navigation.rs"]
mod offline_navigation;
use offline_navigation::allow_embedded_navigation;

type ProbeResult<T> = Result<T, Box<dyn Error>>;

const WS_CHILD: u32 = 0x4000_0000;
const WS_VISIBLE: u32 = 0x1000_0000;
const SS_BLACKRECT: u32 = 0x0000_0004;
const GAP: u32 = 8;
const MARKER: &str = "PASS hosted Tauri split layout initial-resized-minimized-restored";
const SWP_NOZORDER: u32 = 0x0004;
const SWP_NOACTIVATE: u32 = 0x0010;
const SWP_NOMOVE: u32 = 0x0002;
const SW_MINIMIZE: i32 = 6;
const SW_RESTORE: i32 = 9;
const STATIC: [u16; 7] = [83, 84, 65, 84, 73, 67, 0];

#[derive(Clone, Copy)]
struct Bounds {
    x: i32,
    y: i32,
    width: i32,
    height: i32,
}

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
    fn GetClientRect(window: isize, rect: *mut Rect) -> i32;
    fn IsIconic(window: isize) -> i32;
    fn ShowWindow(window: isize, command: i32) -> i32;
    fn SetWindowPos(
        window: isize,
        after: isize,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
        flags: u32,
    ) -> i32;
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

/// Ask Win32 for the actual native child bounds in the parent coordinate space.
fn compare_native_bounds(window: isize, parent: isize, bounds: Bounds) -> ProbeResult<()> {
    let Bounds {
        x,
        y,
        width,
        height,
    } = bounds;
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
    if (origin.x, origin.y, corner.x, corner.y) != (x, y, x + width, y + height) {
        return Err("unexpected native sibling geometry".into());
    }
    Ok(())
}

/// Resize only the parent or fixed sibling created by this probe.
fn move_owned(window: isize, bounds: Bounds, flags: u32) -> ProbeResult<()> {
    let Bounds {
        x,
        y,
        width,
        height,
    } = bounds;
    if !owned(window) || unsafe { SetWindowPos(window, 0, x, y, width, height, flags) } == 0 {
        return Err("could not reposition owned probe window".into());
    }
    Ok(())
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Split {
    web: PhysicalSize<u32>,
    pane_x: i32,
    pane_width: i32,
    height: i32,
}

impl Split {
    /// Measure the actual native client before deriving child rectangles.
    fn measure(parent: isize) -> ProbeResult<Self> {
        let mut client = Rect::default();
        if !owned(parent) || unsafe { GetClientRect(parent, &mut client) } == 0 {
            return Err("could not measure owned probe parent".into());
        }
        let width = u32::try_from(client.right)?;
        let height = u32::try_from(client.bottom)?;
        if !(640..=8192).contains(&width) || !(300..=4320).contains(&height) {
            return Err("invalid owned parent geometry".into());
        }

        let midpoint = width / 2;
        Ok(Self {
            web: PhysicalSize::new(midpoint - GAP / 2, height),
            pane_x: i32::try_from(midpoint + GAP / 2)?,
            pane_width: i32::try_from(width - midpoint - GAP / 2)?,
            height: client.bottom,
        })
    }

    /// Check both rendered-coordinate rectangles, not cached size requests.
    fn verify(self, view: &Webview, pane: isize, parent: isize) -> ProbeResult<()> {
        if view.size()? != self.web || view.position()? != PhysicalPosition::new(0, 0) {
            return Err("unexpected WebView child bounds".into());
        }
        compare_native_bounds(
            pane,
            parent,
            Bounds {
                x: self.pane_x,
                y: 0,
                width: self.pane_width,
                height: self.height,
            },
        )
    }

    /// The WebView and fixed sibling must be updated explicitly together.
    fn apply(self, view: &Webview, pane: isize, parent: isize) -> ProbeResult<()> {
        view.set_bounds(TauriRect {
            position: PhysicalPosition::new(0, 0).into(),
            size: self.web.into(),
        })?;
        move_owned(
            pane,
            Bounds {
                x: self.pane_x,
                y: 0,
                width: self.pane_width,
                height: self.height,
            },
            SWP_NOZORDER | SWP_NOACTIVATE,
        )?;
        self.verify(view, pane, parent)
    }
}

/// Demonstrate geometry through native state transitions inside hosted setup.
/// This is not a production Tauri window-event callback experiment.
fn exercise_layout(view: &Webview, pane: isize, parent: isize, initial: Split) -> ProbeResult<()> {
    let mut outer = Rect::default();
    if unsafe { GetWindowRect(parent, &mut outer) } == 0 {
        return Err("could not measure initial parent outer bounds".into());
    }
    move_owned(
        parent,
        Bounds {
            x: 0,
            y: 0,
            width: outer.right - outer.left + 80,
            height: outer.bottom - outer.top + 60,
        },
        SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE,
    )?;
    let resized = Split::measure(parent)?;
    if resized.web.width == initial.web.width || resized.height == initial.height {
        return Err("expected resize to change both dimensions".into());
    }
    resized.apply(view, pane, parent)?;

    minimize_restore(parent, resized)?;

    perturb_children(view, pane, parent)?;
    resized.apply(view, pane, parent)
}

fn perturb_children(view: &Webview, pane: isize, parent: isize) -> ProbeResult<()> {
    // Perturb both children after restore so unchanged cached bounds cannot
    // masquerade as proof that the split was reapplied.
    let tiny = PhysicalSize::new(12, 12);
    view.set_bounds(TauriRect {
        position: PhysicalPosition::new(0, 0).into(),
        size: tiny.into(),
    })?;
    move_owned(
        pane,
        Bounds {
            x: 20,
            y: 20,
            width: 12,
            height: 12,
        },
        SWP_NOZORDER | SWP_NOACTIVATE,
    )?;
    compare_native_bounds(
        pane,
        parent,
        Bounds {
            x: 20,
            y: 20,
            width: 12,
            height: 12,
        },
    )?;
    if view.size()? != tiny || view.position()? != PhysicalPosition::new(0, 0) {
        return Err("expected visible test perturbation before restore layout".into());
    }
    Ok(())
}

fn minimize_restore(parent: isize, resized: Split) -> ProbeResult<()> {
    // ShowWindow is synchronous on the same thread that owns the parent.
    unsafe { ShowWindow(parent, SW_MINIMIZE) };
    if unsafe { IsIconic(parent) } == 0 {
        return Err("expected minimized native parent".into());
    }
    unsafe { ShowWindow(parent, SW_RESTORE) };
    if unsafe { IsIconic(parent) } != 0 || Split::measure(parent)? != resized {
        return Err("expected restored resized client".into());
    }

    Ok(())
}

fn run(root: PathBuf) -> ProbeResult<()> {
    tauri::Builder::default()
        .setup(move |app| {
            let config = &app.config().app.windows[0];
            // Startup setup, not a synchronous command or menu/event callback.
            let menu = hosted_menu_intent::build(app)?;
            let dispatch = hosted_menu_intent::Dispatch::new(root.clone());
            let window = WindowBuilder::from_config(app, config)?
                .menu(menu)
                .on_menu_event(move |window, event| {
                    if window.label() == "main" {
                        dispatch.event(event.id().as_ref());
                    }
                })
                .build()?;
            let parent = window.hwnd()?.0 as isize;
            let initial = Split::measure(parent)?;
            let origin = PhysicalPosition::new(0, 0);
            let builder = WebviewBuilder::from_config(config)
                .on_navigation(allow_embedded_navigation)
                .on_new_window(|_, _| NewWindowResponse::Deny)
                .on_download(|_, _| false);
            let view = window.add_child(builder, origin, initial.web)?;

            // The built-in STATIC class has no app-supplied callback. Win32
            // destroys this test-only child when the owned parent closes.
            let sibling = unsafe {
                CreateWindowExW(
                    0,
                    STATIC.as_ptr(),
                    ptr::null(),
                    WS_CHILD | WS_VISIBLE | SS_BLACKRECT,
                    initial.pane_x,
                    0,
                    initial.pane_width,
                    initial.height,
                    parent,
                    0,
                    0,
                    ptr::null(),
                )
            };
            initial.verify(&view, sibling, parent)?;
            exercise_layout(&view, sibling, parent, initial)?;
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
    run(hosted_shell_proof::scratch()?)
}
