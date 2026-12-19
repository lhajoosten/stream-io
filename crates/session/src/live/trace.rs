//! One attempt, local observation order. Helper stderr can arrive after
//! transport events. Never compare the two machines' clock origins.
use std::{
    collections::VecDeque,
    io::{ErrorKind, Read},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

const LIMIT: usize = 256;
type Event = (u8, u32, u32, u32);

/// Bounded tail, including on failure. Counts cover only complete observed
/// records. A helper may omit samples when its diagnostic pipe is full.
#[derive(Default)]
pub struct DesktopTrace {
    events: VecDeque<Event>,
    extended: bool,
    incident: Option<super::Incident>,
    pub(super) attempt: Option<([u8; 16], [u8; 32])>,
    maxima: [Option<Event>; 20],
    total: u32,
    waits: u32,
    waited_us: u64,
    withheld: [u32; 3],
    peak: u32,
    skipped: u32,
}

impl std::fmt::Debug for DesktopTrace {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DesktopTrace")
            .field("total", &self.total)
            .field("events", &self.events)
            .finish_non_exhaustive()
    }
}

impl DesktopTrace {
    pub fn incident(&self) -> Option<super::Incident> {
        self.incident
    }
    /// Opt in to a larger in-memory trace before launching a desktop attempt.
    pub fn collecting() -> Self {
        Self {
            extended: true,
            ..Self::default()
        }
    }

    pub(super) fn collecting_enabled(&self) -> bool {
        self.extended
    }

    fn limit(&self) -> usize {
        if self.extended { 32768 } else { LIMIT }
    }
    /// Oldest first: event code, scheduled source tick, local duration
    /// (microseconds), and event-specific value. See live-diagnostics.md.
    pub fn events(&self) -> impl ExactSizeIterator<Item = (u8, u32, u32, u32)> + '_ {
        self.events.iter().copied()
    }

    /// First observed maximum for each timed stage, including evicted rows.
    pub fn maxima(&self) -> impl Iterator<Item = (u8, u32, u32, u32)> + '_ {
        self.maxima.iter().flatten().copied()
    }

    /// Includes events evicted from the tail.
    pub fn total(&self) -> u32 {
        self.total
    }

    /// Wait starts, completed wait microseconds, withheld by supersession,
    /// hidden and other, peak unacknowledged pictures, native skipped ticks.
    pub fn summary(&self) -> (u32, u64, u32, u32, u32, u32, u32) {
        let [superseded, hidden, other] = self.withheld;
        (
            self.waits,
            self.waited_us,
            superseded,
            hidden,
            other,
            self.peak,
            self.skipped,
        )
    }

    fn push(&mut self, row: Event) {
        let (code, _, us, value) = row;
        if matches!(code, 1..=3 | 5..=7 | 10..=17 | 19) {
            let peak = &mut self.maxima[usize::from(code)];
            if peak.is_none_or(|old| us > old.2) {
                *peak = Some(row);
            }
        }
        match code {
            4 => self.skipped = self.skipped.saturating_add(value),
            8 => {
                let n = &mut self.withheld[(value - 1) as usize];
                *n = n.saturating_add(1);
            }
            9 => self.waits = self.waits.saturating_add(1),
            10 => self.waited_us = self.waited_us.saturating_add(us.into()),
            11 => self.peak = self.peak.max(value),
            _ => (),
        }
        self.total = self.total.saturating_add(1);
        if self.events.len() == self.limit() {
            self.events.pop_front();
        }
        self.events.push_back(row);
    }
}

#[derive(Default)]
struct History {
    trace: DesktopTrace,
    operation: Option<(super::Operation, Instant)>,
    tcp_before: Option<(u32, Option<u32>)>,
    tcp_end: Option<(u32, Option<u32>)>,
    exit: Option<u8>,
    encoder: Option<(super::EncoderCategory, super::EncoderStage)>,
    pending: VecDeque<(u32, Instant)>,
}

impl History {
    fn elapsed(&mut self, code: u8, tick: u32, elapsed: Duration, value: u32) {
        if let Ok(us) = elapsed.as_micros().try_into() {
            self.trace.push((code, tick, us, value));
        }
    }
}

/// Never hold this lock over a read, write, parse or wait. Only the
/// installed traced path allocates a history.
#[derive(Clone, Default)]
pub(super) struct Recorder(Option<Arc<Mutex<History>>>);

