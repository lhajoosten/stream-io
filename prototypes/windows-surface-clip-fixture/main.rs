//! Combined acceptance fixture only; no application or WebView bridge.
use std::{
    cell::Cell, fs::{self, File, OpenOptions}, io::Write,
    os::windows::fs::MetadataExt, path::{Path, PathBuf}, rc::Rc, thread,
};
use windows::Win32::{Foundation::HWND, UI::WindowsAndMessaging::*};
use wry::{WebContext, WebViewExtWindows};

#[path = "same_window.rs"]
mod geometry;
#[path = "pane_support.rs"]
mod pane;
#[path = "preview.rs"]
mod preview;
use geometry::TestResult;

fn mark(journal: &mut File, label: &'static str) -> TestResult {
    writeln!(journal, "{label}")?;
    Ok(())
}
fn check(ok: bool, stage: &'static str) -> TestResult {
    if ok { Ok(()) } else { Err(stage.into()) }
}
fn validate_pts(value: [i64; 4]) -> TestResult {
    check(value == pane::EXPECTED, "expected four distinct observed PTS")
}
fn check_paint_bounds(
    parent: HWND, web: HWND, native: HWND, bounds: ([i32; 4], [i32; 4]),
) -> TestResult {
    check(geometry::owned_panel(web, parent) && geometry::owned_panel(native, parent) &&
          unsafe { !IsIconic(parent).as_bool() } &&
          geometry::bounds(web, parent)? == bounds.0 &&
          geometry::bounds(native, parent)? == bounds.1, "paint requires verified live layout")
}

fn stage_paint(
    journal: &mut File, painter: &pane::Painter, index: usize,
    parent: HWND, web: HWND, native: HWND, bounds: ([i32; 4], [i32; 4]),
) -> TestResult {
    check_paint_bounds(parent, web, native, bounds)?;
    mark(journal, ["paint_0_entered", "paint_333333_entered", "paint_666666_entered",
                   "paint_1000000_entered"][index])?;
    painter.paint(index).map_err(|why| why.0)?;
    mark(journal, ["paint_0", "paint_333333", "paint_666666", "paint_1000000"][index])
}
fn checked_layout(
    stage: &str, parent: HWND, web: HWND, native: HWND, view: &wry::WebView,
    receipt: &mut Vec<String>,
) -> TestResult<((i32, i32), ([i32; 4], [i32; 4]))> {
    let size = geometry::layout(stage, parent, web, native, view, receipt)?;
    let left = geometry::bounds(web, parent)?;
    let right = geometry::bounds(native, parent)?;
    check(left[2] <= right[0] && right[2] - right[0] >= pane::WIDTH as i32 &&
          right[3] - right[1] >= pane::HEIGHT as i32, "native clip fits right child")?;
    Ok((size, (left, right)))
}

