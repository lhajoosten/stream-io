use std::collections::HashMap;

use serde_json::{Value, json};

use crate::delivery::Window;
use crate::input::{self, Result, SECOND, array, fields, uint, uint_row};
use crate::score::{Cohort, Frame};
use crate::{delivery, delivery_1440, score_1440};

#[derive(Clone)]
struct Segment {
    start: u64,
    end: u64,
    motion: bool,
}

fn segments(data: &Value, seconds: u64) -> Result<Vec<Segment>> {
    fields(data, &["approved", "windows"], "segments")?;
    if !data["approved"].is_boolean() {
        return Err("invalid segment approval".into());
    }
    let mut result = Vec::new();
    let mut end = 0;
    let mut motion = false;
    for value in array(&data["windows"])? {
        let segment = parse_segment(value, end, seconds)?;
        let start = segment.start;
        let next = segment.end;
        let kind = segment.motion;
        if start > end {
            result.push(Segment {
                start: end,
                end: start,
                motion: false,
            });
        }
        result.push(Segment {
            start,
            end: next,
            motion: kind,
        });
        end = next;
        motion |= kind;
    }
    if !motion {
        return Err("no motion segments".into());
    }
    if end < seconds {
        result.push(Segment {
            start: end,
            end: seconds,
            motion: false,
        });
    }
    Ok(result)
}

fn parse_segment(value: &Value, previous: u64, seconds: u64) -> Result<Segment> {
    fields(value, &["start_s", "end_s", "kind"], "segment")?;
    let start = uint(&value["start_s"], "start_s")?;
    let end = uint(&value["end_s"], "end_s")?;
    let motion = match value["kind"].as_str() {
        Some("motion") => true,
        Some("static") => false,
        _ => return Err("invalid segment kind".into()),
    };
    if start < previous || start >= end || end > seconds {
        return Err("invalid or overlapping segment".into());
    }
    Ok(Segment { start, end, motion })
}

pub(crate) fn validate(data: &Value) -> Result<()> {
    segments(data, 3600).map(|_| ())
}

pub(crate) fn report(
    data: &Value,
    declaration: &Value,
    window: &Window<'_>,
    cohort: &Cohort<'_>,
    rate: u16,
) -> Result<Value> {
    fields(
        data,
        &["profile", "delivery", "schedule", "motion", "segments"],
        "1440p120 delivery",
    )?;
    let groups = segments(declaration, window.seconds)?;
    let profile = delivery_1440::profile(&data["profile"], rate)?;
    let motion = delivery_1440::motion(&data["motion"])?;
    let (continuity, complete) = delivery::evidence_status(window);
    // Validate every credit and duplicate globally before attributing it to a segment.
    let slots = delivery_1440::slot_counts(&data["schedule"], window)?;
    let mut evidence = group_evidence(window, cohort, &groups);
    flag_boundaries(window, &groups, &mut evidence);
    check_credits(data, window, &groups, &mut evidence)?;
    let ready = eligible(declaration, &data["motion"], window, profile, complete);
    let scoring = Scoring {
        window,
        cohort,
        rate,
        ready,
        slots: slots.is_some(),
    };
    let reports: Vec<_> = groups
        .iter()
        .enumerate()
        .map(|(index, group)| report_group(index, group, &mut evidence, &scoring))
        .collect();
    Ok(
        json!({"profile_disposition":profile, "continuity":continuity, "motion_continuity":if motion == "fail" {"fail"} else if data["motion"]["unplanned_interruptions"] == 0 {"pass"} else {"unverified"}, "windows":reports}),
    )
}

fn eligible(
    declaration: &Value,
    motion: &Value,
    window: &Window<'_>,
    profile: &str,
    complete: bool,
) -> bool {
    declaration["approved"] == true
        && profile == "pass"
        && motion["unplanned_interruptions"] == 0
        && complete
        && window.bounds.is_some()
        && window
            .rows
            .iter()
            .all(|row| row.outcome != input::Outcome::Censored)
}

struct Grouped<'a> {
    by_second: Vec<usize>,
    frames: Vec<Vec<&'a Frame>>,
    times: Vec<Vec<u64>>,
    ambiguous: Vec<bool>,
    missed: Vec<usize>,
}

