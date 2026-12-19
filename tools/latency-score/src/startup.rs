use std::collections::BTreeSet;
use std::path::Path;

use serde_json::{Value, json};

use crate::input::{self, Result, array, fields, optional_uint, uint};

const LIMIT: u64 = 2_000_000_000;
const MARKERS: [&str; 10] = [
    "connect",
    "discovery",
    "tcp",
    "authentication",
    "approval_start",
    "approval_end",
    "helper",
    "decode",
    "display",
    "end",
];

fn boolean(value: &Value) -> Result<Option<bool>> {
    if value.is_null() {
        Ok(None)
    } else {
        value
            .as_bool()
            .map(Some)
            .ok_or_else(|| "invalid boolean".into())
    }
}

fn duration(a: Option<u64>, b: Option<u64>) -> Option<u64> {
    b?.checked_sub(a?)
}

fn parse_markers(value: &Value, approval: &str, outcome: &str) -> Result<[Option<u64>; 10]> {
    fields(&value["markers"], &MARKERS, "markers")?;
    let mut markers = [None; 10];
    let mut previous = None;
    for (index, name) in MARKERS.iter().enumerate() {
        let timestamp = optional_uint(&value["markers"][name], name)?;
        if let (Some(a), Some(b)) = (previous, timestamp)
            && b < a
        {
            return Err("out of order markers".into());
        }
        if timestamp.is_some() {
            previous = timestamp;
        }
        markers[index] = timestamp;
    }
    validate_marker_relationships(&markers, approval, outcome)?;
    Ok(markers)
}

fn validate_marker_relationships(
    markers: &[Option<u64>; 10],
    approval: &str,
    outcome: &str,
) -> Result<()> {
    if approval == "not_required" && (markers[4].is_some() || markers[5].is_some()) {
        return Err("unexpected approval markers".into());
    }
    if outcome != "success" && markers[8].is_some() {
        return Err("display on unsuccessful attempt".into());
    }
    if outcome == "success"
        && markers[8].is_some()
        && markers[9].is_some()
        && markers[8] != markers[9]
    {
        return Err("success end differs from display".into());
    }
    Ok(())
}

fn find_gaps(
    markers: &[Option<u64>; 10],
    approval: &str,
    states: [Option<bool>; 3],
    counts: [Option<u64>; 2],
) -> BTreeSet<&'static str> {
    let mut gaps = BTreeSet::new();
    for index in [0, 1, 2, 3, 6, 7, 8, 9] {
        if markers[index].is_none() {
            gaps.insert(MARKERS[index]);
        }
    }
    if approval == "unknown"
        || (approval == "required" && (markers[4].is_none() || markers[5].is_none()))
    {
        gaps.insert("approval");
    }
    for (name, state) in [
        ("single_clock", states[0]),
        ("saved_pair", states[1]),
        ("display_qualified", states[2]),
    ] {
        if state != Some(true) {
            gaps.insert(name);
        }
    }
    if counts[0].is_none() {
        gaps.insert("unexpected_retries");
    }
    if counts[1].is_none() {
        gaps.insert("unexpected_timeouts");
    }
    gaps
}

fn stages(
    markers: &[Option<u64>; 10],
    approval: &str,
    clock: Option<bool>,
    human: Option<u64>,
    qualified: Option<bool>,
) -> Value {
    if clock == Some(true) {
        json!({
            "discovery_ns": duration(markers[0], markers[1]),
            "tcp_ns": duration(markers[1], markers[2]),
            "authentication_ns": duration(markers[2], markers[3]),
            "approval_preparation_ns": if approval == "required" { duration(markers[3], markers[4]) } else if approval == "not_required" { Some(0) } else { None },
            "approval_ns": human,
            "helper_ns": duration(if approval == "required" { markers[5] } else if approval == "not_required" { markers[3] } else { None }, markers[6]),
            "decode_ns": duration(markers[6], markers[7]),
            "first_qualified_display_ns": if qualified == Some(true) { duration(markers[7], markers[8]) } else { None },
        })
    } else {
        Value::Null
    }
}

fn choice<'a>(value: &'a Value, name: &str, allowed: &[&str]) -> Result<&'a str> {
    value[name]
        .as_str()
        .filter(|v| allowed.contains(v))
        .ok_or_else(|| "invalid choice".into())
}

fn unique_id(value: &Value, ids: &mut BTreeSet<u64>) -> Result<()> {
    if !ids.insert(uint(&value["id"], "id")?) {
        return Err("duplicate attempt".into());
    }
    Ok(())
}

fn attempt(value: &Value, ids: &mut BTreeSet<u64>) -> Result<Value> {
    fields(
        value,
        &[
            "id",
            "group",
            "outcome",
            "approval",
            "markers",
            "unexpected_retries",
            "unexpected_timeouts",
            "single_clock",
            "saved_pair",
            "display_qualified",
        ],
        "attempt",
    )?;
    unique_id(value, ids)?;
    choice(value, "group", &["cold", "warm"])?;
    let outcome = choice(
        value,
        "outcome",
        &["success", "denied", "timeout", "incomplete"],
    )?;
    let approval = choice(value, "approval", &["required", "not_required", "unknown"])?;
    let retries = optional_uint(&value["unexpected_retries"], "retries")?;
    let timeouts = optional_uint(&value["unexpected_timeouts"], "timeouts")?;
    let clock = boolean(&value["single_clock"])?;
    let saved = boolean(&value["saved_pair"])?;
    let qualified = boolean(&value["display_qualified"])?;
    let markers = parse_markers(value, approval, outcome)?;
    let gaps = find_gaps(
        &markers,
        approval,
        [clock, saved, qualified],
        [retries, timeouts],
    );
    Ok(render_attempt(value, &markers, &gaps))
}

