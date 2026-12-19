//! Passive application preview: native fixed controls and status, no IPC.

use std::{
    cell::RefCell,
    error::Error,
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

use stream_io_laptop_shell::{
    Outcome, Preview, Session,
    fixture_diagnostics::{ClipPhase as Status, ClipSampler, ClipSnapshot, Reading},
};
use tauri::{
    Context, PhysicalPosition, PhysicalSize, Rect as TauriRect, Webview, Window, WindowEvent, Wry,
    menu::{Menu, MenuItem, Submenu},
    webview::{NewWindowResponse, WebviewBuilder},
    window::WindowBuilder,
};

use crate::offline_navigation::allow_embedded_navigation;

// Keep the standalone painter identical to the validated reference.
#[rustfmt::skip]
#[path = "../../../../tests/fixtures/windows-pane/pane_support.rs"]
mod pane;

type Trial<T> = Result<T, Box<dyn Error>>;
type Frames = [Vec<u32>; 4];
type DecodeResult = Result<Frames, &'static str>;

const TIMER_ID: usize = 0x5349;
const PLAY: &str = "stream-io-private-fixed-play";
const STOP: &str = "stream-io-private-fixed-stop";
const GAP: u32 = 8;
const PREPARATION_LIMIT: Duration = Duration::from_secs(8);

// Deliberate fixed slow-motion makes 4 diagnostic frames visible to a human.
// Permit order still comes from the same verified source PTS.
const SLOW_MOTION: u32 = 16;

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

fn title(status: Status) -> &'static str {
    match status {
        Status::Idle => "Stream I/O Laptop | Fixed preview ready",
        Status::Preparing => "Stream I/O Laptop | Preparing fixed clip",
        Status::Playing => "Stream I/O Laptop | Playing fixed clip (slow motion)",
        Status::Paused => "Stream I/O Laptop | Fixed preview paused",
        Status::Stopping => "Stream I/O Laptop | Stopping fixed preview",
        Status::Stopped => "Stream I/O Laptop | Fixed preview stopped",
        Status::Complete => "Stream I/O Laptop | Fixed preview complete",
        Status::Unavailable => "Stream I/O Laptop | Fixed preview unavailable (reopen app)",
    }
}

/// Read-only, app-owned menu. No media or arbitrary text crosses this boundary.
struct DiagnosticsMenu {
    connection: Submenu<Wry>,
    phase: MenuItem<Wry>,
    age: MenuItem<Wry>,
    count: MenuItem<Wry>,
    cadence: MenuItem<Wry>,
}

impl DiagnosticsMenu {
    fn new(app: &tauri::App) -> tauri::Result<Self> {
        let panel = Submenu::new(app, "Diagnostics", true)?;
        let row = |label: &str| -> tauri::Result<MenuItem<Wry>> {
            let item = MenuItem::new(app, label, false, None::<&str>)?;
            panel.append(&item)?;
            Ok(item)
        };
        row("Source    Synthetic fixed clip (slow motion)")?;
        let phase = row("Phase    Idle")?;
        row("Health    Unknown (short clip)")?;
        let age = row("Sample age    Unknown (no marker)")?;
        let count = row("Unique software markers    Unknown")?;
        let cadence = row("Presentation cadence    Unknown (need two markers)")?;
        for label in [
            "Network RTT    Unavailable",
            "TCP retransmissions    Unavailable",
            "Packet loss    Unavailable",
            "Media arrival variation    Unavailable",
            "Capture-to-presentation latency    Unavailable",
        ] {
            row(label)?;
        }
        Ok(Self {
            connection: Submenu::with_items(app, "Connection", true, &[&panel])?,
            phase,
            age,
            count,
            cadence,
        })
    }

