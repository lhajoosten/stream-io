//! Numeric diagnostics only. A peer can request retained IDs but never paths.
use super::{CountsV1, DesktopReply, History, Role};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::{Read, Write},
    path::PathBuf,
    time::SystemTime,
};
use stream_io_native_session::{
    Result,
    live::{
        DesktopTrace,
        collection::{Id, LIMIT, MAX_BYTES, Pair, Reports, random_id},
    },
};

#[path = "archive.rs"]
mod archive;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Report {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    incident: Option<stream_io_native_session::live::Incident>,
    version: u8,
    run: Id,
    paired: bool,
    host: bool,
    recorded_unix_ms: u64,
    height: u32,
    fps: u32,
    mbps: u32,
    seconds: u32,
    outcome: String,
    detail: Option<String>,
    streaming: Option<bool>,
    counts: Option<CountsV1>,
    observed: u32,
    summary: (u32, u64, u32, u32, u32, u32, u32),
    capture_gap: super::metrics::Stage,
    paint_span_us: Option<u64>,
    maxima: Vec<(u8, u32, u32, u32)>,
    events: Vec<(u8, u32, u32, u32)>,
}

impl Report {
    fn parse(bytes: &[u8], id: Id, host: bool) -> Result<Self> {
        if bytes.len() > MAX_BYTES {
            return Err("oversized diagnostics".into());
        }
        let r: Self = serde_json::from_slice(bytes)?;
        let (valid_status, valid_detail) = r.valid_outcome();
        if !r.matches_identity(id, host)
            || !valid_status
            || !valid_detail
            || (r.outcome == "complete") != r.counts.is_some()
            || !r.valid_settings()
            || r.events.len() != (r.observed as usize).min(32768)
            || r.maxima.len() > 21
            || !r.valid_events(host)
        {
            return Err("invalid diagnostic record".into());
        }
        Ok(r)
    }

    fn matches_identity(&self, id: Id, host: bool) -> bool {
        self.version == 1 && self.run == id && self.host == host
    }

    fn valid_outcome(&self) -> (bool, bool) {
        let r = self;
        let valid_status = matches!(
            r.outcome.as_str(),
            "complete" | "failed" | "timeout" | "cancelled" | "viewer" | "cleanup" | "unavailable"
        );
        let valid_detail = r.detail.as_deref().is_none_or(|d| {
            matches!(
                d,
                "approval"
                    | "setup"
                    | "connection"
                    | "encode"
                    | "transfer"
                    | "decode"
                    | "completion"
                    | "save"
                    | "host_discovery_port_in_use"
                    | "exit_error"
                    | "exit_usage"
                    | "exit_unsupported"
                    | "exit_mismatch"
                    | "exit_other"
                    | "interrupted"
                    | "inactivity"
                    | "total"
                    | "socket"
            )
        });
        (valid_status, valid_detail)
    }

    fn valid_settings(&self) -> bool {
        matches!(
            (self.height, self.fps),
            (1080 | 1440, 60) | (1440 | 1600 | 1800, 120)
        ) && matches!(self.mbps, 8 | 60 | 120 | 240)
            && matches!(self.seconds, 15 | 60 | 300 | 900 | 3600 | 3900)
    }

    fn valid_events(&self, host: bool) -> bool {
        !self
            .events
            .iter()
            .chain(&self.maxima)
            .any(|&(code, tick, _, _)| {
                tick >= self.seconds * self.fps
                    || !(if host {
                        matches!(code, 1..=4 | 11 | 12 | 16..=18 | 20)
                    } else {
                        matches!(code, 5..=10 | 13..=15 | 19 | 21)
                    })
            })
    }

    fn settings(&self) -> (u32, u32, u32, u32) {
        (self.height, self.fps, self.mbps, self.seconds)
    }
}

fn hex(id: Id) -> String {
    id.iter().map(|b| format!("{b:02x}")).collect()
}
fn timestamp() -> Result<u64> {
    Ok(SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)?
        .as_millis()
        .try_into()?)
}

fn parse_record_id(raw: &str, item: &fs::DirEntry) -> Result<Option<Id>> {
    if raw.len() != 32
        || !raw.bytes().all(|b| b.is_ascii_hexdigit())
        || !item.file_type()?.is_file()
    {
        return Ok(None);
    }
    let mut id = [0; 16];
    for (i, b) in id.iter_mut().enumerate() {
        *b = u8::from_str_radix(&raw[2 * i..2 * i + 2], 16)?;
    }
    Ok((hex(id) == raw).then_some(id))
}

struct Store(PathBuf);

impl Store {
    fn extras(&self) -> Result<Vec<Id>> {
        let mut ids = Vec::new();
        for id in self.recent(true)? {
            if !self.path(id, false).try_exists()? {
                ids.push(id);
            }
        }
        Ok(ids)
    }