fn render_attempt(value: &Value, markers: &[Option<u64>; 10], gaps: &BTreeSet<&str>) -> Value {
    let approval = value["approval"].as_str().expect("validated approval");
    let outcome = value["outcome"].as_str().expect("validated outcome");
    let clock = value["single_clock"].as_bool();
    let wall = duration(markers[0], markers[9]);
    let human = match approval {
        "not_required" => Some(0),
        "required" => duration(markers[4], markers[5]),
        _ => None,
    };
    let adjusted = wall
        .zip(human)
        .and_then(|(wall, human)| wall.checked_sub(human));
    let stages = stages(
        markers,
        approval,
        clock,
        human,
        value["display_qualified"].as_bool(),
    );
    let eligible = outcome == "success" && gaps.is_empty();
    json!({"id": value["id"], "group": value["group"], "outcome": outcome, "approval": approval,
        "markers": value["markers"], "unexpected_retries": value["unexpected_retries"], "unexpected_timeouts": value["unexpected_timeouts"],
        "single_clock": clock, "saved_pair": value["saved_pair"], "display_qualified": value["display_qualified"],
        "wall_ns": if clock == Some(true) { wall } else { None },
        "human_approval_ns": if clock == Some(true) { human } else { None },
        "adjusted_ns": if eligible { adjusted } else { None }, "stages": stages, "gaps": gaps})
}

fn group(attempts: &[Value]) -> Value {
    let mut times: Vec<u64> = attempts
        .iter()
        .filter_map(|a| a["adjusted_ns"].as_u64())
        .collect();
    times.sort_unstable();
    let p95 = if times.is_empty() {
        None
    } else {
        Some(times[(times.len() * 95).div_ceil(100) - 1])
    };
    json!({"attempts": attempts.len(), "scored": times.len(), "p95_ns": p95})
}

fn verdict(attempts: &[Value], cold: &[Value], warm: &[Value]) -> &'static str {
    let failed = attempts.iter().any(|a| {
        a["outcome"] == "denied"
            || a["outcome"] == "timeout"
            || a["unexpected_retries"].as_u64().unwrap_or(0) > 0
            || a["unexpected_timeouts"].as_u64().unwrap_or(0) > 0
    });
    // A percentile verdict needs the minimum sample and both groups. Missing
    // times could be fast, so use the optimistic completion for failure.
    let slow = attempts
        .iter()
        .filter(|a| a["adjusted_ns"].as_u64().is_some_and(|time| time > LIMIT))
        .count();
    let sufficient = attempts.len() >= 20 && !cold.is_empty() && !warm.is_empty();
    let slow_fails = sufficient && slow > attempts.len() - (attempts.len() * 95).div_ceil(100);
    let complete = sufficient && attempts.iter().all(|a| a["adjusted_ns"].is_u64());
    if failed || slow_fails {
        "fail"
    } else if complete {
        "pass"
    } else {
        "unverified"
    }
}

pub fn run(path: &Path, bitrate: u16) -> Result<Value> {
    let raw = input::read_bounded(path, 1_048_576, false).map_err(|error| error.to_string())?;
    input::check_size(&raw, 1_048_576, 30_000, 10_000)?;
    let data = input::parse(&raw)?;
    fields(&data, &["bitrate_mbps", "scope", "attempts"], "input")?;
    if uint(&data["bitrate_mbps"], "bitrate")? != u64::from(bitrate) {
        return Err("profile mismatch".into());
    }
    let scope = data["scope"]
        .as_str()
        .filter(|s| matches!(*s, "simulated" | "windows_lan"))
        .ok_or("invalid scope")?;
    let rows = array(&data["attempts"])?;
    if rows.len() > 1000 {
        return Err("too many attempts".into());
    }
    let mut ids = BTreeSet::new();
    let attempts: Vec<Value> = rows
        .iter()
        .map(|row| attempt(row, &mut ids))
        .collect::<Result<_>>()?;
    let cold: Vec<_> = attempts
        .iter()
        .filter(|a| a["group"] == "cold")
        .cloned()
        .collect();
    let warm: Vec<_> = attempts
        .iter()
        .filter(|a| a["group"] == "warm")
        .cloned()
        .collect();
    let combined = group(&attempts);
    let result = verdict(&attempts, &cold, &warm);
    Ok(
        json!({"scope": scope, "bitrate_mbps": bitrate, "limit_ns": LIMIT, "conditional_result": result,
        "hardware_acceptance": "unverified", "cold": group(&cold), "warm": group(&warm), "combined": combined, "attempts": attempts}),
    )
}
