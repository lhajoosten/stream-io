//! Import the numeric subset of a paired installed trial. No timestamps, IDs,
//! connection details, arbitrary strings or video leave this module.
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::fs::File;
use std::io::Read;
use std::path::Path;

const TICKS: usize = 1800;
const MAX_BYTES: u64 = 2 * 1024 * 1024;
type Event = (u8, usize, u32, u32);
type Result<T> = std::result::Result<T, &'static str>;

#[derive(Deserialize)]
struct Report {
    version: u8,
    paired: bool,
    run: [u8; 16],
    host: bool,
    height: u32,
    fps: u32,
    mbps: u32,
    seconds: u32,
    outcome: String,
    observed: usize,
    events: Vec<Event>,
    incident: Option<Incident>,
}

#[derive(Deserialize)]
struct Incident {
    encoder_category: Option<String>,
    helper_exit: Option<i32>,
    cause: String,
}

#[derive(Serialize, Deserialize, Debug, Eq, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    Complete,
    EncoderMismatch,
    CancelledBeforeVideo,
}

#[derive(Serialize, Deserialize, Debug, Eq, PartialEq)]
pub struct Trial {
    pub mbps: u32,
    pub outcome: Outcome,
    pub inputs: usize,
    pub encoded: usize,
    pub sent: usize,
    pub received: usize,
    pub painted: usize,
    pub last_ack: Option<usize>,
    pub last_sent: Option<usize>,
    pub full_window_wait_us: u64,
    pub median_encode_us: Option<u32>,
    pub median_readback_us: Option<u32>,
    pub median_viewer_work_us: Option<u32>,
    pub readbacks_over_budget: usize,
    // One row per scheduled second. N = new, R = repeated, . = no accepted input recorded.
    pub schedule: Vec<String>,
}

fn read(path: &Path) -> Result<Report> {
    let file = File::open(path).map_err(|_| "cannot open report")?;
    if !file
        .metadata()
        .is_ok_and(|m| m.is_file() && m.len() <= MAX_BYTES)
    {
        return Err("expected a regular report up to 2 MiB");
    }
    let mut bytes = Vec::new();
    file.take(MAX_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| "read failed")?;
    if bytes.len() as u64 > MAX_BYTES {
        return Err("oversized report");
    }
    serde_json::from_slice(&bytes).map_err(|_| "invalid report JSON")
}

fn median(mut values: Vec<u32>) -> Option<u32> {
    values.sort_unstable();
    values.get(values.len() / 2).copied()
}

impl Report {
    fn profile_allowed(&self, control: bool) -> bool {
        (self.fps == 120 && matches!(self.mbps, 60 | 120))
            || (control && self.fps == 60 && matches!(self.mbps, 8 | 120 | 240))
    }

    fn matches_pair(&self, other: &Self) -> bool {
        self.run == other.run && self.mbps == other.mbps && self.fps == other.fps
    }

    fn validate(&self, host: bool, control: bool) -> Result<()> {
        if self.version != 1
            || self.host != host
            || !self.paired
            || self.height != 1440
            || self.seconds != 15
            || !self.profile_allowed(control)
        {
            return Err("unsupported paired 15-second 1440p profile or report role");
        }
        if self.events.len() != self.observed
            || self.observed > 32768
            || self.events.iter().any(|e| e.1 >= self.fps as usize * 15)
        {
            return Err("truncated history or tick outside trial");
        }
        Ok(())
    }

    fn ticks(&self, code: u8) -> Result<Vec<usize>> {
        let ticks: Vec<_> = self
            .events
            .iter()
            .filter(|e| e.0 == code)
            .map(|e| e.1)
            .collect();
        if ticks.windows(2).any(|p| p[0] >= p[1]) {
            return Err("duplicate or unordered stage ticks");
        }
        Ok(ticks)
    }

    fn durations(&self, code: u8) -> Vec<u32> {
        self.events
            .iter()
            .filter(|e| e.0 == code)
            .map(|e| e.2)
            .collect()
    }
}

