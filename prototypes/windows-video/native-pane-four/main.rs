//! Windows-only disposable native pane acceptance fixture. No WebView or media files.
use std::{fs::{self, File, OpenOptions}, io::Write, os::windows::fs::MetadataExt,
          path::PathBuf, thread, time::{Duration, Instant}};
#[path = "../../../tests/fixtures/windows-pane/pane_support.rs"]
mod pane_support;
use pane_support::*;

fn phase(file: &mut File, label: &'static str) -> Trial {
    writeln!(file, "{label}").and_then(|_| file.flush()).map_err(|_| Failure("phase-write", 1))
}
fn verify_owned_pane(child: isize, parent: isize) -> Trial {
    let mut rect = Rect::default();
    let mut parent_rect = Rect::default();
    expect(child != 0 && owned(child) && unsafe {
        GetParent(child) == parent && GetClientRect(child, &mut rect) != 0 &&
        GetClientRect(parent, &mut parent_rect) != 0
    } && rect.right == WIDTH as i32 && rect.bottom == HEIGHT as i32 &&
       parent_rect.right >= rect.right && parent_rect.bottom >= rect.bottom, "owned-pane")?;
    Ok(())
}
// Fields are dropped in declaration order when an operation exits early.
struct OwnedPane {
    painter: Painter,
    child: Window,
    parent: Window,
    class: Class,
    sta: Sta,
}

fn create_windows(file: &mut File, class: &Class) -> Result<(Window, Window), Failure> {
    phase(file, "parent_create_entered")?;
    let parent = class.fixed_parent()?;
    phase(file, "parent_created")?;
    phase(file, "pane_create_entered")?;
    let child = class.child(parent.0)?;
    verify_owned_pane(child.0, parent.0)?;
    phase(file, "pane_created")?;
    Ok((parent, child))
}

fn create_pane(file: &mut File, frames: [Vec<u32>; 4]) -> Result<OwnedPane, Failure> {
    let sta = Sta::enter()?;
    phase(file, "class_register_entered")?;
    let class = Class::register()?;
    phase(file, "class_registered")?;
    let (parent, child) = create_windows(file, &class)?;
    let painter = Painter::attach(&child, frames)?;
    Ok(OwnedPane { painter, child, parent, class, sta })
}

impl OwnedPane {
    fn show(&self, file: &mut File) -> Trial {
        phase(file, "show_entered")?;
        unsafe { ShowWindow(self.parent.0, 4); }
        expect(unsafe { IsWindowVisible(self.parent.0) != 0 && IsWindowVisible(self.child.0) != 0 }, "visible-owned-pane")?;
        phase(file, "shown")
    }

    fn close(self, file: &mut File) -> Trial {
        // Bind in construction order so early errors unwind in reverse order.
        let Self { sta, class, parent, child, painter } = self;
        drop(painter);
        phase(file, "pane_close_entered")?;
        child.close()?;
        phase(file, "pane_closed")?;
        phase(file, "parent_close_entered")?;
        parent.close()?;
        drop(class);
        drop(sta);
        phase(file, "owned_windows_closed")
    }
}

fn pane(file: &mut File, luma: Vec<u8>, pts: [i64; 4]) -> Trial {
    let frames = materialize(&luma)?;
    drop(luma);
    phase(file, "ui_thread_entered")?;
    let pane = create_pane(file, frames)?;
    pane.show(file)?;
    paint_frames(file, &pane.painter, pts)?;
    pane.close(file)
}

fn paint_frames(file: &mut File, painter: &Painter, pts: [i64; 4]) -> Trial {
    let start = Instant::now();
    for (i, time) in pts.into_iter().enumerate() {
        let due = Duration::from_nanos(time as u64 * 100);
        while start.elapsed() < due { pump(); thread::sleep(Duration::from_millis(1)); }
        phase(file, ["paint_0_entered", "paint_333333_entered", "paint_666666_entered",
                     "paint_1000000_entered"][i])?;
        painter.paint(i)?;
        phase(file, ["paint_0", "paint_333333", "paint_666666", "paint_1000000"][i])?;
        #[cfg(native_pane_diagnostics)]
        if i == 0 {
            phase(file, "same_frame_repaint_entered")?;
            painter.verify_first_frame_repaint()?;
            phase(file, "same_frame_repaint_two_acks_one_unique")?;
        }
    }
    while start.elapsed() < Duration::from_nanos(1_333_333 * 100) {
        pump();
        thread::sleep(Duration::from_millis(1));
    }
    Ok(())
}
fn verify_fixture_root(scratch: &std::path::Path) -> Trial {
    let temp = std::env::var_os("RUNNER_TEMP").map(PathBuf::from)
        .ok_or(Failure("missing-runner-temp", 1))?;
    let canonical_temp = fs::canonicalize(temp).map_err(|_| Failure("invalid-runner-temp", 1))?;
    let canonical_root = fs::canonicalize(scratch).map_err(|_| Failure("invalid-fixture-root", 1))?;
    let root_meta = fs::symlink_metadata(scratch).map_err(|_| Failure("owned-root-metadata", 1))?;
    let name = scratch.file_name().and_then(|n| n.to_str()).unwrap_or("");
    let suffix = name.strip_prefix("stream-io-native-pane-").unwrap_or("");
    expect(root_meta.is_dir() && root_meta.file_attributes() & 0x400 == 0 &&
           canonical_root.parent() == Some(canonical_temp.as_path()) && suffix.len() == 32 &&
           suffix.bytes().all(|c| c.is_ascii_hexdigit()), "owned-root-only")?;
    Ok(())
}
fn run() -> Trial {
    let scratch = std::env::var_os("STREAM_IO_NATIVE_PANE_ROOT").map(PathBuf::from)
        .ok_or(Failure("missing-fixture-root", 1))?;
    verify_fixture_root(&scratch)?;
    let mut file = OpenOptions::new().write(true).create_new(true).open(scratch.join("phase"))
        .map_err(|_| Failure("phase-create", 1))?;
    phase(&mut file, "entered")?;
    check_ledger()?;
    phase(&mut file, "abi_and_decode_entered")?;
    let (luma, pts) = thread::spawn(decode).join().map_err(|_| Failure("codec-worker", 1))??;
    phase(&mut file, "decoded_and_released")?;
    pane(&mut file, luma, pts)
}
fn main() {
    if std::env::args_os().count() != 1 { std::process::exit(2); }
    if let Err(Failure(stage, code)) = run() {
        eprintln!("FAIL native pane: {stage}");
        std::process::exit(code);
    }
}
