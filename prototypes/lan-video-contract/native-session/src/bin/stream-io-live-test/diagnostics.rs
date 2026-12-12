//! Numeric diagnostics after a completed generated-scene trial. One verified
//! frame per emitted tick, at most 900. Keep raw rows for independent checks.
use std::io::{self, Write};
use stream_io_native_session::{Role, live::Report};

const SOURCE_TICKS: usize = 900;
const STALL_US: u64 = 100_000;
const TOLERANCE_US: u64 = 8_000;

fn metric(value: Option<impl ToString>) -> String {
    value.map_or_else(|| "-".into(), |n| n.to_string())
}

// Nearest rank ceil(0.95 n) = n - floor(n / 20).
fn p95_index(n: usize) -> Option<usize> {
    (n - n / 20).checked_sub(1)
}

fn p95(values: impl Iterator<Item = u64>) -> Option<u64> {
    let mut sorted: Vec<_> = values.collect();
    sorted.sort_unstable();
    sorted.get(p95_index(sorted.len())?).copied()
}

struct Window {
    start: u64,
    end: u64,
}

fn ticks_us(ticks: u64, hz: u64) -> Option<u64> {
    let us = (u128::from(ticks) * 1_000_000).checked_div(u128::from(hz))?;
    us.try_into().ok()
}

fn window(role: Role, report: &Report, paints: &[u64]) -> Result<Window, &'static str> {
    if cfg!(feature = "loopback-fixture") {
        return Err("loopback_fixture");
    }
    if role == Role::Host {
        return Err("host_only");
    }
    if report.frames.iter().any(|f| f.decoded_us.is_none()) {
        return Err("missing_receipts");
    }
    if paints.is_empty() {
        return Err("no_paints");
    }

    // Only the completed laptop path joins the codec markers to the
    // authenticated probes. Its PRE reply precedes encoder launch and its
    // END reply follows decoder drain. Both edges share the paint clock.
    let timing = &report.timing;
    let [pre, pictures @ .., end, _post] = timing.probes.as_slice() else {
        return Err("missing_probes");
    };
    if pictures.len() != report.frames.len() {
        return Err("missing_probes");
    }
    if timing.host_hz == 0
        || timing.laptop_hz == 0
        || timing.probes.iter().any(|p| p.h4 < p.h1 || p.c3 < p.c2)
        || timing
            .probes
            .windows(2)
            .any(|p| p[1].h1 < p[0].h4 || p[1].c2 < p[0].c3)
    {
        return Err("invalid_clock");
    }
    let start = ticks_us(pre.c3, timing.laptop_hz).ok_or("invalid_clock")?;
    let end = ticks_us(end.c3, timing.laptop_hz).ok_or("invalid_clock")?;
    if start >= end || !paints.is_sorted() || paints[0] < start || paints[paints.len() - 1] > end {
        return Err("invalid_window");
    }
    Ok(Window { start, end })
}

// Keep each subtraction in one clock domain. The frame exchange includes
// the payload, decoder pipe write and acknowledgment, never just LAN RTT.
fn stages(out: &mut impl Write, report: &Report) -> io::Result<()> {
    let t = &report.timing;
    let pictures = || report.frames.iter().zip(&t.probes[1..]);
    let mut stage = |label: &str, samples: Vec<u64>| {
        let n = samples.len();
        writeln!(
            out,
            "stage={label} samples={n} p95_us={}",
            metric(p95(samples.into_iter()))
        )
    };
    stage(
        "source_to_encoded",
        pictures()
            .filter_map(|(f, _)| f.encoded_us.checked_sub(f.source_us))
            .collect(),
    )?;
    stage(
        "picture_exchange",
        pictures()
            .filter_map(|(_, p)| ticks_us(p.h4.checked_sub(p.h1)?, t.host_hz))
            .collect(),
    )?;
    stage(
        "received_to_decoded",
        pictures()
            .filter_map(|(f, p)| f.decoded_us?.checked_sub(ticks_us(p.c2, t.laptop_hz)?))
            .collect(),
    )?;
    stage(
        "decoded_to_paint",
        pictures()
            .filter_map(|(f, _)| f.paint_us?.checked_sub(f.decoded_us?))
            .collect(),
    )
}

fn cadence(out: &mut impl Write, window: Window, paints: &[u64], gaps: &[u64]) -> io::Result<()> {
    let duration = window.end - window.start;
    let head = paints[0] - window.start;
    let tail = window.end - paints[paints.len() - 1];
    let longest = gaps.iter().copied().max().unwrap_or(0).max(head).max(tail);
    let stalls = gaps
        .iter()
        .copied()
        .chain([head, tail])
        .filter(|&gap| gap > STALL_US)
        .count();
    // Compare with 1/60 s exactly, without rounding each nominal period.
    let outliers = gaps
        .iter()
        .filter(|&&gap| (u128::from(gap) * 60).abs_diff(1_000_000) > u128::from(TOLERANCE_US) * 60)
        .count();
    let rate = paints.len() as u128 * 1_000_000_000 / u128::from(duration);
    writeln!(
        out,
        "paint_window_us={duration} software_paints_per_s={}.{:03} paint_intervals={} paint_gap_p95_us={} cadence_outliers={outliers} cadence_tolerance_us={TOLERANCE_US}",
        rate / 1000,
        rate % 1000,
        gaps.len(),
        metric(p95(gaps.iter().copied()))
    )?;
    writeln!(
        out,
        "head_gap_us={head} tail_gap_us={tail} longest_gap_with_edges_us={longest} software_stalls={stalls} stall_over_us={STALL_US}"
    )?;

    // Sparse bins keep output bounded even on a discontinuous clock.
    // Include a paint exactly at END in the final, possibly partial, bin.
    let second = |stamp: u64| (stamp - window.start).min(duration - 1) / 1_000_000;
    for bin in paints.chunk_by(|&a, &b| second(a) == second(b)) {
        writeln!(
            out,
            "paint_second={} software_paints={}",
            second(bin[0]),
            bin.len()
        )?;
    }
    Ok(())
}