impl Recorder {
    pub(super) fn collecting() -> Self {
        let recorder = Self::new();
        recorder.update(|h| {
            h.trace.extended = true;
            h.trace.events.reserve(h.trace.limit());
        });
        recorder
    }

    pub(super) fn identify(&self, id: &[u8; 16], binding: [u8; 32]) {
        self.update(|h| {
            if h.trace.extended {
                let mut context = ring::digest::Context::new(&ring::digest::SHA256);
                context.update(b"Stream IO paired diagnostic report v1");
                context.update(id);
                let mut key = [0; 16];
                key.copy_from_slice(&context.finish().as_ref()[..16]);
                h.trace.attempt = Some((key, binding));
            }
        });
    }
    pub fn new() -> Self {
        let mut history = History::default();
        history.trace.events.reserve(LIMIT);
        history.pending.reserve(2);
        Self(Some(Arc::new(Mutex::new(history))))
    }

    pub fn enabled(&self) -> bool {
        self.0.is_some()
    }

    fn update(&self, f: impl FnOnce(&mut History)) {
        if let Some(inner) = &self.0
            && let Ok(mut state) = inner.lock()
        {
            f(&mut state);
        }
    }

    pub fn finish(self) -> DesktopTrace {
        let mut trace = DesktopTrace::default();
        self.update(|history| {
            trace = std::mem::take(&mut history.trace);
            // stderr can arrive on either side of the worker's EOF. Join
            // the two observations only after the supervisor drains the pipe.
            if let (Some(incident), Some((category, stage))) =
                (&mut trace.incident, history.encoder)
            {
                incident.encoder_category = Some(category);
                incident.encoder_stage = Some(stage);
            }
        });
        trace
    }

    pub fn event(&self, code: u8, tick: u32, elapsed: Duration, value: u32) {
        self.update(|h| h.elapsed(code, tick, elapsed, value));
    }

    pub fn sent(&self, tick: u32, start: Instant, finish: Instant) {
        self.update(|h| {
            if h.pending.len() == 2 {
                return;
            }
            h.pending.push_back((tick, start));
            let depth = h.pending.len() as u32;
            h.elapsed(11, tick, finish.duration_since(start), depth);
            if let Some(&(oldest, at)) = h.pending.front() {
                h.elapsed(17, oldest, finish.duration_since(at), depth);
            }
        });
    }

    pub fn acked(&self, finish: Instant, wait: Option<Duration>) {
        self.update(|h| {
            if let Some((tick, start)) = h.pending.pop_front() {
                if let Some(duration) = wait {
                    h.elapsed(16, tick, duration, 2);
                }
                h.elapsed(
                    12,
                    tick,
                    finish.duration_since(start),
                    h.pending.len() as u32,
                );
            }
        });
    }

    // Drain every byte, including unrelated or unbounded stderr, but
    // discard an entire overlong line and any unterminated suffix at EOF.
    pub fn read(&self, mut pipe: impl Read, host: bool, ticks: u32) {
        let mut buffer = [0; 4096];
        let mut line = [0; 64];
        let mut len = 0;
        loop {
            let count = match pipe.read(&mut buffer) {
                Ok(0) => break,
                Ok(n) => n,
                Err(e) if e.kind() == ErrorKind::Interrupted => continue,
                Err(_) => break,
            };
            self.read_chunk(
                &buffer[..count],
                &mut line,
                &mut len,
                TraceSource { host, ticks },
            );
        }
    }
    fn read_chunk(&self, bytes: &[u8], line: &mut [u8; 64], len: &mut usize, source: TraceSource) {
        for &byte in bytes {
            if byte == b'\n' {
                if let Some(bytes) = line.get(..*len) {
                    self.record_line(bytes, source.host, source.ticks);
                }
                *len = 0;
            } else if let Some(slot) = line.get_mut(*len) {
                *slot = byte;
                *len += 1;
            } else {
                *len = line.len() + 1;
            }
        }
    }

    fn record_line(&self, bytes: &[u8], host: bool, ticks: u32) {
        if let Some(row) = native(bytes, host, ticks) {
            self.update(|h| h.trace.push(row));
        } else if host && let Some(failure) = super::evidence::encoder_failure(bytes) {
            self.update(|h| {
                h.encoder.get_or_insert(failure);
            });
        }
    }
}