    fn path(&self, id: Id, host: bool) -> PathBuf {
        let role = if host { "host" } else { "laptop" };
        self.0.join(format!("{}-{role}.json", hex(id)))
    }
    fn read(&self, id: Id, host: bool) -> Result<Option<Report>> {
        let path = self.path(id, host);
        if !path.try_exists()? {
            return Ok(None);
        }
        let meta = path.symlink_metadata()?;
        if !meta.is_file() || meta.len() > MAX_BYTES as u64 {
            return Err("invalid diagnostic file".into());
        }
        let mut bytes = Vec::new();
        fs::File::open(path)?
            .take(MAX_BYTES as u64 + 1)
            .read_to_end(&mut bytes)?;
        Ok(Some(Report::parse(&bytes, id, host)?))
    }
    fn save(&self, r: &Report) -> Result<()> {
        let path = self.path(r.run, r.host);
        let bytes = serde_json::to_vec(r)?;
        Report::parse(&bytes, r.run, r.host)?;
        let tmp = self.0.join(format!("{}.tmp", hex(random_id()?)));
        let mut out = fs::File::create_new(&tmp)?;
        let result = (|| {
            out.write_all(&bytes)?;
            out.sync_all()?;
            drop(out);
            fs::rename(&tmp, path)
        })();
        if result.is_err() {
            let _ = fs::remove_file(tmp);
        }
        Ok(result?)
    }
    fn recent(&self, host: bool) -> Result<Vec<Id>> {
        let suffix = if host { "-host.json" } else { "-laptop.json" };
        let mut ids = Vec::new();
        for entry in fs::read_dir(&self.0)? {
            let item = entry?;
            let name = item.file_name();
            let Some(raw) = name.to_str().and_then(|s| s.strip_suffix(suffix)) else {
                continue;
            };
            if let Some(id) = parse_record_id(raw, &item)? {
                ids.push((item.metadata()?.modified()?, id));
            }
        }
        ids.sort_unstable_by(|a, b| b.cmp(a));
        Ok(ids.into_iter().map(|(_, id)| id).collect())
    }

    fn retain(&self, host: bool) -> Result<()> {
        for id in self.recent(host)?.into_iter().skip(LIMIT) {
            let partner = self.path(id, true);
            if !host && partner.try_exists()? {
                fs::remove_file(partner)?;
            }
            fs::remove_file(self.path(id, host))?;
        }
        Ok(())
    }
}

impl Reports for Store {
    fn offered(&self) -> Result<Vec<Id>> {
        Ok(self.recent(true)?.into_iter().take(LIMIT).collect())
    }
    fn wanted(&self, offered: &[Id]) -> Result<Vec<Id>> {
        let mut pending = Vec::new();
        for &id in offered {
            if !self.path(id, true).try_exists()? {
                pending.push(id);
            }
        }
        // Prioritize matching evidence over host-only records on an unstable link.
        let local = self.recent(false)?;
        pending.sort_by_key(|id| !local.contains(id));
        Ok(pending)
    }
    fn retained(&self, id: Id) -> Result<Vec<u8>> {
        let report = self.read(id, true)?.ok_or("report expired")?;
        Ok(serde_json::to_vec(&report)?)
    }
    fn recovered(&mut self, id: Id, bytes: &[u8]) -> Result<()> {
        if self.path(id, false).try_exists()? {
            return self.accept(id, bytes);
        }
        let report = Report::parse(bytes, id, true)?;
        if self.path(id, true).try_exists()? {
            return Err("duplicate recovery".into());
        }
        self.save(&report)?;
        for old in self.extras()?.into_iter().skip(LIMIT) {
            fs::remove_file(self.path(old, true))?;
        }
        Ok(())
    }
    fn missing(&self) -> Result<Vec<Id>> {
        let mut missing = Vec::new();
        for id in self.recent(false)?.into_iter().take(LIMIT) {
            if !self.path(id, true).try_exists()? && self.read(id, false)?.is_some_and(|r| r.paired)
            {
                missing.push(id);
            }
        }
        Ok(missing)
    }
    fn host_report(&self, id: Id) -> Result<Option<Vec<u8>>> {
        self.read(id, true)?
            .filter(|r| r.paired)
            .map(|r| serde_json::to_vec(&r))
            .transpose()
            .map_err(Into::into)
    }
    fn accept(&mut self, id: Id, bytes: &[u8]) -> Result<()> {
        let r = Report::parse(bytes, id, true)?;
        let viewer = self.read(id, false)?.ok_or("no matching viewer attempt")?;
        if !viewer.paired
            || !r.paired
            || viewer.settings() != r.settings()
            || self.path(id, true).try_exists()?
        {
            return Err("unmatched diagnostic report".into());
        }
        self.save(&r)
    }
}

struct ReportOutcome {
    label: &'static str,
    detail: Option<String>,
    streaming: Option<bool>,
    counts: Option<CountsV1>,
}

