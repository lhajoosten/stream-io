//! Optional channels for one authenticated display share. The owner window
//! holds a Handle, the transport consumes the only Session. No default
//! device, device identity, grant, frame or action survives that session.
//! The controlled object is Status itself, never an OS input callback.
#![forbid(unsafe_code)]

use crate::Role;
use std::{
    collections::VecDeque,
    sync::{Arc, Mutex, MutexGuard},
    time::{Duration, Instant},
};

mod protocol;
pub(super) use protocol::Packet;
#[cfg(test)]
mod tests;

pub type Mono = [i16; 480];

/// One 10 ms block at 48 kHz. Zero-based sample position per activation.
/// The host's video source and optional first audio sample use QPC us.
/// Laptop receipt is a software marker, not presentation or audibility.
pub struct TimedBlock {
    pub pts: u64,
    pub pcm: Mono,
    pub captured_us: Option<u64>,
    pub tick: u32,
    /// Original desktop acquisition, including on repeated pictures.
    pub source_us: u64,
    /// Host QPC at encode completion only when repeating that acquisition.
    pub refresh_encoded_us: Option<u64>,
    pub arrived: Instant,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Reason {
    /// A complete, session-bound host stop on the authenticated connection.
    HostStopped,
    /// The current local policy explicitly records a revocation.
    Revoked,
    Timeout,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Phase {
    Connecting,
    Live,
    Ended,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Action {
    Left,
    Right,
    A(bool),
    B(bool),
}

/// The laptop must send Blur when focus moves to local controls, and
/// PointerLeft on pointer exit or capture loss. Coordinates are image
/// pixels in the fixed 1920 x 1080 fixture, never desktop coordinates.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PadEvent {
    Focus,
    Blur,
    PointerLeft,
    Pointer(u16, u16),
    Input(Action),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Status {
    pub phase: Phase,
    pub tick: u32,
    /// Previous completed frame exchange, including decoder pipe delivery.
    /// No claim about display latency or physical output.
    pub roundtrip_us: Option<u64>,
    pub local_audio: bool,
    pub peer_audio: bool,
    pub audio: bool,
    pub audio_epoch: u64,
    pub audio_revoked: bool,
    pub local_input: bool,
    pub peer_input: bool,
    pub input: bool,
    pub input_revoked: bool,
    pub pad_focused: bool,
    pub pointer: Option<(u16, u16)>,
    pub a: bool,
    pub b: bool,
    /// Host fixture target and applied action count.
    pub position: i8,
    pub events: u32,
}

impl Status {
    fn new() -> Self {
        Self {
            phase: Phase::Connecting,
            tick: 0,
            roundtrip_us: None,
            local_audio: false,
            peer_audio: false,
            audio: false,
            audio_epoch: 0,
            audio_revoked: false,
            local_input: false,
            peer_input: false,
            input: false,
            input_revoked: false,
            pad_focused: false,
            pointer: None,
            a: false,
            b: false,
            position: 0,
            events: 0,
        }
    }

    fn release(&mut self) {
        self.pad_focused = false;
        self.pointer = None;
        self.a = false;
        self.b = false;
    }

    fn button(&mut self, action: Action) -> bool {
        match action {
            Action::A(down) if self.a != down => self.a = down,
            Action::B(down) if self.b != down => self.b = down,
            Action::A(_) | Action::B(_) => return false,
            Action::Left | Action::Right => (),
        }
        true
    }
}

// Odd generations mean explicit permission. An off/on pair between two
// frames must be visible to the peer even if the final bit is unchanged.
#[derive(Default, Copy, Clone, PartialEq, Eq, Debug)]
struct Grants {
    audio: u64,
    input: u64,
}

const BLOCKS: usize = 8;
const ACTIONS: usize = 16;
const AUDIO_AGE: Duration = Duration::from_millis(120);
const ROUND: Duration = Duration::from_millis(250);
const HEARTBEAT: Duration = Duration::from_secs(2);

struct State {
    status: Status,
    requested: bool,
    reason: Option<Reason>,
    local: Grants,
    peer: Grants,
    sent: Grants,
    last_poll: Instant,
    last_round: Instant,
    // Bound the age from host submission through laptop dequeue. Keep the
    // conservative local origin separate from the actual arrival marker.
    blocks: VecDeque<(Instant, TimedBlock)>,
    next_pts: u64,
    last_capture: Option<u64>,
    actions: VecDeque<(Instant, Action)>,
    reset: bool,
}

impl State {
    fn queue_action(&mut self, action: Action) -> bool {
        if !self.status.button(action) {
            return false;
        }
        if self.actions.len() >= ACTIONS {
            // Revoking both holds is safer than dropping a release.
            self.set_input(false);
            return false;
        }
        self.actions.push_back((Instant::now(), action));
        true
    }

    fn audio(&mut self, active: bool) {
        if self.status.audio != active {
            self.status.audio = active;
            self.status.audio_epoch += 1;
            self.blocks.clear();
            self.next_pts = 0;
            self.last_capture = None;
        }
    }

    fn release(&mut self) {
        self.actions.clear();
        self.status.release();
        self.reset = true;
    }

    fn set_audio(&mut self, on: bool) {
        if self.status.local_audio != on {
            self.status.local_audio = on;
            self.status.audio_revoked = !on;
            self.local.audio += 1;
            self.audio(false);
        }
    }

    fn set_input(&mut self, on: bool) {
        if self.status.local_input != on {
            self.status.local_input = on;
            self.status.input_revoked = !on;
            self.local.input += 1;
            self.status.input = false;
            self.release();
        }
    }

    fn expire(&mut self) {
        if self.status.phase != Phase::Live {
            return;
        }
        if self.last_round.elapsed() >= ROUND || self.last_poll.elapsed() >= HEARTBEAT {
            self.set_audio(false);
            self.set_input(false);
        }
        if self
            .blocks
            .iter()
            .any(|(start, _)| start.elapsed() >= AUDIO_AGE)
        {
            self.set_audio(false);
        }
        if self
            .actions
            .front()
            .is_some_and(|(at, _)| at.elapsed() >= ROUND)
        {
            self.set_input(false);
        }
    }

    fn end(&mut self) {
        self.set_audio(false);
        self.set_input(false);
        self.status.peer_audio = false;
        self.status.peer_input = false;
        self.status.phase = Phase::Ended;
    }

    fn ready(&self) -> bool {
        self.status.phase == Phase::Live
            && self.last_round.elapsed() < ROUND
            && self.last_poll.elapsed() < HEARTBEAT
    }
}

/// Single-use. Pass to the display share on the same role. Dropping this
/// owner on any exit invalidates every UI and endpoint handle.
pub struct Session(Handle);

impl Session {
    pub(super) fn handle(&self) -> Handle {
        self.0.clone()
    }

    pub(super) fn finish(&self) {
        self.0.finish();
    }

    pub(super) fn note_host_stop(&self) {
        let mut s = self.0.lock();
        s.reason = Some(Reason::HostStopped);
        s.end();
    }

    /// The host calls this only between complete frames. The peer may
    /// already have disconnected. One best-effort nonblocking TLS write,
    /// no wait, no further data and never without an enrollment permit.
    pub(super) fn check_stop(
        &self,
        profile: &crate::Profile,
        tls: &mut crate::HostStream,
        id: &crate::SessionId,
    ) -> crate::Result<()> {
        if !self.0.requested() {
            return Ok(());
        }
        let _ = profile.try_authorized(|| {
            use std::io::Write;
            tls.sock.tcp.set_nonblocking(true)?;
            tls.sock.poll_control = None;
            tls.conn.writer().write_all(&crate::record(b"STOP", id))?;
            tls.conn.write_tls(&mut tls.sock)?;
            Ok(())
        });
        Err("local stop".into())
    }

    pub fn new(role: Role) -> (Self, Handle) {
        let now = Instant::now();
        let handle = Handle {
            role,
            state: Arc::new(Mutex::new(State {
                status: Status::new(),
                requested: false,
                reason: None,
                local: Grants::default(),
                peer: Grants::default(),
                sent: Grants::default(),
                last_poll: now,
                last_round: now,
                blocks: VecDeque::with_capacity(BLOCKS),
                next_pts: 0,
                last_capture: None,
                actions: VecDeque::with_capacity(ACTIONS),
                reset: false,
            })),
        };
        (Self(handle.clone()), handle)
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        self.finish();
    }
}

#[derive(Clone)]
pub struct Handle {
    role: Role,
    state: Arc<Mutex<State>>,
}

impl Handle {
    // Policy permit before state. Never perform network, file, device,
    // rendering or window operations while holding this lock.
    fn lock(&self) -> MutexGuard<'_, State> {
        let mut state = self.state.lock().unwrap_or_else(|e| {
            let mut state = e.into_inner();
            state.end();
            state
        });
        state.expire();
        state
    }

    /// The owner UI refreshes this at least once per second while live.
    pub fn poll(&self) -> Status {
        let mut state = self.lock();
        state.last_poll = Instant::now();
        state.status
    }

    /// Read without extending the UI heartbeat. Endpoint workers use this.
    pub fn status(&self) -> Status {
        self.lock().status
    }

    /// Local confirmation for this selected playback route only. Stop on
    /// output loss. Either party withdrawing requires two new approvals.
    pub fn set_audio(&self, on: bool) -> bool {
        let mut state = self.lock();
        if state.status.phase != Phase::Live || (on && !state.ready()) {
            return false;
        }
        state.set_audio(on);
        true
    }

    /// Local confirmation for the owned pad only.
    pub fn set_input(&self, on: bool) -> bool {
        let mut state = self.lock();
        if state.status.phase != Phase::Live || (on && !state.ready()) {
            return false;
        }
        state.set_input(on);
        true
    }

    /// Host playback loopback only. As in the audio trial, scale signed
    /// samples to ±10000 before submission. Never block video on a device.
    pub fn push_audio_at(&self, epoch: u64, pcm: Mono) -> bool {
        self.push(epoch, pcm, None)
    }

    pub fn push_timed_audio_at(&self, epoch: u64, pcm: Mono, captured_us: u64) -> bool {
        self.push(epoch, pcm, Some(captured_us))
    }

    fn push(&self, epoch: u64, pcm: Mono, captured_us: Option<u64>) -> bool {
        let mut state = self.lock();
        if self.role != Role::Host || !state.status.audio || state.status.audio_epoch != epoch {
            return false;
        }
        if state.blocks.len() >= BLOCKS
            || !valid_pcm(&pcm)
            || !valid_time(state.last_capture, captured_us)
        {
            state.set_audio(false);
            return false;
        }
        let pts = state.next_pts;
        let queued = Instant::now();
        state.blocks.push_back((
            queued,
            TimedBlock {
                pts,
                pcm,
                captured_us,
                tick: 0,
                source_us: 0,
                refresh_encoded_us: None,
                arrived: queued,
            },
        ));
        state.last_capture = captured_us;
        state.next_pts += 480;
        true
    }

    /// Laptop only. The caller must enforce local mute and volume at
    /// render time, and discard already pulled blocks on epoch change.
    pub fn pull_audio_at(&self, epoch: u64) -> Option<TimedBlock> {
        let mut state = self.lock();
        if self.role != Role::Laptop || !state.status.audio || state.status.audio_epoch != epoch {
            return None;
        }
        state.blocks.pop_front().map(|(_, block)| block)
    }

    pub fn pad_event(&self, event: PadEvent) -> bool {
        let mut state = self.lock();
        if self.role != Role::Laptop || !state.status.input {
            return false;
        }
        match event {
            PadEvent::Focus => state.status.pad_focused = true,
            PadEvent::Blur | PadEvent::PointerLeft => state.release(),
            _ if !state.status.pad_focused => return false,
            PadEvent::Pointer(x, y) => {
                if x >= 1920 || y >= 1080 {
                    state.release();
                    return false;
                }
                state.status.pointer = Some((x, y));
            }
            PadEvent::Input(action) => {
                return state.queue_action(action);
            }
        }
        true
    }

    /// Read after run_gameplay returns. None leaves the original failure
    /// unchanged. An unexpected EOF is never evidence of a host stop.
    pub fn reason(&self) -> Option<Reason> {
        self.lock().reason
    }

    pub(super) fn set_reason(&self, reason: Option<Reason>) {
        self.lock().reason = reason;
    }

    pub(super) fn role(&self) -> Role {
        self.role
    }

    pub(super) fn requested(&self) -> bool {
        self.lock().requested
    }

    pub(super) fn finish(&self) {
        self.lock().end();
    }

    pub fn stop(&self) {
        let mut s = self.lock();
        if s.status.phase != Phase::Ended {
            s.requested = true;
            s.end();
        }
    }
}

fn valid_pcm(pcm: &Mono) -> bool {
    pcm.iter().all(|sample| sample.unsigned_abs() <= 10_000)
}

fn valid_time(previous: Option<u64>, next: Option<u64>) -> bool {
    match (previous, next) {
        (None, None) => true,
        (_, Some(n)) => n != 0 && previous.is_none_or(|p| p < n),
        (Some(_), None) => false,
    }
}