    fn render(&self, snapshot: ClipSnapshot) -> tauri::Result<()> {
        let (age, count) = reading_labels(snapshot);
        let cadence = match (snapshot.cadence(), snapshot.span) {
            (Some(rate), Some(span)) => format!("{rate:.2} fps over {} ms", span.as_millis()),
            _ if matches!(snapshot.reading, Reading::Stale { .. }) => "Unknown (stale)".into(),
            _ => "Unknown (need two markers)".into(),
        };
        self.age.set_text(format!("Sample age    {age}"))?;
        self.count
            .set_text(format!("Unique software markers    {count}"))?;
        self.cadence
            .set_text(format!("Presentation cadence    {cadence}"))?;
        self.phase
            .set_text(format!("Phase    {:?}", snapshot.phase))
    }
}

fn reading_labels(snapshot: ClipSnapshot) -> (String, String) {
    match snapshot.reading {
        Reading::WaitingForWindow => ("Unknown (no marker)".into(), "Unknown".into()),
        Reading::Stale { age } => (
            format!("{} s (stale)", age.as_secs()),
            "Unknown (stale)".into(),
        ),
        Reading::Fresh {
            age,
            unique_presentations_in_window: n,
            ..
        } => {
            let age = if snapshot.phase == Status::Complete {
                format!("{} ms at completion", age.as_millis())
            } else if age.as_secs() == 0 {
                "< 1 s".into()
            } else {
                format!("{} s", age.as_secs())
            };
            (age, n.to_string())
        }
    }
}

struct Work {
    owner: Session,
    join: JoinHandle<DecodeResult>,
}

/// UI-thread-only state. A worker owns no native handle or UI callback.
struct Player {
    window: Window,
    web: Webview,
    parent: isize,
    layout: PhysicalSize<u32>,
    clock: Instant,
    started_at: Instant,
    policy: Preview,
    active: Option<Session>,
    source: Option<Frames>,
    surface: Option<Surface>,
    worker: Option<Work>,
    attempted_decode: bool,
    unavailable: bool,
    timer: bool,
    paints: usize,
    status: Status,
    sampler: ClipSampler,
    diagnostics: Option<DiagnosticsMenu>,
    next_refresh: Duration,
}

impl Player {
    fn allowed_window(&self, window: &Window) -> bool {
        window.label() == "main"
            && self.web.label() == "main"
            && pane::owned(self.parent)
            && window
                .hwnd()
                .is_ok_and(|hwnd| hwnd.0 as isize == self.parent)
            && self
                .web
                .url()
                .is_ok_and(|url| allow_embedded_navigation(&url))
    }

    fn set_status(&mut self, status: Status) -> Trial<()> {
        if self.status != status {
            if status != Status::Playing {
                self.sampler.transition(status);
                self.refresh_diagnostics();
            }
            self.window.set_title(title(status))?;
            self.status = status;
        }
        Ok(())
    }

    // Rendering a reading has no authority over playback. Keep using the
    // existing media timer only while active. Completion freezes a summary.
    fn refresh_diagnostics(&mut self) {
        let now = self.clock.elapsed();
        self.next_refresh = now + Duration::from_secs(1);
        if let Some(menu) = &self.diagnostics
            && menu.render(self.sampler.snapshot(now)).is_err()
        {
            let _ = menu.connection.set_enabled(false);
            self.diagnostics = None;
        }
    }

    fn arm_timer(&mut self) -> Trial<()> {
        if !self.timer {
            if unsafe { SetTimer(self.parent, TIMER_ID, 10, Some(on_timer)) } != TIMER_ID {
                return Err("could not arm media window timer".into());
            }
            self.timer = true;
        }
        Ok(())
    }

    fn disarm_timer(&mut self) -> Trial<()> {
        if self.timer {
            if unsafe { KillTimer(self.parent, TIMER_ID) } == 0 {
                return Err("could not disarm media window timer".into());
            }
            self.timer = false;
        }
        Ok(())
    }

    fn play(&mut self) -> Trial<()> {
        if self.active.is_some() {
            return Ok(());
        }
        if self.unavailable || (self.source.is_none() && self.attempted_decode) {
            return self.set_status(Status::Unavailable);
        }
        self.arm_timer()?;
        let owner = self.policy.start().ok_or("preview already reserved")?;
        self.active = Some(owner);
        self.paints = 0;
        self.started_at = Instant::now();
        self.set_status(Status::Preparing)?;
        if self.source.is_none() {
            self.attempted_decode = true;
            self.worker = Some(Work {
                owner,
                join: thread::Builder::new().spawn(decode)?,
            });
        }
        Ok(())
    }

