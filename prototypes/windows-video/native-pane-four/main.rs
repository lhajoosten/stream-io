//! Windows-only disposable native pane acceptance fixture. No WebView or media files.
use std::{
    cell::Cell, ffi::c_void, fs::{self, File, OpenOptions}, io::Write,
    os::windows::fs::MetadataExt, path::PathBuf, ptr, thread, time::{Duration, Instant},
};

const WIDTH: usize = 320;
const HEIGHT: usize = 192;
const PLANE: usize = WIDTH * HEIGHT;
const CLIP: usize = 4 * PLANE;
const EXPECTED: [i64; 4] = [0, 333_333, 666_666, 1_000_000];
const DIGITS: [u8; 4] = [0x3f, 0x06, 0x07, 0x7f];

struct Failure(&'static str, i32);
type Trial<T = ()> = Result<T, Failure>;
fn expect(ok: bool, stage: &'static str) -> Trial {
    if ok { Ok(()) } else { Err(Failure(stage, 1)) }
}
unsafe extern "C" {
    fn stream_io_verified_luma(luma: *mut u8, bytes: usize, pts: *mut i64, count: usize) -> i32;
}
fn decode() -> Trial<(Vec<u8>, [i64; 4])> {
    let mut luma = vec![0xA5; CLIP];
    let mut pts = [-1; 4];
    let p = luma.as_mut_ptr();
    let t = pts.as_mut_ptr();
    for (pixels, bytes, times, count) in [
        (ptr::null_mut(), CLIP, t, 4), (p, CLIP, ptr::null_mut(), 4),
        (p, CLIP - 1, t, 4), (p, CLIP + 1, t, 4), (p, CLIP, t, 3),
        (p, CLIP, t.cast::<u8>().wrapping_add(1).cast::<i64>(), 4),
        (p, CLIP, p.cast::<i64>(), 4),
    ] {
        expect(unsafe { stream_io_verified_luma(pixels, bytes, times, count) } == 2,
               "abi-invalid-destination")?;
    }
    expect(luma.iter().all(|&b| b == 0xA5) && pts == [-1; 4], "abi-no-partial-write")?;
    // This worker starts without COM initialization. The private core owns
    // COINIT_MULTITHREADED and releases all MF/COM state before it returns.
    let code = unsafe { stream_io_verified_luma(p, CLIP, t, 4) };
    if code != 0 { return Err(Failure("codec", if code == 77 { 77 } else { 1 })); }
    let mut second_pixels = vec![0xA5; CLIP];
    let mut second_pts = [-1; 4];
    expect(unsafe { stream_io_verified_luma(second_pixels.as_mut_ptr(), CLIP,
                                           second_pts.as_mut_ptr(), 4) } == 3 &&
           second_pixels.iter().all(|&b| b == 0xA5) && second_pts == [-1; 4],
           "abi-no-replay")?;
    expect(pts == EXPECTED, "original-decoder-pts")?;
    Ok((luma, pts))
}

#[derive(Default)]
struct Ledger { next: Cell<usize>, failed: Cell<bool> }
impl Ledger {
    fn record(&self, index: usize, ok: bool) {
        let next = self.next.get();
        if !ok || index >= 4 || !(index == next || next.checked_sub(1) == Some(index)) {
            self.failed.set(true);
        } else if index == next {
            self.next.set(next + 1);
        }
    }
}
fn check_ledger() -> Trial {
    let skipped = Ledger::default();
    skipped.record(1, true);
    let failed = Ledger::default();
    failed.record(0, false);
    let duplicate = Ledger::default();
    duplicate.record(0, true);
    duplicate.record(0, true);
    expect(skipped.failed.get() && skipped.next.get() == 0 &&
           failed.failed.get() && failed.next.get() == 0 &&
           !duplicate.failed.get() && duplicate.next.get() == 1, "paint-state-negative")
}

#[repr(C)]
#[derive(Default)]
struct Rect { left: i32, top: i32, right: i32, bottom: i32 }
#[repr(C)]
struct Paint { hdc: isize, erase: i32, rect: Rect, restore: i32, update: i32, reserved: [u8; 32] }
#[repr(C)]
struct WindowClass {
    style: u32,
    proc: unsafe extern "system" fn(isize, u32, usize, isize) -> isize,
    class_extra: i32, window_extra: i32,
    instance: isize, icon: isize, cursor: isize, background: isize,
    menu: *const u16, name: *const u16,
}
#[repr(C)]
struct Bitmap {
    size: u32, width: i32, height: i32, planes: u16, bits: u16,
    compression: u32, size_image: u32, xppm: i32, yppm: i32, used: u32, important: u32,
}
#[repr(C)]
struct Message { hwnd: isize, message: u32, wparam: usize, lparam: isize, time: u32, x: i32, y: i32, private: u32 }

#[link(name = "user32")]
unsafe extern "system" {
    fn RegisterClassW(class: *const WindowClass) -> u16;
    fn UnregisterClassW(name: *const u16, instance: isize) -> i32;
    fn CreateWindowExW(ex: u32, class: *const u16, title: *const u16, style: u32,
                       x: i32, y: i32, w: i32, h: i32, parent: isize, menu: isize,
                       instance: isize, param: *const c_void) -> isize;
    fn DefWindowProcW(hwnd: isize, msg: u32, wp: usize, lp: isize) -> isize;
    fn DestroyWindow(hwnd: isize) -> i32;
    fn IsWindow(hwnd: isize) -> i32;
    fn IsWindowVisible(hwnd: isize) -> i32;
    fn ShowWindow(hwnd: isize, how: i32) -> i32;
    fn GetParent(hwnd: isize) -> isize;
    fn GetWindowThreadProcessId(hwnd: isize, pid: *mut u32) -> u32;
    fn GetClientRect(hwnd: isize, rect: *mut Rect) -> i32;
    fn BeginPaint(hwnd: isize, paint: *mut Paint) -> isize;
    fn EndPaint(hwnd: isize, paint: *const Paint) -> i32;
    fn RedrawWindow(hwnd: isize, rect: *const Rect, region: isize, flags: u32) -> i32;
    fn PeekMessageW(msg: *mut Message, hwnd: isize, first: u32, last: u32, flags: u32) -> i32;
    fn TranslateMessage(msg: *const Message) -> i32;
    fn DispatchMessageW(msg: *const Message) -> isize;
}
#[link(name = "gdi32")]
unsafe extern "system" {
    fn StretchDIBits(hdc: isize, x: i32, y: i32, w: i32, h: i32, src_x: i32,
                     src_y: i32, sw: i32, sh: i32, pixels: *const c_void,
                     info: *const Bitmap, usage: u32, rop: u32) -> i32;
}
#[link(name = "kernel32")]
unsafe extern "system" { fn GetModuleHandleW(name: *const u16) -> isize; }
#[link(name = "ole32")]
unsafe extern "system" {
    fn CoInitializeEx(reserved: *const c_void, apartment: u32) -> i32;
    fn CoUninitialize();
}
struct Sta;
impl Drop for Sta { fn drop(&mut self) { unsafe { CoUninitialize() } } }
struct Window(isize);
impl Window {
    fn close(mut self) -> Trial {
        expect(unsafe { DestroyWindow(self.0) != 0 && IsWindow(self.0) == 0 }, "destroy-owned-window")?;
        self.0 = 0;
        Ok(())
    }
}
impl Drop for Window { fn drop(&mut self) { if self.0 != 0 { unsafe { DestroyWindow(self.0); } } } }
struct Class { name: Vec<u16>, instance: isize }
impl Drop for Class { fn drop(&mut self) { unsafe { UnregisterClassW(self.name.as_ptr(), self.instance); } } }
struct Pane { hwnd: isize, index: Cell<Option<usize>>, ledger: Ledger, frames: [Vec<u32>; 4] }
thread_local! { static ACTIVE_PANE: Cell<*const Pane> = const { Cell::new(ptr::null()) }; }
struct ClearPane;
impl Drop for ClearPane { fn drop(&mut self) { ACTIVE_PANE.with(|v| v.set(ptr::null())); } }

unsafe extern "system" fn window_proc(hwnd: isize, msg: u32, wp: usize, lp: isize) -> isize {
    let current = ACTIVE_PANE.with(Cell::get);
    if msg != 15 || current.is_null() || unsafe { (*current).hwnd } != hwnd {
        return unsafe { DefWindowProcW(hwnd, msg, wp, lp) };
    }
    // Same GUI thread. The pane registration guard clears this pointer before
    // the stack state can die. DIB vectors are immutable throughout painting.
    let pane = unsafe { &*current };
    let mut paint: Paint = unsafe { std::mem::zeroed() };
    let hdc = unsafe { BeginPaint(hwnd, &mut paint) };
    if hdc == 0 {
        pane.ledger.failed.set(true);
        return 0;
    }
    let index = pane.index.get();
    let lines = if let Some(i) = index {
        let info = Bitmap {
            size: std::mem::size_of::<Bitmap>() as u32, width: WIDTH as i32, height: -(HEIGHT as i32),
            planes: 1, bits: 32, compression: 0, size_image: (PLANE * 4) as u32,
            xppm: 0, yppm: 0, used: 0, important: 0,
        };
        unsafe {
            StretchDIBits(hdc, 0, 0, WIDTH as i32, HEIGHT as i32, 0, 0,
                          WIDTH as i32, HEIGHT as i32, pane.frames[i].as_ptr().cast(),
                          &info, 0, 0x00CC0020)
        }
    } else { 0 };
    let ended = unsafe { EndPaint(hwnd, &paint) };
    if let Some(i) = index { pane.ledger.record(i, lines == HEIGHT as i32 && ended != 0); }
    0
}

fn owned(hwnd: isize) -> bool {
    let mut pid = 0;
    unsafe { GetWindowThreadProcessId(hwnd, &mut pid) != 0 && pid == std::process::id() }
}
fn pump() {
    let mut msg: Message = unsafe { std::mem::zeroed() };
    for _ in 0..64 {
        unsafe {
            if PeekMessageW(&mut msg, 0, 0, 0, 1) == 0 { break; }
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}
fn materialize(luma: &[u8]) -> Trial<[Vec<u32>; 4]> {
    expect(luma.len() == CLIP, "native-plane-length")?;
    let xs = [2, 4, 4, 2, 0, 0, 2];
    let ys = [0, 1, 4, 6, 4, 1, 3];
    for (index, frame) in luma.chunks_exact(PLANE).enumerate() {
        let mut digit = 0;
        for i in 0..7 {
            let at = (HEIGHT / 3 + ys[i] * 6 + 3) * WIDTH +
                     (WIDTH - 35 * 6) / 2 + 30 * 6 + xs[i] * 6 + 3;
            let value = frame[at];
            expect(value <= 48 || value >= 203, "native-counter-probe")?;
            if value >= 203 { digit |= 1 << i; }
        }
        expect(digit == DIGITS[index], "distinct-native-counter")?;
    }
    Ok(std::array::from_fn(|i| luma[i * PLANE..(i + 1) * PLANE]
        .iter().map(|&y| u32::from(y) * 0x010101).collect()))
}

fn phase(file: &mut File, label: &'static str) -> Trial {
    writeln!(file, "{label}").and_then(|_| file.flush()).map_err(|_| Failure("phase-write", 1))
}
fn pane(
    file: &mut File, luma: Vec<u8>, pts: [i64; 4],
) -> Trial {
    let frames = materialize(&luma)?;
    drop(luma);
    phase(file, "ui_thread_entered")?;
    expect(unsafe { CoInitializeEx(ptr::null(), 2) } >= 0, "sta")?;
    let sta = Sta;
    let instance = unsafe { GetModuleHandleW(ptr::null()) };
    let class = Class { name: "StreamIOOwnedNativePane".encode_utf16().chain([0]).collect(), instance };
    let wclass = WindowClass {
        style: 0, proc: window_proc, class_extra: 0, window_extra: 0, instance,
        icon: 0, cursor: 0, background: 0, menu: ptr::null(), name: class.name.as_ptr(),
    };
    phase(file, "class_register_entered")?;
    expect(instance != 0 && unsafe { RegisterClassW(&wclass) } != 0, "register-window-class")?;
    phase(file, "class_registered")?;
    let title: Vec<u16> = "Stream I/O test-only native video pane".encode_utf16().chain([0]).collect();
    phase(file, "parent_create_entered")?;
    let parent = Window(unsafe {
        CreateWindowExW(0, class.name.as_ptr(), title.as_ptr(), 0x00CF0000 | 0x02000000,
                        60, 60, 380, 280, 0, 0, instance, ptr::null())
    });
    expect(parent.0 != 0 && owned(parent.0), "owned-parent")?;
    phase(file, "parent_created")?;
    phase(file, "pane_create_entered")?;
    let child = Window(unsafe {
        CreateWindowExW(0, class.name.as_ptr(), ptr::null(), 0x40000000 | 0x10000000,
                        0, 0, WIDTH as i32, HEIGHT as i32, parent.0, 0, instance, ptr::null())
    });
    let mut rect = Rect::default();
    let mut parent_rect = Rect::default();
    expect(child.0 != 0 && owned(child.0) && unsafe {
        GetParent(child.0) == parent.0 && GetClientRect(child.0, &mut rect) != 0 &&
        GetClientRect(parent.0, &mut parent_rect) != 0
    } && rect.right == WIDTH as i32 && rect.bottom == HEIGHT as i32 &&
       parent_rect.right >= rect.right && parent_rect.bottom >= rect.bottom, "owned-pane")?;
    phase(file, "pane_created")?;
    let state = Pane { hwnd: child.0, index: Cell::new(None), ledger: Ledger::default(), frames };
    ACTIVE_PANE.with(|v| v.set(&state));
    let registration = ClearPane;
    phase(file, "show_entered")?;
    unsafe { ShowWindow(parent.0, 4); }
    expect(unsafe { IsWindowVisible(parent.0) != 0 && IsWindowVisible(child.0) != 0 }, "visible-owned-pane")?;
    phase(file, "shown")?;
    let start = Instant::now();
    for (i, time) in pts.into_iter().enumerate() {
        let due = Duration::from_nanos(time as u64 * 100);
        while start.elapsed() < due { pump(); thread::sleep(Duration::from_millis(1)); }
        expect(owned(child.0) && unsafe { IsWindowVisible(child.0) != 0 }, "pane-still-owned")?;
        state.index.set(Some(i));
        phase(file, ["paint_0_entered", "paint_333333_entered", "paint_666666_entered",
                     "paint_1000000_entered"][i])?;
        // RDW_INVALIDATE | RDW_UPDATENOW dispatches the real child WM_PAINT.
        expect(unsafe { RedrawWindow(child.0, ptr::null(), 0, 0x0101) } != 0 &&
               state.ledger.next.get() == i + 1 && !state.ledger.failed.get(), "paint-ack")?;
        phase(file, ["paint_0", "paint_333333", "paint_666666", "paint_1000000"][i])?;
    }
    while start.elapsed() < Duration::from_nanos(1_333_333 * 100) {
        pump();
        thread::sleep(Duration::from_millis(1));
    }
    drop(registration);
    phase(file, "pane_close_entered")?;
    child.close()?;
    phase(file, "pane_closed")?;
    phase(file, "parent_close_entered")?;
    parent.close()?;
    drop(class);
    drop(sta);
    phase(file, "owned_windows_closed")
}

fn run() -> Trial {
    let scratch = std::env::var_os("STREAM_IO_NATIVE_PANE_ROOT").map(PathBuf::from)
        .ok_or(Failure("missing-fixture-root", 1))?;
    let temp = std::env::var_os("RUNNER_TEMP").map(PathBuf::from)
        .ok_or(Failure("missing-runner-temp", 1))?;
    let canonical_temp = fs::canonicalize(temp).map_err(|_| Failure("invalid-runner-temp", 1))?;
    let canonical_root = fs::canonicalize(&scratch).map_err(|_| Failure("invalid-fixture-root", 1))?;
    let root_meta = fs::symlink_metadata(&scratch).map_err(|_| Failure("owned-root-metadata", 1))?;
    let name = scratch.file_name().and_then(|n| n.to_str()).unwrap_or("");
    let suffix = name.strip_prefix("stream-io-native-pane-").unwrap_or("");
    expect(root_meta.is_dir() && root_meta.file_attributes() & 0x400 == 0 &&
           canonical_root.parent() == Some(canonical_temp.as_path()) && suffix.len() == 32 &&
           suffix.bytes().all(|c| c.is_ascii_hexdigit()), "owned-root-only")?;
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