fn classify(h: &Report, l: &Report) -> Result<Outcome> {
    match (
        h.outcome.as_str(),
        l.outcome.as_str(),
        &h.incident,
        &l.incident,
    ) {
        ("complete", "complete", None, None) => Ok(Outcome::Complete),
        ("failed", "failed", Some(i), Some(peer))
            if i.encoder_category.as_deref() == Some("mismatch")
                && i.helper_exit == Some(4)
                && peer.cause == "unexpected_eof" =>
        {
            Ok(Outcome::EncoderMismatch)
        }
        ("cancelled", "failed", Some(i), _)
            if i.helper_exit == Some(5) && h.events.is_empty() && l.events.is_empty() =>
        {
            Ok(Outcome::CancelledBeforeVideo)
        }
        _ => Err("unsupported outcome pair; inspect interruptions.csv"),
    }
}

fn viewer_work(l: &Report, paints: &[usize]) -> Result<Vec<u32>> {
    let mut total = vec![0u32; paints.len()];
    for stage in [19, 5, 6, 7] {
        if !l.ticks(stage)?.starts_with(paints) {
            return Err("missing viewer stage markers");
        }
        for (sum, us) in total.iter_mut().zip(l.durations(stage)) {
            *sum = sum.checked_add(us).ok_or("stage duration overflow")?;
        }
    }
    Ok(total)
}

#[derive(Serialize)]
pub struct Stages {
    fps: u32,
    mbps: u32,
    outcome: Outcome,
    unacknowledged_sends: usize,
    received_without_paint: usize,
    new_captures: usize,
    refresh_captures: usize,
    peak_outstanding_after_send: Option<Peak>,
    host: Vec<Stage>,
    laptop: Vec<Stage>,
}

#[derive(Serialize)]
struct Stage {
    name: &'static str,
    count: usize,
    last_observed_tick: Option<usize>,
    max_duration: Option<Duration>,
}

#[derive(Serialize)]
struct Peak {
    pictures: u32,
    tick: usize,
}

#[derive(Serialize)]
struct Duration {
    us: u32,
    tick: usize,
}

// The names and timing eligibility are fixed locally; report strings never enter output.
fn stage(report: &Report, code: u8, name: &'static str, timed: bool) -> Stage {
    let mut result = Stage {
        name,
        count: 0,
        last_observed_tick: None,
        max_duration: None,
    };
    for &(_, tick, us, _) in report.events.iter().filter(|e| e.0 == code) {
        result.count += 1;
        result.last_observed_tick = Some(tick);
        if timed
            && result
                .max_duration
                .as_ref()
                .is_none_or(|max| us > max.us || (us == max.us && tick < max.tick))
        {
            result.max_duration = Some(Duration { us, tick });
        }
    }
    result
}