    fn stop(&mut self) -> Trial<()> {
        if let Some(session) = self.active {
            if self.policy.cleanup(session).is_none() && !self.policy.stop(session) {
                return Err("preview cleanup authority was rejected".into());
            }
            self.set_status(Status::Stopping)?;
        }
        if let Some(surface) = self.surface.take() {
            surface.close()?;
        }
        Ok(())
    }

    /// Retire the pane on error without moving media or details into WebView.
    fn fail(&mut self) {
        self.unavailable = true;
        if let Some(session) = self.active {
            if self.policy.cleanup(session).is_none() {
                self.policy.fail(session);
            }
        }
        if let Some(surface) = self.surface.take() {
            let _ = surface.close();
        }
        let _ = self.set_status(Status::Unavailable);
    }

    fn reap_finished(&mut self) -> Trial<()> {
        let finished = self
            .worker
            .as_ref()
            .is_some_and(|work| work.join.is_finished());
        if finished {
            let work = self.worker.take().ok_or("missing decoder handle")?;
            let result = work.join.join().map_err(|_| "fixed decoder panicked")?;
            if self.active == Some(work.owner) && self.policy.cleanup(work.owner).is_none() {
                self.source = Some(result?);
            }
        }
        Ok(())
    }

    fn fit_webview(&self, size: PhysicalSize<u32>, split: bool) -> Trial<()> {
        let canvas = if split {
            PhysicalSize::new(size.width / 2 - GAP / 2, size.height)
        } else {
            size
        };
        let origin = PhysicalPosition::new(0, 0);
        self.web.set_bounds(TauriRect {
            position: origin.into(),
            size: canvas.into(),
        })?;
        if self.web.size()? != canvas || self.web.position()? != origin {
            return Err("controls bounds were not verified".into());
        }
        Ok(())
    }

    fn finish(&mut self, session: Session, outcome: Outcome) -> Trial<()> {
        if let Some(surface) = self.surface.take() {
            surface.close()?;
        }
        if !self.policy.cleaned(session) {
            return Err("preview cleanup was not acknowledged".into());
        }
        self.active = None;
        self.disarm_timer()?;
        if unsafe { IsIconic(self.parent) } == 0 {
            self.fit_webview(self.window.inner_size()?, false)?;
        }
        self.set_status(self.completion_status(outcome))
    }

    fn completion_status(&self, outcome: Outcome) -> Status {
        match outcome {
            _ if self.unavailable => Status::Unavailable,
            Outcome::Stopped if self.source.is_none() && self.attempted_decode => {
                Status::Unavailable
            }
            Outcome::Stopped => Status::Stopped,
            Outcome::Completed => Status::Complete,
            Outcome::Failed => Status::Unavailable,
        }
    }

    fn finish_cleanup(&mut self, session: Session) -> Trial<bool> {
        if let Some(outcome) = self.policy.cleanup(session) {
            if self.worker.is_none() {
                self.finish(session, outcome)?;
            } else if self.started_at.elapsed() > PREPARATION_LIMIT {
                // In-process COM is not interruptible. The UI stays usable:
                // the pane is already gone, no late render or restart is
                // permitted, and closing the app ends its owned process.
                self.unavailable = true;
                self.set_status(Status::Unavailable)?;
            }
            return Ok(true);
        }
        Ok(false)
    }

    fn ensure_surface(
        &mut self,
        session: Session,
        size: PhysicalSize<u32>,
        now: Duration,
    ) -> Trial<bool> {
        if self.surface.is_none() {
            let Some(frames) = self.source.as_ref() else {
                if self.started_at.elapsed() > PREPARATION_LIMIT {
                    return Err("fixed clip preparation exceeded the budget".into());
                }
                return Ok(false);
            };
            self.fit_webview(size, true)?;
            self.surface = Some(Surface::open(self.parent, size, frames.clone())?);
            self.layout = size;
            if !self.policy.ready(session, now) {
                return Err("could not attach the fixed preview".into());
            }
        }
        Ok(true)
    }