fn run(profile: PathBuf, journal: &mut File, receipt: &mut Vec<String>) -> TestResult {
    let mut reordered = pane::EXPECTED;
    reordered.swap(0, 1);
    check(validate_pts(reordered).is_err(), "metadata negative check")?;
    pane::check_ledger().map_err(|why| why.0)?;

    mark(journal, "decode_entered")?;
    let decoded = thread::spawn(pane::decode).join().map_err(|_| "codec worker panicked")?;
    let (luma, pts) = match decoded {
        Ok(clip) => clip,
        // No HWND or WebView exists. The joined worker has released its owners.
        Err(pane::Failure(_, 77)) => std::process::exit(77),
        Err(why) => return Err(why.0.into()),
    };
    validate_pts(pts)?;
    let frames = pane::materialize(&luma).map_err(|why| why.0)?;
    drop(luma);
    mark(journal, "decoded_and_released")?;

    let sta = pane::Sta::enter().map_err(|why| why.0)?;
    mark(journal, "native_windows_entered")?;
    let (parent, module) = geometry::create_parent()?;
    let parent_hwnd = parent.0;
    let class = pane::Class::register().map_err(|why| why.0)?;
    let child = class.child(parent_hwnd.0 as isize).map_err(|why| why.0)?;
    let native = HWND(child.0 as *mut _);
    // The immutable offline source stays native so a new session can replay
    // it without calling the process-once decoder ABI a second time.
    let painter = pane::Painter::attach(&child, frames.clone()).map_err(|why| why.0)?;
    mark(journal, "native_windows_ready")?;

    let loaded = Rc::new(Cell::new(false));
    let mut context = WebContext::new(Some(profile));
    mark(journal, "webview_build_entered")?;
    let view = geometry::build_card(&parent, &mut context, Rc::clone(&loaded), receipt)?;
    mark(journal, "webview_built")?;
    let mut web = HWND::default();
    unsafe { view.controller().ParentWindow(&mut web)?; }
    mark(journal, "show_entered")?;
    unsafe { let _ = ShowWindow(parent_hwnd, SW_SHOWNOACTIVATE); }
    mark(journal, "card_wait_entered")?;
    geometry::wait_for(|| loaded.get())?;
    mark(journal, "card_ready")?;

    mark(journal, "initial_layout_entered")?;
    let (initial_size, initial) = checked_layout("initial", parent_hwnd, web, native, &view, receipt)?;
    mark(journal, "initial_layout_ready")?;
    stage_paint(journal, &painter, 0, parent_hwnd, web, native, initial)?;

    painter.pause(1).map_err(|why| why.0)?;
    mark(journal, "resize_entered")?;
    geometry::resize_parent(parent_hwnd)?;
    let (resized_size, resized) = checked_layout("resized", parent_hwnd, web, native, &view, receipt)?;
    check(initial_size.0 != resized_size.0 && initial_size.1 != resized_size.1 &&
          initial.0 != resized.0 && initial.1 != resized.1, "both children remeasured after resize")?;
    mark(journal, "resized_layout_ready")?;
    stage_paint(journal, &painter, 1, parent_hwnd, web, native, resized)?;

    painter.pause(2).map_err(|why| why.0)?;
    mark(journal, "minimize_entered")?;
    unsafe { let _ = ShowWindow(parent_hwnd, SW_MINIMIZE); }
    geometry::wait_for(|| unsafe { IsIconic(parent_hwnd).as_bool() })?;
    check(painter.painted(2), "minimize advanced the paint ledger")?;
    mark(journal, "minimized")?;
    mark(journal, "restore_entered")?;
    unsafe { let _ = ShowWindow(parent_hwnd, SW_RESTORE); }
    geometry::wait_for(|| unsafe { !IsIconic(parent_hwnd).as_bool() })?;
    geometry::reset_child_rects(&view, parent_hwnd, web, native)?;
    let (restored_size, restored) = checked_layout("restored", parent_hwnd, web, native, &view, receipt)?;
    check(restored_size == resized_size && restored == resized && painter.painted(2),
          "both child bounds must be remeasured after restore without advancing paint")?;
    mark(journal, "restored_layout_ready")?;
    stage_paint(journal, &painter, 2, parent_hwnd, web, native, restored)?;
    stage_paint(journal, &painter, 3, parent_hwnd, web, native, restored)?;
    check(painter.painted(4), "expected exactly four unique paint acknowledgements")?;

    // Close the first playback session while keeping the controls alive.
    // Destroy the child rather than relying on a background paint to clear it.
    mark(journal, "stop_entered")?;
    drop(painter);
    child.close().map_err(|why| why.0)?;
    check(!unsafe { IsWindow(Some(native)).as_bool() } &&
          geometry::owned_panel(web, parent_hwnd), "stop closes only native pane")?;
    mark(journal, "stopped")?;

    mark(journal, "restart_entered")?;
    let child = class.child(parent_hwnd.0 as isize).map_err(|why| why.0)?;
    let native = HWND(child.0 as *mut _);
    let painter = pane::Painter::attach(&child, frames).map_err(|why| why.0)?;
    let (restart_size, restarted) = checked_layout("restarted", parent_hwnd, web, native, &view, receipt)?;
    check(restart_size == resized_size && restarted == resized && painter.painted(0),
          "restart uses measured bounds and a fresh paint ledger")?;
    // Drive the app's native preview policy with deterministic sample times.
    // These are synthetic inputs, not cadence or wall-clock measurements.
    let mut lifecycle = preview::Preview::default();
    let session = lifecycle.start().ok_or("reserve preview slot")?;
    check(lifecycle.ready(session, std::time::Duration::ZERO), "start preview")?;
    for (index, pts) in pane::EXPECTED.into_iter().enumerate() {
        check_paint_bounds(parent_hwnd, web, native, restarted)?;
        let due = std::time::Duration::from_nanos(u64::try_from(pts)? * 100);
        let permit = lifecycle.next_paint(session, due).ok_or("due restart paint")?;
        check(lifecycle.owns_paint(permit) && permit.index() == index, "restart paint order")?;
        painter.paint(index).map_err(|why| why.0)?;
        check(lifecycle.painted(permit), "acknowledge native restart paint")?;
    }
    check(painter.painted(4) && lifecycle.cleanup(session) == Some(preview::Outcome::Completed),
          "expected four fresh restart acknowledgements and scheduled cleanup")?;
    mark(journal, "restart_painted")?;

    mark(journal, "webview_drop_entered")?;
    drop(view);
    mark(journal, "webview_dropped")?;
    drop(painter);
    mark(journal, "native_close_entered")?;
    child.close().map_err(|why| why.0)?;
    check(lifecycle.cleaned(session), "acknowledge owned playback cleanup")?;
    drop(class);
    drop(parent);
    geometry::wait_for(|| unsafe {
        !IsWindow(Some(parent_hwnd)).as_bool() && !IsWindow(Some(web)).as_bool() &&
        !IsWindow(Some(native)).as_bool()
    })?;
    geometry::unregister_parent(module)?;
    drop(context);
    drop(sta);
    mark(journal, "owned_handles_closed")
}