fn stage_list(report: &Report, definitions: &[(u8, &'static str, bool)]) -> Vec<Stage> {
    definitions
        .iter()
        .map(|&(code, name, timed)| stage(report, code, name, timed))
        .collect()
}

// These constraints mirror the helper parser and the two-picture transport recorder.
fn valid_host_native((code, tick, us, value): Event) -> bool {
    match code {
        1 => value <= 1,
        2 => value == 0,
        3 => value <= 16,
        4 => us == 0 && value > 0 && value as usize <= tick,
        18 => us == 0 && value > 0,
        20 => us == 0 && (1..=4).contains(&value),
        _ => false,
    }
}

fn valid_host_transport((code, _, _, value): Event) -> bool {
    match code {
        11 | 17 => (1..=2).contains(&value),
        12 => value <= 1,
        16 => value == 2,
        _ => false,
    }
}

fn valid_laptop((code, _, us, value): Event) -> bool {
    match code {
        5 => value <= 15,
        6 | 7 | 10 | 13..=15 | 19 => value == 0,
        8 => us == 0 && (1..=3).contains(&value),
        9 => us == 0 && value == 0,
        21 => us == 0 && (1..=16).contains(&value),
        _ => false,
    }
}

#[derive(Default)]
struct SendWindow(VecDeque<usize>);

impl SendWindow {
    fn send(&mut self, tick: usize, depth: u32, limit: usize) -> Result<()> {
        if self.0.len() >= limit || self.0.len() + 1 != depth as usize {
            return Err("inconsistent send window");
        }
        self.0.push_back(tick);
        Ok(())
    }

    fn ack(&mut self, tick: usize, depth: u32) -> Result<()> {
        if self.0.pop_front() != Some(tick) || self.0.len() != depth as usize {
            return Err("inconsistent acknowledgement window");
        }
        Ok(())
    }

    fn oldest(&self, tick: usize, depth: u32) -> Result<()> {
        if self.0.front() != Some(&tick) || self.0.len() != depth as usize {
            return Err("inconsistent oldest pending picture");
        }
        Ok(())
    }

    fn observe(&mut self, (code, tick, _, depth): Event, limit: usize) -> Result<()> {
        match code {
            11 => self.send(tick, depth, limit),
            12 => self.ack(tick, depth),
            16 | 17 => self.oldest(tick, depth),
            _ => Ok(()),
        }
    }
}

fn validate_host_events(report: &Report) -> Result<()> {
    let captures = report.ticks(1)?;
    let mut window = SendWindow::default();
    for &event in &report.events {
        if !valid_host_native(event) && !valid_host_transport(event) {
            return Err("invalid event for report role");
        }
        window.observe(event, if report.fps == 60 { 1 } else { 2 })?;
        if matches!(event.0, 2 | 4 | 18) && captures.binary_search(&event.1).is_err() {
            return Err("host stage has no captured tick");
        }
    }
    Ok(())
}

fn validate_laptop_events(report: &Report) -> Result<()> {
    let received = report.ticks(13)?;
    let paints = report.ticks(7)?;
    for &event in &report.events {
        if !valid_laptop(event) {
            return Err("invalid event for report role");
        }
        if event.0 == 8 && paints.binary_search(&event.1).is_ok() {
            return Err("picture is both painted and withheld");
        }
        // Waiting screens can precede pictures. Other laptop picture stages
        // must identify a received tick, regardless of receipt order.
        if matches!(event.0, 5..=8 | 14 | 15 | 19 | 21) && received.binary_search(&event.1).is_err()
        {
            return Err("laptop picture stage has no received tick");
        }
    }
    Ok(())
}

fn peak_outstanding(report: &Report) -> Option<Peak> {
    let mut peak: Option<Peak> = None;
    for &(_, tick, _, pictures) in report.events.iter().filter(|e| e.0 == 11) {
        if peak
            .as_ref()
            .is_none_or(|p| pictures > p.pictures || (pictures == p.pictures && tick < p.tick))
        {
            peak = Some(Peak { pictures, tick });
        }
    }
    peak
}

pub fn stages(host: &Path, laptop: &Path) -> Result<Stages> {
    let h = read(host)?;
    let l = read(laptop)?;
    let history = validate_pair(&h, &l, true)?;
    validate_host_events(&h)?;
    validate_laptop_events(&l)?;
    Ok(Stages {
        fps: h.fps,
        mbps: h.mbps,
        outcome: history.outcome,
        unacknowledged_sends: history.sent.len() - history.ack.len(),
        received_without_paint: history.received.len() - history.painted.len(),
        new_captures: h.events.iter().filter(|e| e.0 == 1 && e.3 == 0).count(),
        refresh_captures: h.events.iter().filter(|e| e.0 == 1 && e.3 == 1).count(),
        peak_outstanding_after_send: peak_outstanding(&h),
        host: stage_list(
            &h,
            &[
                (1, "capture_poll", true),
                (2, "conversion_submission", true),
                (20, "encoder_input", false),
                (3, "encoder_input_to_output", true),
                (4, "scheduled_tick_gap", false),
                (11, "send", true),
                (12, "send_to_acknowledgement", true),
                (16, "full_window_ack_wait", true),
                (17, "oldest_pending_at_send", true),
                (18, "rejected_desktop_updates", false),
            ],
        ),
        laptop: stage_list(
            &l,
            &[
                (13, "receive", true),
                (14, "decoder_handoff", true),
                (15, "decoder_reply", true),
                (21, "decoder_input", false),
                (19, "decoder_input_to_output", true),
                (5, "texture_readback", true),
                (6, "bgra_conversion", true),
                (7, "software_paint", true),
                (8, "withheld_picture", false),
                (9, "waiting_screen_start", false),
                (10, "waiting_screen_end", true),
            ],
        ),
    })
}

pub fn import(host: &Path, laptop: &Path) -> Result<Trial> {
    let h = read(host)?;
    let l = read(laptop)?;
    let history = validate_pair(&h, &l, false)?;
    trial(&h, &l, history)
}

struct PairHistory {
    outcome: Outcome,
    input: Vec<usize>,
    encoded: Vec<usize>,
    sent: Vec<usize>,
    ack: Vec<usize>,
    received: Vec<usize>,
    painted: Vec<usize>,
    viewer_work: Vec<u32>,
}

fn validate_pair(h: &Report, l: &Report, control: bool) -> Result<PairHistory> {
    h.validate(true, control)?;
    l.validate(false, control)?;
    if !h.matches_pair(l) {
        return Err("different runs, frame rates or bitrate targets");
    }
    let mut history = PairHistory::read(h, l)?;
    if !history.consistent(&h.ticks(1)?) {
        return Err("inconsistent stage history; cannot infer missing ticks");
    }
    if h.events
        .iter()
        .filter(|e| e.0 == 1)
        .take(history.input.len())
        .any(|e| e.3 > 1)
    {
        return Err("invalid capture marker");
    }
    history.viewer_work = viewer_work(l, &history.painted)?;
    Ok(history)
}

impl PairHistory {
    fn read(h: &Report, l: &Report) -> Result<Self> {
        Ok(Self {
            outcome: classify(h, l)?,
            input: h.ticks(20)?,
            encoded: h.ticks(3)?,
            sent: h.ticks(11)?,
            ack: h.ticks(12)?,
            received: l.ticks(13)?,
            painted: l.ticks(7)?,
            viewer_work: Vec::new(),
        })
    }

    fn consistent(&self, captures: &[usize]) -> bool {
        captures.starts_with(&self.input)
            && self.input.starts_with(&self.encoded)
            && self.encoded.starts_with(&self.sent)
            && self.sent.starts_with(&self.received)
            && self.received.starts_with(&self.painted)
            && self.received.starts_with(&self.ack)
            && (self.outcome != Outcome::Complete
                || (!self.input.is_empty() && self.input == self.painted && self.ack == self.sent))
    }
}

fn trial(h: &Report, l: &Report, history: PairHistory) -> Result<Trial> {
    let mut ticks = [b'.'; TICKS];
    for &(_, tick, _, kind) in h
        .events
        .iter()
        .filter(|e| e.0 == 1)
        .take(history.input.len())
    {
        ticks[tick] = match kind {
            0 => b'N',
            1 => b'R',
            _ => return Err("invalid capture marker"),
        };
    }
    let reads = l.durations(5);
    Ok(Trial {
        mbps: h.mbps,
        outcome: history.outcome,
        inputs: history.input.len(),
        encoded: history.encoded.len(),
        sent: history.sent.len(),
        received: history.received.len(),
        painted: history.painted.len(),
        last_ack: history.ack.last().copied(),
        last_sent: history.sent.last().copied(),
        full_window_wait_us: h.durations(16).into_iter().map(u64::from).sum(),
        median_encode_us: median(h.durations(3)),
        readbacks_over_budget: reads
            .iter()
            .filter(|&&us| u64::from(us) * 120 > 1_000_000)
            .count(),
        median_readback_us: median(reads),
        median_viewer_work_us: median(history.viewer_work),
        schedule: ticks
            .chunks(120)
            .map(|r| r.iter().copied().map(char::from).collect())
            .collect(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn join(h: &Report, l: &Report, control: bool) -> Result<Trial> {
        trial(h, l, validate_pair(h, l, control)?)
    }
    fn pair() -> (Report, Report) {
        let make = |host, stages: &[u8]| Report {
            version: 1,
            paired: true,
            run: [0; 16],
            host,
            height: 1440,
            fps: 120,
            mbps: 60,
            seconds: 15,
            outcome: "complete".into(),
            observed: 2 * stages.len(),
            incident: None,
            events: [0, 3]
                .into_iter()
                .flat_map(|tick| {
                    stages.iter().map(move |&stage| {
                        (
                            stage,
                            tick,
                            if stage == 5 { 12000 } else { 1000 },
                            u32::from(stage == 1 && tick > 0),
                        )
                    })
                })
                .collect(),
        };
        (
            make(true, &[1, 20, 3, 11, 12]),
            make(false, &[13, 19, 5, 6, 7]),
        )
    }
    #[test]
    fn joins_costs_by_tick_and_preserves_scheduled_gaps() {
        let (h, l) = pair();
        let data = join(&h, &l, false).unwrap();
        assert_eq!(&data.schedule[0][..5], "N..R.");
        assert_eq!(data.median_viewer_work_us, Some(15000));
        assert_eq!(data.readbacks_over_budget, 2);
    }
    #[test]
    fn rejects_different_runs_missing_markers_and_out_of_order_ticks() {
        let (h, mut l) = pair();
        l.run[0] = 1;
        assert!(join(&h, &l, false).is_err());
        l.run = h.run;
        l.mbps = 120;
        assert!(join(&h, &l, false).is_err());
        l.mbps = 60;
        l.events[1].1 = 1;
        assert!(join(&h, &l, false).is_err());
        l.events[1].1 = 0;
        l.events[5].1 = 0;
        assert!(join(&h, &l, false).is_err());
        l.events[5].1 = TICKS;
        assert!(join(&h, &l, false).is_err());
        l.events.pop();
        assert!(join(&h, &l, false).is_err());
    }
}

#[derive(Serialize)]
pub struct Inspection {
    fps: u32,
    mbps: u32,
    host: Option<InspectionSide>,
    laptop: Option<InspectionSide>,
    // A shared scheduled source tick, not a comparison of device clocks.
    last_common_sent_received_tick: Option<usize>,
}

#[derive(Serialize)]
struct InspectionSide {
    helper_observations: &'static str,
    outcome: &'static str,
    history: &'static str,
    observed_events: usize,
    retained_events: usize,
    retained_receives_without_retained_paint: Option<usize>,
    last_observed_stage: Option<ObservedStage>,
    stages: Vec<StageCount>,
}

#[derive(Serialize)]
struct ObservedStage {
    name: &'static str,
    tick: usize,
}

#[derive(Serialize)]
struct StageCount {
    name: &'static str,
    retained_count: usize,
    last_observed_tick: Option<usize>,
}

const HOST_STAGES: &[(u8, &str)] = &[
    (1, "capture_poll"),
    (2, "conversion_submission"),
    (20, "encoder_input"),
    (3, "encoder_input_to_output"),
    (4, "scheduled_tick_gap"),
    (11, "send"),
    (12, "send_to_acknowledgement"),
    (16, "full_window_ack_wait"),
    (17, "oldest_pending_at_send"),
    (18, "rejected_desktop_updates"),
];
const LAPTOP_STAGES: &[(u8, &str)] = &[
    (13, "receive"),
    (14, "decoder_handoff"),
    (15, "decoder_reply"),
    (21, "decoder_input"),
    (19, "decoder_input_to_output"),
    (5, "texture_readback"),
    (6, "bgra_conversion"),
    (7, "software_paint"),
    (8, "withheld_picture"),
    (9, "waiting_screen_start"),
    (10, "waiting_screen_end"),
];

fn inspection_report(path: &Path, host: bool) -> Result<Option<Report>> {
    if path == Path::new("-") {
        return Ok(None);
    }
    let r = read(path)?;
    validate_inspection_header(&r, host)?;
    validate_inspection_history(&r)?;
    validate_inspection_events(&r)?;
    Ok(Some(r))
}

fn validate_inspection_header(r: &Report, host: bool) -> Result<()> {
    if r.version != 1
        || r.host != host
        || !r.paired
        || r.height != 1440
        || r.seconds != 15
        || !r.profile_allowed(true)
        || !matches!(
            r.outcome.as_str(),
            "complete" | "failed" | "cancelled" | "timeout" | "viewer" | "cleanup" | "unavailable"
        )
    {
        return Err("unsupported paired 15-second 1440p profile or report role");
    }
    Ok(())
}

fn validate_inspection_history(r: &Report) -> Result<()> {
    if r.events.len() != r.observed.min(32768)
        || r.observed > u32::MAX as usize
        || r.events.iter().any(|e| e.1 >= r.fps as usize * 15)
    {
        return Err("invalid history count or tick outside trial");
    }
    Ok(())
}

// Transport observations are ordered by scheduled tick. A missing row can
// precede the retained prefix but cannot occur within that prefix.
fn require_ticks(before: &Report, before_code: u8, after: &Report, after_code: u8) -> Result<()> {
    let prior = before.ticks(before_code)?;
    let later = after
        .events
        .iter()
        .filter(|e| e.0 == after_code)
        .map(|e| e.1);
    if later.into_iter().any(|tick| {
        prior.binary_search(&tick).is_err()
            && (before.events.len() == before.observed
                || prior.first().is_some_and(|first| tick >= *first))
    }) {
        return Err("stage has no prerequisite tick");
    }
    Ok(())
}

fn validate_inspection_events(r: &Report) -> Result<()> {
    for &event in &r.events {
        if !(if r.host {
            valid_host_native(event) || valid_host_transport(event)
        } else {
            valid_laptop(event)
        }) {
            return Err("invalid event for report role");
        }
    }
    let codes: &[u8] = if r.host {
        &[1, 20, 3, 11, 12]
    } else {
        &[13, 19, 5, 6, 7, 8]
    };
    for &code in codes {
        r.ticks(code)?;
    }
    if r.host {
        validate_inspection_host(r)?;
    } else {
        validate_inspection_laptop(r)?;
    }

    Ok(())
}

fn validate_inspection_host(r: &Report) -> Result<()> {
    // Native helper records can be omitted independently of transport rows.
    // Their absence does not establish an impossible send or encoder stage.
    require_ticks(r, 11, r, 12)?;
    validate_inspection_window(r)
}

fn validate_inspection_laptop(r: &Report) -> Result<()> {
    for code in [5, 6, 7, 8, 14, 15, 19, 21] {
        require_ticks(r, 13, r, code)?;
    }
    let paints = r.ticks(7)?;
    if r.ticks(8)?
        .iter()
        .any(|tick| paints.binary_search(tick).is_ok())
    {
        return Err("picture is both painted and withheld");
    }
    Ok(())
}

// At an evicted boundary the transport window can contain unknown pictures.
// Once observed, their identities and all subsequent transitions remain strict.
fn validate_inspection_window(r: &Report) -> Result<()> {
    let limit = if r.fps == 60 { 1 } else { 2 };
    let mut window: VecDeque<Option<usize>> = VecDeque::new();
    let mut initialized = r.events.len() == r.observed;
    for &(code, tick, _, depth) in &r.events {
        if !matches!(code, 11 | 12 | 16 | 17) {
            continue;
        }
        if !initialized {
            let initial = match code {
                11 => depth as usize - 1,
                12 => depth as usize + 1,
                _ => depth as usize,
            };
            if initial > limit {
                return Err("inconsistent send window");
            }
            window.extend(std::iter::repeat_n(None, initial));
            initialized = true;
        }
        observe_inspection_window(&mut window, code, tick, depth, limit)?;
    }
    Ok(())
}

fn observe_inspection_window(
    window: &mut VecDeque<Option<usize>>,
    code: u8,
    tick: usize,
    depth: u32,
    limit: usize,
) -> Result<()> {
    match code {
        11 => {
            if window.len() >= limit || window.len() + 1 != depth as usize {
                return Err("inconsistent send window");
            }
            window.push_back(Some(tick));
        }
        12 => {
            let front = window
                .pop_front()
                .ok_or("inconsistent acknowledgement window")?;
            if front.is_some_and(|old| old != tick) || window.len() != depth as usize {
                return Err("inconsistent acknowledgement window");
            }
        }
        16 | 17 => inspect_oldest(window, tick, depth)?,
        _ => unreachable!(),
    }
    Ok(())
}

fn inspect_oldest(window: &mut VecDeque<Option<usize>>, tick: usize, depth: u32) -> Result<()> {
    let front = window
        .front_mut()
        .ok_or("inconsistent oldest pending picture")?;
    if front.is_some_and(|old| old != tick) {
        return Err("inconsistent oldest pending picture");
    }
    *front = Some(tick);
    if window.len() != depth as usize {
        return Err("inconsistent oldest pending picture");
    }
    Ok(())
}

fn inspection_side(r: &Report) -> InspectionSide {
    let definitions = if r.host { HOST_STAGES } else { LAPTOP_STAGES };
    let stages = definitions
        .iter()
        .map(|&(code, name)| {
            let mut rows = r.events.iter().filter(|e| e.0 == code);
            let mut count = 0;
            let mut last = None;
            for row in rows.by_ref() {
                count += 1;
                last = Some(row.1);
            }
            StageCount {
                name,
                retained_count: count,
                last_observed_tick: last,
            }
        })
        .collect();
    let last_observed_stage = r.events.last().and_then(|row| {
        definitions
            .iter()
            .find(|&&(code, _)| code == row.0)
            .map(|&(_, name)| ObservedStage { name, tick: row.1 })
    });
    let received_without_paint = if r.host {
        None
    } else {
        let paints: Vec<_> = r.events.iter().filter(|e| e.0 == 7).map(|e| e.1).collect();
        Some(
            r.events
                .iter()
                .filter(|e| e.0 == 13 && paints.binary_search(&e.1).is_err())
                .count(),
        )
    };
    InspectionSide {
        helper_observations: "may_be_omitted",
        outcome: match r.outcome.as_str() {
            "complete" => "complete",
            "failed" => "failed",
            "cancelled" => "cancelled",
            "timeout" | "viewer" | "cleanup" | "unavailable" => "other_interruption",
            _ => unreachable!(),
        },
        retained_receives_without_retained_paint: received_without_paint,
        history: if r.events.len() == r.observed {
            "complete"
        } else {
            "truncated"
        },
        observed_events: r.observed,
        retained_events: r.events.len(),
        last_observed_stage,
        stages,
    }
}

pub fn inspect(host: &Path, laptop: &Path) -> Result<Inspection> {
    let h = inspection_report(host, true)?;
    let l = inspection_report(laptop, false)?;
    let profile = h
        .as_ref()
        .or(l.as_ref())
        .ok_or("at least one report is required")?;
    let mut common = None;
    if let (Some(h), Some(l)) = (&h, &l) {
        if !h.matches_pair(l) {
            return Err("different runs, frame rates or bitrate targets");
        }
        require_ticks(h, 11, l, 13)?;
        require_ticks(l, 13, h, 12)?;
        let sent = h.ticks(11)?;
        common = l
            .ticks(13)?
            .into_iter()
            .rfind(|tick| sent.binary_search(tick).is_ok());
    }
    Ok(Inspection {
        fps: profile.fps,
        mbps: profile.mbps,
        host: h.as_ref().map(inspection_side),
        laptop: l.as_ref().map(inspection_side),
        last_common_sent_received_tick: common,
    })
}