fn group_evidence<'a>(
    window: &Window<'_>,
    cohort: &'a Cohort<'_>,
    groups: &[Segment],
) -> Grouped<'a> {
    let mut grouped = Grouped {
        by_second: vec![0; window.seconds as usize],
        frames: vec![Vec::new(); groups.len()],
        times: vec![Vec::new(); groups.len()],
        ambiguous: vec![false; groups.len()],
        missed: vec![0; groups.len()],
    };
    for (index, group) in groups.iter().enumerate() {
        grouped.by_second[group.start as usize..group.end as usize].fill(index);
    }
    let frame_map: HashMap<_, _> = cohort
        .frames
        .iter()
        .map(|frame| (frame.identity, frame))
        .collect();
    for row in &window.rows {
        let index = grouped.by_second[row.second as usize];
        if let Some(frame) = frame_map.get(&row.identity) {
            grouped.frames[index].push(frame);
        }
        if let (Some(time), Some([lo, hi])) = (row.display, window.bounds) {
            let group = &groups[index];
            let (start, end) = (group.start * SECOND, group.end * SECOND);
            if (lo + start..hi + start).contains(&time) || (lo + end..hi + end).contains(&time) {
                grouped.ambiguous[index] = true;
            } else if time >= hi + start && time < lo + end {
                grouped.times[index].push(time);
            }
        }
    }
    grouped
}

// A boundary can change membership for displays originating in either cohort.
fn flag_boundaries(window: &Window<'_>, groups: &[Segment], grouped: &mut Grouped<'_>) {
    let Some([lo, hi]) = window.bounds else {
        return;
    };
    let mut times: Vec<_> = window
        .rows
        .iter()
        .filter_map(|row| row.display)
        .chain(window.other.iter().map(|(_, time)| *time))
        .collect();
    times.sort_unstable();
    for (index, group) in groups.iter().enumerate() {
        for boundary in [group.start, group.end] {
            let left = lo + boundary * SECOND;
            let right = hi + boundary * SECOND;
            let first = times.partition_point(|time| *time < left);
            if first < times.len() && times[first] < right {
                grouped.ambiguous[index] = true;
            }
        }
    }
}

fn check_credits(
    data: &Value,
    window: &Window<'_>,
    groups: &[Segment],
    grouped: &mut Grouped<'_>,
) -> Result<()> {
    if data["schedule"]["slots"].is_null() {
        return Ok(());
    }
    let captures: HashMap<_, _> = window.rows.iter().map(|row| (row.identity, row)).collect();
    for (i, slot) in array(&data["schedule"]["slots"])?.iter().enumerate() {
        let index = grouped.by_second[i / 120];
        if slot.is_null() {
            grouped.missed[index] += 1;
            continue;
        }
        let [epoch, id] = uint_row(slot)?;
        let row = captures
            .get(&(epoch, id))
            .ok_or("unjoined segment credit")?;
        if grouped.by_second[row.second as usize] != index {
            return Err("credit crosses segment boundary".into());
        }
        if let (Some(time), Some(bounds)) = (row.display, window.bounds) {
            grouped.ambiguous[index] |= check_credit_time(time, bounds, &groups[index])?;
        }
    }
    Ok(())
}

fn check_credit_time(time: u64, [lo, hi]: [u64; 2], group: &Segment) -> Result<bool> {
    let (start, end) = (group.start * SECOND, group.end * SECOND);
    if time < lo + start || time >= hi + end {
        return Err("credit outside segment".into());
    }
    Ok(time < hi + start || time >= lo + end)
}

struct Scoring<'a> {
    window: &'a Window<'a>,
    cohort: &'a Cohort<'a>,
    rate: u16,
    ready: bool,
    slots: bool,
}

fn report_group(
    index: usize,
    group: &Segment,
    evidence: &mut Grouped<'_>,
    scoring: &Scoring<'_>,
) -> Value {
    evidence.times[index].sort_unstable();
    let timing = if scoring.ready && !evidence.ambiguous[index] && group.motion {
        let [lo, hi] = scoring.window.bounds.expect("ready bounds");
        Some(delivery_1440::timing_times(
            &evidence.times[index],
            [lo + group.start * SECOND, hi + group.start * SECOND],
            group.end - group.start,
        ))
    } else {
        None
    };
    let latency = group.motion.then(|| {
        score_1440::report_frames(scoring.cohort, &evidence.frames[index], scoring.rate, true)
    });
    let opportunities = if timing.is_some() && scoring.slots {
        let total = ((group.end - group.start) * 120) as usize;
        let missed = evidence.missed[index];
        Some(
            json!({"missed":missed, "scheduled":total, "disposition": if missed * 1000 <= total { "pass" } else { "fail" }}),
        )
    } else {
        None
    };
    json!({"start_s":group.start, "end_s":group.end, "kind":if group.motion {"motion"} else {"static"}, "timing":timing, "latency":latency, "scheduled_opportunities":opportunities, "membership_ambiguous":evidence.ambiguous[index]})
}