fn report_outcome(reply: &DesktopReply) -> Result<ReportOutcome> {
    let mut outcome = ReportOutcome {
        label: "complete",
        detail: None,
        streaming: None,
        counts: None,
    };
    match reply {
        DesktopReply::State(label) => outcome.label = label,
        DesktopReply::Failed(label, stage) => {
            outcome.label = label;
            outcome.detail = Some(stage.to_string());
        }
        DesktopReply::Encode(label, active, detail) => {
            outcome.label = label;
            outcome.detail = Some(detail.to_string());
            outcome.streaming = Some(*active);
        }
        DesktopReply::Complete(counts) => outcome.counts = Some(**counts),
        DesktopReply::Listed(_) => return Err("no attempt".into()),
    }
    Ok(outcome)
}

pub(super) struct Collection<'a> {
    pub role: Role,
    pub settings: (u32, u32, u32, u32),
    pub reply: &'a DesktopReply,
    pub history: &'a History,
    pub trace: &'a DesktopTrace,
}

pub(super) fn collect(
    pair: &Pair,
    collection: Collection<'_>,
    stopped: impl Fn() -> bool + Sync,
) -> Result<&'static str> {
    let Collection {
        role,
        settings,
        reply,
        history,
        trace,
    } = collection;
    let id = pair.attempt(trace)?;
    let (height, fps, mbps, seconds) = settings;
    let ReportOutcome {
        label: outcome,
        detail,
        streaming,
        counts,
    } = report_outcome(reply)?;
    let run = match id {
        Some(id) => id,
        None => random_id()?,
    };
    let host = role == Role::Host;
    let mut store = Store(pair.directories()?.0);
    store.save(&Report {
        incident: trace.incident(),
        version: 1,
        run,
        paired: id.is_some(),
        host,
        recorded_unix_ms: timestamp()?,
        height,
        fps,
        mbps,
        seconds,
        outcome: outcome.to_owned(),
        detail,
        streaming,
        counts,
        observed: history.observed,
        summary: history.summary,
        capture_gap: history.capture_gap,
        paint_span_us: history.paint_span_us,
        maxima: history.maxima.clone(),
        events: trace.events().collect(),
    })?;
    store.retain(host)?;
    sync_collection(
        pair,
        &mut store,
        SyncAttempt {
            id,
            run,
            host,
            outcome,
        },
        stopped,
    )
}

struct SyncAttempt<'a> {
    id: Option<Id>,
    run: Id,
    host: bool,
    outcome: &'a str,
}

fn sync_collection(
    pair: &Pair,
    store: &mut Store,
    attempt: SyncAttempt<'_>,
    stopped: impl Fn() -> bool + Sync,
) -> Result<&'static str> {
    let SyncAttempt {
        id,
        run,
        host,
        outcome,
    } = attempt;
    if id.is_none() {
        return Ok("local");
    }
    if stopped() || outcome == "cleanup" {
        return Ok("pending");
    }
    // Each attempt authenticates afresh. A partially received file never
    // becomes visible and the next request excludes already saved reports.
    let mut result = pair.sync(store, &stopped);
    if result.is_err() && !stopped() {
        result = pair.sync(store, &stopped);
    }
    if let Err(error) = result {
        return Ok(sync_error(error.as_ref()));
    }
    if !host && !store.path(run, true).try_exists()? {
        return Ok("pending");
    }
    Ok(if host { "saved" } else { "paired" })
}

fn sync_error(error: &(dyn std::error::Error + 'static)) -> &'static str {
    use std::io::ErrorKind;
    match error.downcast_ref::<std::io::Error>().map(|e| e.kind()) {
        Some(ErrorKind::TimedOut | ErrorKind::WouldBlock) => "sync_timeout",
        Some(
            ErrorKind::ConnectionReset
            | ErrorKind::ConnectionAborted
            | ErrorKind::BrokenPipe
            | ErrorKind::UnexpectedEof,
        ) => "sync_lost",
        Some(ErrorKind::PermissionDenied) => "sync_denied",
        _ => "sync_failed",
    }
}

pub(super) fn recover(role: Role, stop: impl Fn() -> bool + Sync) -> &'static str {
    let Ok(pair) = Pair::installed(role) else {
        return "sync_unavailable";
    };
    let Ok((cache, _)) = pair.directories() else {
        return "sync_unavailable";
    };
    let mut store = Store(cache);
    if let Err(error) = pair.recover(&mut store, &stop) {
        return if stop() {
            "cancelled"
        } else {
            sync_error(error.as_ref())
        };
    }
    if role == Role::Laptop {
        match store.missing() {
            Ok(ids) if !ids.is_empty() => return "sync_partial",
            Err(_) => return "sync_unavailable",
            _ => (),
        }
    }
    "synced"
}

pub(crate) type Export = (usize, usize, u64, usize);
pub(crate) fn export(role: Role) -> Result<Export> {
    static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _guard = LOCK.try_lock().map_err(|_| "export busy")?;
    let (cache, exports) = Pair::installed(role)?.directories()?;
    archive::export(&Store(cache), &exports)
}

#[cfg(test)]
#[path = "reports_tests.rs"]
mod tests;