struct TraceSource {
    host: bool,
    ticks: u32,
}

fn native(line: &[u8], host: bool, ticks: u32) -> Option<Event> {
    let line = line.strip_suffix(b"\r").unwrap_or(line);
    let mut fields = line.strip_prefix(b"SIO1 ")?.split(|b| *b == b' ');
    let mut number = || {
        let digits = fields.next()?;
        if digits.is_empty() || !digits.iter().all(u8::is_ascii_digit) {
            return None;
        }
        std::str::from_utf8(digits).ok()?.parse::<u32>().ok()
    };
    let (event, tick, us, value) = (number()?, number()?, number()?, number()?);
    if tick >= ticks || fields.next().is_some() {
        return None;
    }
    allowed_native(host, event, tick, us, value).then_some((
        event.try_into().ok()?,
        tick,
        us,
        value,
    ))
}

fn allowed_native(host: bool, event: u32, tick: u32, us: u32, value: u32) -> bool {
    if host {
        allowed_host(event, tick, us, value)
    } else {
        allowed_laptop(event, us, value)
    }
}

fn allowed_host(event: u32, tick: u32, us: u32, value: u32) -> bool {
    match event {
        1 => value <= 1,
        2 => value == 0,
        3 => value <= 16,
        4 => us == 0 && (1..=tick).contains(&value),
        18 => us == 0 && value > 0,
        20 => us == 0 && (1..=4).contains(&value),
        _ => false,
    }
}

fn allowed_laptop(event: u32, us: u32, value: u32) -> bool {
    match event {
        6 | 7 | 10 | 19 => value == 0,
        5 => value <= 15,
        8 => us == 0 && (1..=3).contains(&value),
        9 => us == 0 && value == 0,
        21 => us == 0 && (1..=16).contains(&value),
        _ => false,
    }
}

#[cfg(test)]
mod tests;

impl Recorder {
    pub(super) fn begin(&self, op: super::Operation) {
        self.update(|h| {
            if h.trace.extended {
                h.operation = Some((op, Instant::now()));
            }
        });
    }

    pub(super) fn tcp_before(&self, sample: Option<(u32, Option<u32>)>) {
        self.update(|h| h.tcp_before = sample);
    }

    pub(super) fn tcp_end(&self, sample: Option<(u32, Option<u32>)>) {
        self.update(|h| {
            h.tcp_end = sample;
            if let Some(i) = &mut h.trace.incident {
                (i.tcp_retransmitted_bytes, i.tcp_rtt_us) =
                    super::tcp_summary(h.tcp_before, sample);
            }
        });
    }

    pub(super) fn helper_exit(&self, code: Option<i32>) {
        self.update(|h| {
            h.exit = code.and_then(|n| u8::try_from(n).ok()).filter(|n| *n <= 7);
            if let Some(i) = &mut h.trace.incident {
                i.helper_exit = h.exit;
            }
        });
    }

    pub(super) fn error(&self, error: &(dyn std::error::Error + 'static)) {
        if self.enabled() {
            let (cause, raw) = super::evidence::classify(error);
            self.interrupt(cause, raw);
        }
    }

    pub(super) fn interrupt(&self, cause: super::Cause, os_error: Option<i32>) {
        self.update(|h| {
            if !h.trace.extended || h.trace.incident.is_some() {
                return;
            }
            let (operation, at) = h
                .operation
                .unwrap_or_else(|| (super::Operation::Setup, Instant::now()));
            let tick = |code| {
                h.trace
                    .events
                    .iter()
                    .rev()
                    .find(|row| row.0 == code)
                    .map(|row| row.1)
            };
            let (tcp_retransmitted_bytes, tcp_rtt_us) = super::tcp_summary(h.tcp_before, h.tcp_end);
            h.trace.incident = Some(super::Incident {
                cause,
                operation,
                os_error,
                operation_us: at.elapsed().as_micros().try_into().unwrap_or(u64::MAX),
                helper_exit: h.exit,
                encoder_category: None,
                encoder_stage: None,
                last_sent: tick(11),
                last_ack: tick(12),
                last_received: tick(13),
                last_reply: tick(15),
                tcp_rtt_us,
                tcp_retransmitted_bytes,
            });
        });
    }
}
