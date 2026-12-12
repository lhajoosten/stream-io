//! Private Win32 painter and checked in-memory codec seam shared by hosted fixtures.
use std::{cell::Cell, ffi::c_void, marker::PhantomData, ptr, rc::Rc};

pub(crate) const WIDTH: usize = 320;
pub(crate) const HEIGHT: usize = 192;
const PLANE: usize = WIDTH * HEIGHT;
const CLIP: usize = 4 * PLANE;
pub(crate) const EXPECTED: [i64; 4] = [0, 333_333, 666_666, 1_000_000];
const DIGITS: [u8; 4] = [0x3f, 0x06, 0x07, 0x7f];

pub(crate) struct Failure(pub(crate) &'static str, pub(crate) i32);
pub(crate) type Trial<T = ()> = Result<T, Failure>;
pub(crate) fn expect(ok: bool, stage: &'static str) -> Trial {
    if ok { Ok(()) } else { Err(Failure(stage, 1)) }
}
unsafe extern "C" {
    fn stream_io_verified_luma(luma: *mut u8, bytes: usize, pts: *mut i64, count: usize) -> i32;
}
pub(crate) fn decode() -> Trial<(Vec<u8>, [i64; 4])> {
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

// Scope the rustc-only cfg lint allowance to the storage that uses it.
#[allow(unexpected_cfgs, reason = "standalone native pane rustc probe only")]
mod ledger_storage {
    use std::cell::Cell;

    #[derive(Default)]
    pub(super) struct Ledger {
        pub(super) next: Cell<usize>,
        pub(super) failed: Cell<bool>,
        #[cfg(native_pane_diagnostics)]
        pub(super) first_frame_acks: Cell<u8>,
    }
}

use ledger_storage::Ledger;

#[allow(unexpected_cfgs, reason = "standalone native pane rustc probe only")]
impl Ledger {
    fn record(&self, index: usize, ok: bool) {
        let next = self.next.get();
        if !ok || index >= 4 || !(index == next || next.checked_sub(1) == Some(index)) {
            self.failed.set(true);
            return;
        }
        #[cfg(native_pane_diagnostics)]
        if index == 0 {
            self.first_frame_acks.set(self.first_frame_acks.get().saturating_add(1));
        }
        if index == next {
            self.next.set(next + 1);
        }
    }
}
pub(crate) fn check_ledger() -> Trial {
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
pub(crate) struct Rect { left: i32, top: i32, pub(crate) right: i32, pub(crate) bottom: i32 }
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
    pub(crate) fn IsWindowVisible(hwnd: isize) -> i32;
    pub(crate) fn ShowWindow(hwnd: isize, how: i32) -> i32;
    pub(crate) fn GetParent(hwnd: isize) -> isize;
    fn GetWindowThreadProcessId(hwnd: isize, pid: *mut u32) -> u32;
    pub(crate) fn GetClientRect(hwnd: isize, rect: *mut Rect) -> i32;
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
pub(crate) struct Sta;
impl Sta {
    pub(crate) fn enter() -> Trial<Self> {
        expect(unsafe { CoInitializeEx(ptr::null(), 2) } >= 0, "sta")?;
        Ok(Self)
    }
}
impl Drop for Sta { fn drop(&mut self) { unsafe { CoUninitialize() } } }
pub(crate) struct Window(pub(crate) isize);
impl Window {
    pub(crate) fn close(mut self) -> Trial {
        expect(unsafe { DestroyWindow(self.0) != 0 && IsWindow(self.0) == 0 }, "destroy-owned-window")?;
        self.0 = 0;
        Ok(())
    }
}
impl Drop for Window { fn drop(&mut self) { if self.0 != 0 { unsafe { DestroyWindow(self.0); } } } }
pub(crate) struct Class { name: Vec<u16>, instance: isize }
impl Drop for Class { fn drop(&mut self) { unsafe { UnregisterClassW(self.name.as_ptr(), self.instance); } } }
struct Pane { hwnd: isize, index: Cell<Option<usize>>, ledger: Ledger, frames: [Vec<u32>; 4] }
thread_local! { static ACTIVE_PANE: Cell<*const Pane> = const { Cell::new(ptr::null()) }; }
struct ClearPane(PhantomData<Rc<()>>);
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

pub(crate) fn owned(hwnd: isize) -> bool {
    let mut pid = 0;
    unsafe { GetWindowThreadProcessId(hwnd, &mut pid) != 0 && pid == std::process::id() }
}
pub(crate) fn pump() {
    let mut msg: Message = unsafe { std::mem::zeroed() };
    for _ in 0..64 {
        unsafe {
            if PeekMessageW(&mut msg, 0, 0, 0, 1) == 0 { break; }
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}
pub(crate) fn materialize(luma: &[u8]) -> Trial<[Vec<u32>; 4]> {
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


impl Class {
    pub(crate) fn register() -> Trial<Self> {
        let instance = unsafe { GetModuleHandleW(ptr::null()) };
        let class = Self { name: "StreamIOOwnedNativePane".encode_utf16().chain([0]).collect(), instance };
        let definition = WindowClass {
            style: 0, proc: window_proc, class_extra: 0, window_extra: 0, instance,
            icon: 0, cursor: 0, background: 0, menu: ptr::null(), name: class.name.as_ptr(),
        };
        expect(instance != 0 && unsafe { RegisterClassW(&definition) } != 0, "register-window-class")?;
        Ok(class)
    }

    pub(crate) fn fixed_parent(&self) -> Trial<Window> {
        let title: Vec<u16> = "Stream I/O test-only native video pane".encode_utf16().chain([0]).collect();
        let parent = Window(unsafe {
            CreateWindowExW(0, self.name.as_ptr(), title.as_ptr(), 0x00CF0000 | 0x02000000,
                            60, 60, 380, 280, 0, 0, self.instance, ptr::null())
        });
        expect(parent.0 != 0 && owned(parent.0), "owned-parent")?;
        Ok(parent)
    }

    pub(crate) fn child(&self, parent: isize) -> Trial<Window> {
        expect(owned(parent), "owned-parent")?;
        let child = Window(unsafe {
            CreateWindowExW(0, self.name.as_ptr(), ptr::null(), 0x40000000 | 0x10000000,
                            0, 0, WIDTH as i32, HEIGHT as i32, parent, 0, self.instance, ptr::null())
        });
        expect(child.0 != 0 && owned(child.0) && unsafe { GetParent(child.0) == parent }, "owned-pane")?;
        Ok(child)
    }
}

pub(crate) struct Painter {
    // Drop clears the GUI-thread registration before releasing the fixed storage.
    _registration: ClearPane,
    pane: Box<Pane>,
}

#[allow(unexpected_cfgs, reason = "standalone native pane rustc probe only")]
impl Painter {
    pub(crate) fn attach(child: &Window, frames: [Vec<u32>; 4]) -> Trial<Self> {
        expect(owned(child.0) && frames.iter().all(|f| f.len() == PLANE) &&
               ACTIVE_PANE.with(|v| v.get().is_null()), "painter-attach")?;
        let pane = Box::new(Pane {
            hwnd: child.0, index: Cell::new(None), ledger: Ledger::default(), frames,
        });
        ACTIVE_PANE.with(|v| v.set(&*pane));
        Ok(Self { _registration: ClearPane(PhantomData), pane })
    }

    pub(crate) fn painted(&self, count: usize) -> bool {
        self.pane.ledger.next.get() == count && !self.pane.ledger.failed.get()
    }

    pub(crate) fn pause(&self, count: usize) -> Trial {
        expect(self.painted(count), "pause-paint-state")?;
        self.pane.index.set(None);
        Ok(())
    }

    /// Repaint the same first frame in the same child and require a second actual GDI ack.
    #[cfg(native_pane_diagnostics)]
    pub(crate) fn verify_first_frame_repaint(&self) -> Trial {
        let hwnd = self.pane.hwnd;
        expect(owned(hwnd) && self.pane.index.get() == Some(0) && self.painted(1) &&
               self.pane.ledger.first_frame_acks.get() == 1, "first-frame-ack-before-repaint")?;
        // Do not change index or pump another window. Force synchronous WM_PAINT on this child.
        expect(unsafe { RedrawWindow(hwnd, ptr::null(), 0, 0x0101) } != 0 &&
               self.pane.ledger.first_frame_acks.get() == 2 && self.painted(1),
               "first-frame-repaint-ack-without-new-presentation")
    }

    pub(crate) fn paint(&self, index: usize) -> Trial {
        let mut client = Rect::default();
        let hwnd = self.pane.hwnd;
        expect(index < 4 && self.painted(index) && owned(hwnd) &&
               unsafe { IsWindowVisible(hwnd) != 0 && GetClientRect(hwnd, &mut client) != 0 } &&
               client.right >= WIDTH as i32 && client.bottom >= HEIGHT as i32, "pane-still-owned")?;
        self.pane.index.set(Some(index));
        // RDW_INVALIDATE | RDW_UPDATENOW dispatches the real child WM_PAINT.
        expect(unsafe { RedrawWindow(hwnd, ptr::null(), 0, 0x0101) } != 0 &&
               self.painted(index + 1), "paint-ack")
    }
}