    fn paint_visible(
        &mut self,
        session: Session,
        size: PhysicalSize<u32>,
        now: Duration,
    ) -> Trial<()> {
        if let Some(surface) = self.surface.as_ref() {
            if size != self.layout || self.status == Status::Paused {
                self.policy.visibility(session, false, now);
                surface.painter.pause(self.paints).map_err(|why| why.0)?;
                self.fit_webview(size, true)?;
                surface.apply_split(self.parent, size)?;
                unsafe { pane::ShowWindow(surface.child.0, 4) };
                self.layout = size;
            }
        }
        if self.surface.is_some() {
            self.paint_next(session, now)?;
        }
        Ok(())
    }

    fn paint_next(&mut self, session: Session, now: Duration) -> Trial<()> {
        self.policy.visibility(session, true, now);
        if let Some(permit) = self.policy.next_paint(session, now) {
            if !self.policy.owns_paint(permit) {
                return Err("stale fixed media paint permit".into());
            }
            self.surface
                .as_ref()
                .ok_or("missing fixed media surface")?
                .painter
                .paint(permit.index())
                .map_err(|why| why.0)?;
            if !self.policy.painted(permit) {
                return Err("fixed media paint acknowledgement rejected".into());
            }
            self.paints += 1;
            // Observe the policy's exact accepted index on the unscaled
            // monotonic clock. Repaints and rejected permits never enter.
            self.sampler.transition(Status::Playing);
            self.sampler
                .acknowledged(permit.index(), self.clock.elapsed());
            self.refresh_diagnostics();
            self.set_status(Status::Playing)?;
        } else if self.status == Status::Playing && self.clock.elapsed() >= self.next_refresh {
            self.refresh_diagnostics();
        }
        Ok(())
    }

    fn visible_size(
        &mut self,
        session: Session,
        now: Duration,
    ) -> Trial<Option<PhysicalSize<u32>>> {
        if unsafe { IsIconic(self.parent) } != 0 {
            self.policy.visibility(session, false, now);
            if let Some(surface) = self.surface.as_ref() {
                surface.painter.pause(self.paints).map_err(|why| why.0)?;
            }
            self.set_status(Status::Paused)?;
            return Ok(None);
        }

        let size = self.window.inner_size()?;
        if !(648..=8192).contains(&size.width) || !(300..=4320).contains(&size.height) {
            // Do not paint when a monitor or platform constraint makes the
            // verified side-by-side rectangle unavailable.
            self.policy.visibility(session, false, now);
            if let Some(surface) = self.surface.as_ref() {
                surface.painter.pause(self.paints).map_err(|why| why.0)?;
                unsafe { pane::ShowWindow(surface.child.0, 0) };
            }
            self.fit_webview(size, false)?;
            self.set_status(Status::Paused)?;
            return Ok(None);
        }
        Ok(Some(size))
    }

    fn pulse(&mut self) -> Trial<()> {
        self.reap_finished()?;
        let Some(session) = self.active else {
            return self.disarm_timer();
        };

        if self.finish_cleanup(session)? {
            return Ok(());
        }

        let now = self.clock.elapsed() / SLOW_MOTION;
        let Some(size) = self.visible_size(session, now)? else {
            return Ok(());
        };
        if !self.ensure_surface(session, size, now)? {
            return Ok(());
        }
        if size != self.layout {
            // A synchronous resize pauses the painter without changing the
            // player's title or schedule. Do not span it with an interval.
            self.sampler.transition(Status::Paused);
            self.sampler.transition(self.status);
            self.refresh_diagnostics();
        }
        self.paint_visible(session, size, now)?;
        Ok(())
    }
}

fn decode() -> DecodeResult {
    let (luma, pts) = pane::decode().map_err(|why| why.0)?;
    if pts != pane::EXPECTED {
        return Err("fixed clip timestamps failed verification");
    }
    pane::materialize(&luma).map_err(|why| why.0)
}

