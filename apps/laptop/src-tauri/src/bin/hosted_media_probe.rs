//! Local disposable fixed-media probe. Never built by the default shell.

#![cfg_attr(windows, windows_subsystem = "windows")]

use std::{
    cell::RefCell,
    error::Error,
    fs::OpenOptions,
    io::Write,
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{Sender, channel},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

use stream_io_laptop_shell::{Outcome, Preview, Session};
use tauri::{
    PhysicalPosition, PhysicalSize, Rect as TauriRect, Webview, Window, WindowEvent,
    generate_context,
    menu::{Menu, MenuItem, Submenu},
    webview::{NewWindowResponse, WebviewBuilder},
    window::WindowBuilder,
};

mod hosted_shell_proof;
#[path = "../offline_navigation.rs"]
mod offline_navigation;
// Preserve the existing shared reference byte-for-byte; the shell formatter
// owns this probe, not the standalone native fixture's source.
#[rustfmt::skip]
#[path = "../../../../../tests/fixtures/windows-pane/pane_support.rs"]
mod pane;

type Trial<T> = Result<T, Box<dyn Error>>;
type Frames = [Vec<u32>; 4];
type DecodeResult = Result<Frames, &'static str>;

enum Completion {
    Verified(Frames),
    SyntheticPending,
}

struct Work {
    owner: Session,
    join: JoinHandle<Result<Completion, &'static str>>,
}

#[derive(Default)]
struct PendingProbe {
    started: Option<Arc<AtomicBool>>,
    release: Option<Sender<()>>,
    observed: bool,
    blocked: bool,
    joined_stale: bool,
}

const TIMER_ID: usize = 0x5349;
const PLAY: &str = "stream-io-fixed-media-play";
const STOP: &str = "stream-io-fixed-media-stop";
const RECEIPT_LIMIT: Duration = Duration::from_secs(8);
const GAP: u32 = 8;

thread_local! {
    static PLAYER: RefCell<Option<Player>> = const { RefCell::new(None) };
}

#[derive(Clone, Copy)]
struct Bounds {
    x: i32,
    y: i32,
    width: i32,
    height: i32,
}

#[repr(C)]
#[derive(Default)]
struct WinRect {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}

#[repr(C)]
struct Point {
    x: i32,
    y: i32,
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum Geometry {
    Idle,
    AwaitResize,
    Resized,
    Minimized,
    Restored,
}

#[link(name = "user32")]
unsafe extern "system" {
    fn IsIconic(window: isize) -> i32;
    fn IsWindow(window: isize) -> i32;
    fn GetWindowRect(window: isize, rect: *mut WinRect) -> i32;
    fn ScreenToClient(window: isize, point: *mut Point) -> i32;
    fn SetWindowPos(
        window: isize,
        after: isize,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
        flags: u32,
    ) -> i32;
    fn SetTimer(
        window: isize,
        id: usize,
        interval: u32,
        proc: Option<unsafe extern "system" fn(isize, u32, usize, u32)>,
    ) -> usize;
    fn KillTimer(window: isize, id: usize) -> i32;
}

/// Release the registration before destroying the HWND, then drop the class.
struct Surface {
    painter: pane::Painter,
    child: pane::Window,
    class: pane::Class,
}

impl Surface {
    fn open(parent: isize, size: PhysicalSize<u32>, frames: Frames) -> Trial<Self> {
        if !pane::owned(parent)
            || !(640..=8192).contains(&size.width)
            || !(300..=4320).contains(&size.height)
        {
            return Err("invalid fixed-media host layout".into());
        }
        let class = pane::Class::register().map_err(|why| why.0)?;
        let child = class.child(parent).map_err(|why| why.0)?;
        let painter = pane::Painter::attach(&child, frames).map_err(|why| why.0)?;
        let surface = Self {
            painter,
            child,
            class,
        };
        surface.apply_split(parent, size)?;
        Ok(surface)
    }

    fn apply_split(&self, parent: isize, size: PhysicalSize<u32>) -> Trial<()> {
        let x = size.width / 2 + GAP / 2;
        let width = i32::try_from(size.width - x)?;
        let height = i32::try_from(size.height)?;
        if width < pane::WIDTH as i32 || height < pane::HEIGHT as i32 {
            return Err("owned media geometry is too small to paint".into());
        }
        self.place(
            parent,
            Bounds {
                x: i32::try_from(x)?,
                y: 0,
                width,
                height,
            },
        )
    }

    /// Reposition and independently remeasure the native Win32 child.
    fn place(&self, parent: isize, bounds: Bounds) -> Trial<()> {
        let Bounds {
            x,
            y,
            width,
            height,
        } = bounds;
        let child = self.child.0;
        if !pane::owned(parent)
            || !pane::owned(child)
            || unsafe { pane::GetParent(child) } != parent
            || unsafe { SetWindowPos(child, 0, x, y, width, height, 0x14) } == 0
        {
            return Err("could not position the fixed-media child".into());
        }
        let mut rect = WinRect::default();
        if unsafe { GetWindowRect(child, &mut rect) } == 0 {
            return Err("could not remeasure native media child".into());
        }
        let mut origin = Point {
            x: rect.left,
            y: rect.top,
        };
        let mut end = Point {
            x: rect.right,
            y: rect.bottom,
        };
        if unsafe { ScreenToClient(parent, &mut origin) } == 0
            || unsafe { ScreenToClient(parent, &mut end) } == 0
            || (origin.x, origin.y, end.x, end.y) != (x, y, x + width, y + height)
        {
            return Err("unexpected measured native media child bounds".into());
        }
        Ok(())
    }

    fn close(self) -> Trial<()> {
        let Self {
            painter,
            child,
            class,
        } = self;
        let hwnd = child.0;
        drop(painter);
        child.close().map_err(|why| why.0)?;
        if unsafe { IsWindow(hwnd) } != 0 {
            return Err("owned media child survived destruction".into());
        }
        drop(class);
        Ok(())
    }
}

/// All mutable rendering state and handles live on the window owner thread.
struct Player {
    window: Window,
    web: Webview,
    parent: isize,
    layout: PhysicalSize<u32>,
    root: PathBuf,
    clock: Instant,
    started_at: Duration,
    phase: Preview,
    geometry: Geometry,
    active: Option<Session>,
    attempts: u8,
    paints: usize,
    worker: Option<Work>,
    pending_probe: PendingProbe,
    source: Option<Frames>,
    surface: Option<Surface>,
    closing: bool,
}

impl Player {
    fn mark(&self, name: &'static str, receipt: &'static [u8]) -> Trial<()> {
        OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(self.root.join(name))?
            .write_all(receipt)?;
        Ok(())
    }

    /// The fixed menu action only reserves a session and starts native work.
    fn play(&mut self) -> Trial<()> {
        if self.closing || self.attempts >= 5 {
            return Ok(());
        }
        if let Some(session) = self.active {
            self.probe_pending_restart(session)?;
            return Ok(());
        }

        let session = self.phase.start().ok_or("could not reserve preview")?;
        self.active = Some(session);
        self.attempts += 1;
        self.paints = 0;
        self.started_at = self.clock.elapsed();

        self.start_worker(session)?;
        Ok(())
    }

    fn start_worker(&mut self, session: Session) -> Trial<()> {
        if self.attempts == 1 {
            let (release, gated) = channel();
            let started = Arc::new(AtomicBool::new(false));
            let started_on_worker = Arc::clone(&started);
            let join = thread::Builder::new().spawn(move || {
                started_on_worker.store(true, Ordering::Release);
                gated
                    .recv_timeout(RECEIPT_LIMIT)
                    .map_err(|_| "synthetic pending worker was not released")?;
                Ok(Completion::SyntheticPending)
            })?;
            self.pending_probe.started = Some(started);
            self.pending_probe.release = Some(release);
            self.worker = Some(Work {
                owner: session,
                join,
            });
        } else if self.source.is_none() {
            if self.attempts != 2 || self.worker.is_some() || !self.pending_probe.joined_stale {
                return Err("the pinned decoder cannot start before stale cleanup".into());
            }
            self.worker = Some(Work {
                owner: session,
                join: thread::Builder::new().spawn(|| decode().map(Completion::Verified))?,
            });
        }
        Ok(())
    }

    fn probe_pending_restart(&mut self, session: Session) -> Trial<()> {
        if self.attempts == 1
            && self.phase.cleanup(session) == Some(Outcome::Stopped)
            && !self.pending_probe.blocked
        {
            if self.phase.start().is_some() || self.worker.is_none() || self.worker_finished() {
                return Err("restart was not fenced while the worker was pending".into());
            }
            self.pending_probe.blocked = true;
            self.mark(
                "media-pending-restart-denied",
                b"restart_denied=1 worker_pending=1",
            )?;
            self.pending_probe
                .release
                .take()
                .ok_or("missing fixed pending-worker release")?
                .send(())?;
        }
        Ok(())
    }

    /// Fence stale work immediately, including when a worker is still running.
    fn stop(&mut self) -> Trial<()> {
        if let Some(session) = self.active {
            if self.phase.cleanup(session).is_none() {
                if !self.phase.stop(session) {
                    return Err("could not stop owned preview".into());
                }
                self.verify_pending_stop()?;
            }
        }
        if let Some(surface) = self.surface.take() {
            surface.close()?;
        }
        Ok(())
    }

    fn verify_pending_stop(&self) -> Trial<()> {
        if self.attempts == 1 {
            if !self.pending_probe.observed
                || self.paints != 0
                || self.surface.is_some()
                || self.worker.is_none()
                || self.worker_finished()
            {
                return Err("Stop did not fence the observed pending worker".into());
            }
            self.mark(
                "media-pending-stopped",
                b"worker_pending_during_stop=1 paints=0",
            )?;
        }
        Ok(())
    }

    fn worker_finished(&self) -> bool {
        self.worker
            .as_ref()
            .is_some_and(|work| work.join.is_finished())
    }

    /// Reap only finished workers, and never cache/present a stale lease.
    fn finish_worker(&mut self) -> Trial<()> {
        if self.worker_finished() {
            let work = self.worker.take().ok_or("missing decoder handle")?;
            let result = work.join.join().map_err(|_| "fixed worker panicked")??;
            if self.active != Some(work.owner) || self.phase.cleanup(work.owner).is_some() {
                self.observe_stale_completion(work.owner, &result)?;
                return Ok(());
            }
            match result {
                Completion::Verified(frames) => self.source = Some(frames),
                Completion::SyntheticPending => {
                    return Err("synthetic stale worker was not fenced".into());
                }
            }
        }
        Ok(())
    }

    fn observe_stale_completion(&mut self, owner: Session, result: &Completion) -> Trial<()> {
        if matches!(result, Completion::SyntheticPending)
            && self.active == Some(owner)
            && self.phase.cleanup(owner) == Some(Outcome::Stopped)
            && self.pending_probe.observed
            && self.pending_probe.blocked
        {
            if self.source.is_some() || self.surface.is_some() || self.paints != 0 {
                return Err("stale worker owned presentation state".into());
            }
            self.pending_probe.joined_stale = true;
        }
        Ok(())
    }

    fn observe_pending_probe(&mut self, now: Duration) -> Trial<()> {
        if self.pending_probe.observed {
            return Ok(());
        }
        if self.paints != 0 || self.surface.is_some() || self.source.is_some() {
            return Err("synthetic worker had unexpected media authority".into());
        }
        let started = self
            .pending_probe
            .started
            .as_ref()
            .is_some_and(|flag| flag.load(Ordering::Acquire));
        if started {
            if self.worker.is_none() || self.worker_finished() {
                return Err("synthetic worker was not still pending".into());
            }
            self.mark(
                "media-worker-pending",
                b"synthetic_worker_pending=1 paints=0",
            )?;
            self.pending_probe.observed = true;
        } else if now.saturating_sub(self.started_at) > RECEIPT_LIMIT {
            return Err("synthetic worker did not start".into());
        }
        Ok(())
    }

    fn apply_web_geometry(&self, size: PhysicalSize<u32>) -> Trial<()> {
        let origin = PhysicalPosition::new(0, 0);
        self.web.set_bounds(TauriRect {
            position: origin.into(),
            size: size.into(),
        })?;
        if self.web.size()? != size || self.web.position()? != origin {
            return Err("unexpected Tauri-reported controls geometry".into());
        }
        Ok(())
    }

    fn apply_layout(&mut self, size: PhysicalSize<u32>) -> Trial<()> {
        if !(648..=8192).contains(&size.width) || !(300..=4320).contains(&size.height) {
            return Err("invalid size for active media".into());
        }
        let surface = self.surface.as_ref().ok_or("missing owned active pane")?;
        surface.painter.pause(self.paints).map_err(|why| why.0)?;
        self.apply_web_geometry(PhysicalSize::new(size.width / 2 - GAP / 2, size.height))?;
        surface.apply_split(self.parent, size)?;
        self.layout = size;
        Ok(())
    }

    fn observe_minimized(&mut self, session: Session, now: Duration) -> Trial<bool> {
        if unsafe { IsIconic(self.parent) } != 0 {
            self.phase.visibility(session, false, now);
            if self.attempts == 3 && self.geometry == Geometry::Resized {
                if self.paints != 1 {
                    return Err("active media advanced before minimized observation".into());
                }
                self.surface
                    .as_ref()
                    .ok_or("missing owned minimized pane")?
                    .painter
                    .pause(1)
                    .map_err(|why| why.0)?;
                self.geometry = Geometry::Minimized;
                self.mark("media-minimized", b"native_minimized=1 paints=1")?;
            }
            return Ok(true);
        }
        Ok(false)
    }

    fn observe_restored(&mut self, size: PhysicalSize<u32>) -> Trial<()> {
        if size != self.layout {
            return Err("restored parent did not retain the resized geometry".into());
        }
        // Demonstrate reapplication, not a check of cached bounds.
        self.apply_web_geometry(PhysicalSize::new(12, 12))?;
        self.surface
            .as_ref()
            .ok_or("missing active pane during restore")?
            .place(
                self.parent,
                Bounds {
                    x: 20,
                    y: 20,
                    width: 12,
                    height: 12,
                },
            )?;
        self.apply_layout(size)?;
        self.geometry = Geometry::Restored;
        self.mark(
            "media-restored",
            b"native_restored_split=1 paints_before_resume=1",
        )?;
        Ok(())
    }

    fn observe_geometry(&mut self, size: PhysicalSize<u32>) -> Trial<()> {
        if self.attempts == 3 && self.paints == 1 {
            match self.geometry {
                Geometry::AwaitResize if size != self.layout => {
                    if size.width == self.layout.width || size.height == self.layout.height {
                        return Err("both media canvas dimensions must change".into());
                    }
                    self.apply_layout(size)?;
                    self.geometry = Geometry::Resized;
                    self.mark("media-resized", b"native_resized_split=1 paints=1")?;
                }
                Geometry::Minimized => {
                    self.observe_restored(size)?;
                }
                _ => {}
            }
        }
        Ok(())
    }

    /// Accept only the fixed active-media geometry sequence on this session.
    fn sync_geometry(&mut self, session: Session, now: Duration) -> Trial<bool> {
        if self.observe_minimized(session, now)? {
            return Ok(false);
        }

        let size = self.window.inner_size()?;
        self.observe_geometry(size)?;
        if size != self.layout {
            return Err("unexpected unverified active media layout".into());
        }
        self.phase.visibility(session, true, now);
        Ok(true)
    }

    fn finish_session(&mut self, session: Session, outcome: Outcome) -> Trial<()> {
        if self.worker.is_some() {
            return Ok(());
        }
        if let Some(surface) = self.surface.take() {
            surface.close()?;
        }
        if !self.phase.cleaned(session) {
            return Err("cleanup acknowledgement was rejected".into());
        }
        self.active = None;
        if self.closing {
            return Ok(());
        }
        match (self.attempts, outcome, self.paints) {
            (1, Outcome::Stopped, 0) if self.pending_probe.joined_stale => self.mark(
                "media-stale-joined",
                b"worker_joined=1 stale_discarded=1 paints=0 restart_available=1",
            ),
            (2, Outcome::Stopped, 1) => self.mark("media-stopped", b"stopped=1 pane_released=1"),
            (3, Outcome::Completed, 4) => self.mark(
                "media-completed",
                b"fresh_paints=4 ordered_pts=0,333333,666666,1000000 pane_released=1",
            ),
            (4, Outcome::Failed, 0) => self.mark(
                "media-setup-failed",
                b"setup_failed_after_attach=1 paints=0 pane_released=1",
            ),
            _ => Err("unexpected fixed-media completion".into()),
        }
    }

    fn ensure_surface(&mut self, session: Session, now: Duration) -> Trial<bool> {
        if self.surface.is_none() {
            let Some(frames) = self.source.as_ref() else {
                if now.saturating_sub(self.started_at) > RECEIPT_LIMIT {
                    return Err("asynchronous decoder exceeded hosted probe budget".into());
                }
                return Ok(false);
            };
            self.surface = Some(Surface::open(self.parent, self.layout, frames.clone())?);
            if self.attempts == 4 {
                // Exercise setup failure after actual native pane/painter
                // attachment, before the clock or any paint is authorized.
                let surface = self.surface.as_ref().ok_or("missing setup-failure pane")?;
                if !surface.painter.painted(0) || !self.phase.fail(session) {
                    return Err("could not fence the fixed setup failure".into());
                }
                return Ok(false);
            }
            if !self.phase.ready(session, now) {
                return Err("could not attach the native preview pane".into());
            }
        }
        Ok(true)
    }

    fn record_paint(&mut self) -> Trial<()> {
        if self.attempts == 2 {
            self.mark("media-first-painted", b"native_first_paint=1 pts=0")?;
        } else if self.attempts == 3 && self.paints == 1 {
            self.geometry = Geometry::AwaitResize;
            self.mark("media-restart-first", b"native_restart_first=1 pts=0")?;
        } else if self.attempts == 5 {
            self.mark("media-close-active", b"native_active_at_close=1 pts=0")?;
        }
        Ok(())
    }

    fn paint_next(&mut self, session: Session, now: Duration) -> Trial<()> {
        if let Some(permit) = self.phase.next_paint(session, now) {
            let surface = self.surface.as_ref().ok_or("missing native pane")?;
            if !self.phase.owns_paint(permit) || permit.index() != self.paints {
                return Err("unexpected native paint permit".into());
            }
            surface.painter.paint(permit.index()).map_err(|why| why.0)?;
            if !self.phase.painted(permit) {
                return Err("could not commit native GDI acknowledgement".into());
            }
            self.paints += 1;
            self.record_paint()?;
        }
        Ok(())
    }

    fn hold_after_first_paint(&self) -> bool {
        self.paints == 1
            && (matches!(self.attempts, 2 | 5)
                || (self.attempts == 3 && self.geometry != Geometry::Restored))
    }

    fn advance(&mut self) -> Trial<()> {
        self.finish_worker()?;
        let Some(session) = self.active else {
            return Ok(());
        };
        if let Some(outcome) = self.phase.cleanup(session) {
            return self.finish_session(session, outcome);
        }

        let now = self.clock.elapsed();
        if self.attempts == 1 {
            return self.observe_pending_probe(now);
        }
        if !self.sync_geometry(session, now)? {
            return Ok(());
        }
        if !self.ensure_surface(session, now)? {
            return Ok(());
        }
        if self.hold_after_first_paint() {
            // Hosted acceptance deliberately holds the first run after one
            // real acknowledgement so Stop is deterministic, not a race.
            return Ok(());
        }
        self.paint_next(session, now)?;
        Ok(())
    }
}

/// Decoder execution and immutable pixel conversion happen off the GUI thread.
fn decode() -> DecodeResult {
    let (luma, pts) = pane::decode().map_err(|why| why.0)?;
    if pts != pane::EXPECTED {
        return Err("fixed decoder reported unexpected PTS");
    }
    pane::materialize(&luma).map_err(|why| why.0)
}

/// Existing Win32 message pump runs this fixed timer on the HWND owner.
unsafe extern "system" fn tick(parent: isize, _message: u32, id: usize, _time: u32) {
    if id != TIMER_ID || !pane::owned(parent) {
        return;
    }
    let result = std::panic::catch_unwind(|| {
        let close = PLAYER.with(|state| -> Trial<Option<Window>> {
            let Ok(mut slot) = state.try_borrow_mut() else {
                return Ok(None);
            };
            let Some(player) = slot.as_mut() else {
                return Ok(None);
            };
            if player.parent == parent {
                player.advance()?;
                if player.closing && player.active.is_none() && player.worker.is_none() {
                    return Ok(Some(player.window.clone()));
                }
            }
            Ok(None)
        })?;
        if let Some(window) = close {
            window.close()?;
        }
        Ok::<(), Box<dyn Error>>(())
    });
    if !matches!(result, Ok(Ok(()))) {
        // A failed probe must not emit normal-close or playback evidence.
        std::process::exit(1);
    }
}

fn close_event(parent: isize, event: &WindowEvent) {
    let WindowEvent::CloseRequested { api, .. } = event else {
        return;
    };
    let result = PLAYER.with(|state| -> Trial<()> {
        let mut slot = state.try_borrow_mut()?;
        let Some(player) = slot.as_mut() else {
            return Ok(());
        };
        player.closing = true;
        player.stop()?;
        if player.worker.is_some() || player.active.is_some() {
            api.prevent_close();
            return Ok(());
        }
        if unsafe { KillTimer(parent, TIMER_ID) } == 0 {
            return Err("could not disarm owned media timer".into());
        }
        player.source.take();
        player.mark(
            "media-closed",
            b"worker_joined=1 cache_released=1 timer_disarmed=1",
        )?;
        slot.take();
        Ok(())
    });
    if result.is_err() {
        std::process::exit(1);
    }
}

fn valid_host(parent: isize, size: PhysicalSize<u32>) -> bool {
    pane::owned(parent) && (640..=8192).contains(&size.width) && (300..=4320).contains(&size.height)
}

fn create_window(app: &tauri::App) -> Trial<Window> {
    let config = &app.config().app.windows[0];
    let play = MenuItem::with_id(app, PLAY, "Play fixed test clip", true, None::<&str>)?;
    let stop = MenuItem::with_id(app, STOP, "Stop fixed test clip", true, None::<&str>)?;
    let group = Submenu::with_items(app, "Test media", true, &[&play, &stop])?;
    let menu = Menu::with_items(app, &[&group])?;
    let window = WindowBuilder::from_config(app, config)?
        .menu(menu)
        .on_menu_event(|window, event| {
            if window.label() != "main" {
                return;
            }
            let result = PLAYER.with(|state| -> Trial<()> {
                let mut slot = state.try_borrow_mut()?;
                let player = slot.as_mut().ok_or("fixed-media player not installed")?;
                match event.id().as_ref() {
                    PLAY => player.play(),
                    STOP => player.stop(),
                    _ => Ok(()),
                }
            });
            if result.is_err() {
                std::process::exit(1);
            }
        })
        .build()?;
    Ok(window)
}

fn main() -> Trial<()> {
    let root = hosted_shell_proof::scratch()?;
    let _sta = pane::Sta::enter().map_err(|why| why.0)?;
    tauri::Builder::default()
        .setup(move |app| {
            let config = &app.config().app.windows[0];
            let window = create_window(app)?;
            let parent = window.hwnd()?.0 as isize;
            let size = window.inner_size()?;
            if !valid_host(parent, size) {
                return Err("invalid media host window".into());
            }
            let web_size = PhysicalSize::new(size.width / 2 - GAP / 2, size.height);
            let origin = PhysicalPosition::new(0, 0);
            let web = window.add_child(
                WebviewBuilder::from_config(config)
                    .on_navigation(offline_navigation::allow_embedded_navigation)
                    .on_new_window(|_, _| NewWindowResponse::Deny)
                    .on_download(|_, _| false),
                origin,
                web_size,
            )?;
            if web.size()? != web_size || web.position()? != origin {
                return Err("unexpected media shell control bounds".into());
            }
            PLAYER.with(|state| {
                *state.borrow_mut() = Some(Player {
                    window: window.clone(),
                    web,
                    parent,
                    layout: size,
                    root: root.clone(),
                    clock: Instant::now(),
                    started_at: Duration::ZERO,
                    phase: Preview::default(),
                    geometry: Geometry::Idle,
                    active: None,
                    attempts: 0,
                    paints: 0,
                    worker: None,
                    pending_probe: PendingProbe::default(),
                    source: None,
                    surface: None,
                    closing: false,
                });
            });
            window.on_window_event(move |event| close_event(parent, event));
            if unsafe { SetTimer(parent, TIMER_ID, 10, Some(tick)) } != TIMER_ID {
                return Err("could not arm owned media timer".into());
            }
            Ok(())
        })
        .run(generate_context!())?;
    Ok(())
}