fn confined_root() -> TestResult<PathBuf> {
    let root = PathBuf::from(std::env::var_os("STREAM_IO_WRY_PANE_ROOT").ok_or("missing fixture root")?);
    let temp = PathBuf::from(std::env::var_os("RUNNER_TEMP").ok_or("missing runner temp")?);
    let resolved_root = fs::canonicalize(&root)?;
    let resolved_temp = fs::canonicalize(temp)?;
    let meta = fs::symlink_metadata(&root)?;
    let suffix = root.file_name().and_then(|n| n.to_str())
        .and_then(|n| n.strip_prefix("stream-io-wry-pane-")).unwrap_or("");
    check(meta.is_dir() && meta.file_attributes() & 0x400 == 0 &&
          resolved_root.parent() == Some(resolved_temp.as_path()) && suffix.len() == 32 &&
          suffix.bytes().all(|c| c.is_ascii_hexdigit()), "invalid fixture root")?;
    Ok(root)
}
fn new_file(path: &Path) -> TestResult<File> {
    Ok(OpenOptions::new().write(true).create_new(true).open(path)?)
}
fn main() -> TestResult {
    check(std::env::args_os().count() == 1, "fixture takes no arguments")?;
    let root = confined_root()?;
    let mut journal = new_file(&root.join("phase"))?;
    mark(&mut journal, "entered")?;
    let runtime = wry::webview_version()?;
    check(runtime.len() <= 32 && runtime.split('.').count() == 4 &&
          runtime.split('.').all(|part| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit())),
          "unexpected WebView2 version")?;
    mark(&mut journal, "runtime_ready")?;
    let mut receipt = vec![format!("WebView2 {runtime}")];
    run(root.join("profile"), &mut journal, &mut receipt)?;
    let mut file = new_file(&root.join("receipt"))?;
    for row in receipt {
        writeln!(&mut file, "{}", row.replace(" swatch=", " native="))?;
    }
    writeln!(&mut file, "PASS combined-fixture painted=4 ordered_pts=0,333333,666666,1000000")?;
    writeln!(&mut file, "PASS playback-lifecycle stopped=1 restarted=1 fresh_paints=4")?;
    file.flush()?;
    mark(&mut journal, "receipt_written")
}