/// Exact owned UI timer. No worker sends a callback into the WebView.
unsafe extern "system" fn on_timer(hwnd: isize, _message: u32, id: usize, _time: u32) {
    if id != TIMER_ID || !pane::owned(hwnd) {
        return;
    }
    let result = std::panic::catch_unwind(|| {
        PLAYER.with(|state| {
            if let Ok(mut slot) = state.try_borrow_mut()
                && let Some(player) = slot.as_mut()
                && player.parent == hwnd
                && player.pulse().is_err()
            {
                player.fail();
            }
        });
    });
    if result.is_err() {
        // Never unwind through the native timer ABI. A probe cannot claim
        // normal close or playback if the owner thread panicked.
        std::process::exit(1);
    }
}

fn window_event(event: &WindowEvent) {
    PLAYER.with(|state| {
        let Ok(mut slot) = state.try_borrow_mut() else {
            return;
        };
        if matches!(event, WindowEvent::CloseRequested { .. }) {
            if let Some(mut player) = slot.take()
                && player.stop().and_then(|_| player.disarm_timer()).is_err()
            {
                std::process::exit(1);
            }
        } else if matches!(
            event,
            WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. }
        ) && let Some(player) = slot.as_mut()
            && player.active.is_none()
            && unsafe { IsIconic(player.parent) } == 0
            && let Ok(size) = player.window.inner_size()
            && player.fit_webview(size, false).is_err()
        {
            player.fail();
        }
    });
}

pub(crate) fn run(context: Context<Wry>) -> Trial<()> {
    let _sta = pane::Sta::enter().map_err(|why| why.0)?;
    tauri::Builder::default()
        .setup(|app| {
            let config = &app.config().app.windows[0];
            let play = MenuItem::with_id(app, PLAY, "Play fixed test clip", true, None::<&str>)?;
            let stop = MenuItem::with_id(app, STOP, "Stop fixed test clip", true, None::<&str>)?;
            let group = Submenu::with_items(app, "Fixed offline preview", true, &[&play, &stop])?;
            let menu = Menu::with_items(app, &[&group])?;
            let diagnostics = DiagnosticsMenu::new(app)
                .ok()
                .filter(|view| menu.append(&view.connection).is_ok());
            let window = WindowBuilder::from_config(app, config)?
                .title(title(Status::Idle))
                .min_inner_size(720., 400.)
                .menu(menu)
                .on_menu_event(|window, event| {
                    let action: &str = event.id().as_ref();
                    PLAYER.with(|state| {
                        if let Ok(mut slot) = state.try_borrow_mut()
                            && let Some(player) = slot.as_mut()
                            && player.allowed_window(window)
                        {
                            let result = match action {
                                PLAY => player.play(),
                                STOP => player.stop(),
                                _ => Ok(()),
                            };
                            if result.is_err() {
                                player.fail();
                            }
                        }
                    });
                })
                .build()?;
            let parent = window.hwnd()?.0 as isize;
            if !pane::owned(parent) {
                return Err("unowned fixed preview window".into());
            }
            let size = window.inner_size()?;
            let web = window.add_child(
                WebviewBuilder::from_config(config)
                    .on_navigation(allow_embedded_navigation)
                    .on_new_window(|_, _| NewWindowResponse::Deny)
                    .on_download(|_, _| false),
                PhysicalPosition::new(0, 0),
                size,
            )?;
            PLAYER.with(|state| {
                *state.borrow_mut() = Some(Player {
                    window: window.clone(),
                    web,
                    parent,
                    layout: size,
                    clock: Instant::now(),
                    started_at: Instant::now(),
                    policy: Preview::default(),
                    active: None,
                    source: None,
                    surface: None,
                    worker: None,
                    attempted_decode: false,
                    unavailable: false,
                    timer: false,
                    paints: 0,
                    status: Status::Idle,
                    sampler: ClipSampler::default(),
                    diagnostics,
                    next_refresh: Duration::ZERO,
                });
            });
            window.on_window_event(window_event);
            Ok(())
        })
        .run(context)?;
    Ok(())
}