type Bounds = (u64, u64);

fn latency(out: &mut impl Write, bounds: &[Option<Bounds>], paints: usize) -> io::Result<()> {
    let matched = bounds.iter().flatten().copied();
    let samples = matched.clone().count();
    writeln!(
        out,
        "source_to_software_paint=diagnostic emitted={} matched={samples} unbracketed_paints={} unknown={} widest_bracket_us={}",
        bounds.len(),
        paints - samples,
        bounds.len() - samples,
        metric(matched.clone().map(|(lower, upper)| upper - lower).max())
    )?;
    if samples == 0 {
        return writeln!(out, "software_p95=unavailable reason=no_brackets");
    }
    writeln!(
        out,
        "matched_p95_lower_us={} matched_p95_mid_us={} matched_p95_upper_us={}",
        metric(p95(matched.clone().map(|b| b.0))),
        metric(p95(matched.clone().map(|b| b.0.midpoint(b.1)))),
        metric(p95(matched.clone().map(|b| b.1)))
    )?;

    // Give each omitted picture [0, +infinity]. Rank endpoints
    // independently. Unknown uppers follow every finite endpoint.
    let lower = p95(bounds.iter().map(|b| b.map_or(0, |b| b.0)));
    let mut finite: Vec<_> = matched.map(|b| b.1).collect();
    finite.sort_unstable();
    let upper = p95_index(bounds.len()).and_then(|i| finite.get(i));
    writeln!(
        out,
        "emitted_p95_lower_us={} emitted_p95_upper_us={}",
        metric(lower),
        upper.map_or_else(|| "unbounded".into(), u64::to_string)
    )
}

pub(super) fn write_report(out: &mut impl Write, role: Role, report: &Report) -> io::Result<()> {
    let timing = &report.timing;
    writeln!(
        out,
        "host_hz={} laptop_hz={}",
        timing.host_hz, timing.laptop_hz
    )?;
    for (n, p) in timing.probes.iter().enumerate() {
        writeln!(out, "probe {n} {} {} {} {}", p.h1, p.c2, p.c3, p.h4)?;
    }
    let paints: Vec<_> = report.frames.iter().filter_map(|f| f.paint_us).collect();
    let window = window(role, report, &paints);
    let mut bounds = Vec::with_capacity(report.frames.len());
    let mut payload = 0u64;
    for (i, f) in report.frames.iter().enumerate() {
        let interval = window
            .as_ref()
            .ok()
            .and_then(|_| report.source_to_paint_us(f));
        bounds.push(interval);
        payload += u64::from(f.bytes);
        writeln!(
            out,
            "frame {} {} {} {} {} {} {} {} {}",
            i + 1,
            f.tick,
            f.bytes,
            f.source_us,
            f.encoded_us,
            metric(f.decoded_us),
            metric(f.paint_us),
            metric(interval.map(|x| x.0)),
            metric(interval.map(|x| x.1))
        )?;
    }
    let decoded = report
        .frames
        .iter()
        .filter(|f| f.decoded_us.is_some())
        .count();
    let withheld = report
        .frames
        .iter()
        .filter(|f| f.decoded_us.is_some() && f.paint_us.is_none())
        .count();
    let laptop = role == Role::Laptop;
    let endpoint = if laptop { "laptop" } else { "host" };
    let missing = SOURCE_TICKS - report.frames.len();
    writeln!(
        out,
        "endpoint={endpoint} source_ticks={SOURCE_TICKS} skipped_source_ticks={missing} decoded_pictures={} withheld_paints={}",
        metric(laptop.then_some(decoded)),
        metric(laptop.then_some(withheld))
    )?;
    // Keep the legacy modeled gap for loopback. A bad clock or window
    // must not turn a partial list of intervals into a valid maximum.
    let gaps: Vec<_> =
        if window.is_ok() || (cfg!(feature = "loopback-fixture") && paints.is_sorted()) {
            paints.windows(2).map(|p| p[1] - p[0]).collect()
        } else {
            Vec::new()
        };
    match window {
        Ok(window) => {
            writeln!(out, "software_timing=diagnostic clock=uncalibrated")?;
            stages(out, report)?;
            cadence(out, window, &paints, &gaps)?;
            latency(out, &bounds, paints.len())?;
        }
        Err(reason) => writeln!(out, "software_timing=unavailable reason={reason}")?,
    }
    writeln!(
        out,
        "payload_bytes={payload} missing_source_ticks={missing} longest_paint_gap_us={}",
        metric(gaps.iter().max())
    )?;
    writeln!(
        out,
        "live_synthetic=complete connection=confirmed encoder=completed transfer=confirmed decoder=confirmed pictures={} local_software_paints={} requested_bps={} saved={} hardware=unverified display=unverified latency=unverified",
        report.frames.len(),
        metric((!paints.is_empty()).then_some(paints.len())),
        report.preset.bps(),
        report.saved
    )
}

#[cfg(test)]
#[path = "tests.rs"]
mod tests;
