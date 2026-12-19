//! Numeric diagnostics after a completed live trial. One verified
//! frame per emitted tick. Long sessions print compact numeric summaries.
use super::TRIAL;
use std::io::{self, Write};
use stream_io_native_session::{
    Role,
    live::{Presenter, Report, ShareLength},
};

const STALL_US: u64 = 100_000;
const TOLERANCE_US: u64 = 8_000;

// Preserve the reference report keys while keeping DXGI accepts separate
// at every aggregation level, including sparse bins and unbracketed frames.
#[derive(Clone, Copy)]
struct Marker {
    short: &'static str,
    full: &'static str,
}

const GDI: Marker = Marker {
    short: "paint",
    full: "software_paint",
};
const DXGI: Marker = Marker {
    short: "dxgi_accept",
    full: "dxgi_accept",
};

fn metric(value: Option<impl ToString>) -> String {
    value.map_or_else(|| "-".into(), |n| n.to_string())
}

// Nearest rank ceil(0.95 n) = n - floor(n / 20).
fn p95_index(n: usize) -> Option<usize> {
    (n - n / 20).checked_sub(1)
}

fn p95(values: impl Iterator<Item = u64>) -> Option<u64> {
    let mut values: Vec<_> = values.collect();
    let rank = p95_index(values.len())?;
    Some(*values.select_nth_unstable(rank).1)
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
    validate_window_inputs(role, report, paints)?;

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
    if timing.host_hz == 0 || timing.laptop_hz == 0 || !timing.ordered(TRIAL == "live_synthetic") {
        return Err("invalid_clock");
    }
    let start = ticks_us(pre.c3, timing.laptop_hz).ok_or("invalid_clock")?;
    let end = ticks_us(end.c3, timing.laptop_hz).ok_or("invalid_clock")?;
    validate_window_bounds(start, end, paints)?;
    Ok(Window { start, end })
}

fn validate_window_bounds(start: u64, end: u64, paints: &[u64]) -> Result<(), &'static str> {
    if start >= end || !paints.is_sorted() || paints[0] < start || paints[paints.len() - 1] > end {
        return Err("invalid_window");
    }
    Ok(())
}

fn validate_window_inputs(role: Role, report: &Report, paints: &[u64]) -> Result<(), &'static str> {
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
        return Err(match report.presenter {
            Presenter::Reference => "no_paints",
            Presenter::D3d11 => "no_dxgi_accepts",
        });
    }

    Ok(())
}

// Keep each subtraction in one clock domain. The frame exchange includes
// the payload, decoder pipe write and acknowledgment, never just LAN RTT.
fn stages(out: &mut impl Write, report: &Report, display: bool) -> io::Result<()> {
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
        report
            .frames
            .chunk_by(|a, b| display && a.source_us == b.source_us)
            .map(|group| &group[0])
            .filter_map(|f| f.encoded_us.checked_sub(f.source_us))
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
        match report.presenter {
            Presenter::Reference => "decoded_to_paint",
            Presenter::D3d11 => "decoded_to_dxgi_accept",
        },
        pictures()
            .filter_map(|(f, _)| f.paint_us?.checked_sub(f.decoded_us?))
            .collect(),
    )
}

struct CadenceSamples<'a> {
    paints: &'a [u64],
    gaps: &'a [u64],
}

fn cadence(
    out: &mut impl Write,
    Marker { short, full }: Marker,
    window: Window,
    samples: CadenceSamples<'_>,
    detailed: bool,
) -> io::Result<()> {
    let CadenceSamples { paints, gaps } = samples;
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
        "{short}_window_us={duration} {full}s_per_s={}.{:03} {short}_intervals={} {short}_gap_p95_us={} cadence_outliers={outliers} cadence_tolerance_us={TOLERANCE_US}",
        rate / 1000,
        rate % 1000,
        gaps.len(),
        metric(p95(gaps.iter().copied()))
    )?;
    writeln!(
        out,
        "head_gap_us={head} tail_gap_us={tail} longest_gap_with_edges_us={longest} software_stalls={stalls} stall_over_us={STALL_US}"
    )?;

    if !detailed {
        return Ok(());
    }
    // Sparse bins keep output bounded even on a discontinuous clock.
    // Include a paint exactly at END in the final, possibly partial, bin.
    let second = |stamp: u64| (stamp - window.start).min(duration - 1) / 1_000_000;
    for bin in paints.chunk_by(|&a, &b| second(a) == second(b)) {
        writeln!(
            out,
            "{short}_second={} {full}s={}",
            second(bin[0]),
            bin.len()
        )?;
    }
    Ok(())
}

type Bounds = (u64, u64);

fn latency(
    out: &mut impl Write,
    Marker { short, full }: Marker,
    bounds: &[Option<Bounds>],
    paints: usize,
) -> io::Result<()> {
    let matched = bounds.iter().flatten().copied();
    let samples = matched.clone().count();
    writeln!(
        out,
        "source_to_{full}=diagnostic emitted={} matched={samples} unbracketed_{short}s={} unknown={} widest_bracket_us={}",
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
    let upper = p95_index(bounds.len())
        .filter(|&i| i < finite.len())
        .map(|i| *finite.select_nth_unstable(i).1);
    writeln!(
        out,
        "emitted_p95_lower_us={} emitted_p95_upper_us={}",
        metric(lower),
        upper.map_or_else(|| "unbounded".into(), |value| value.to_string())
    )
}

// Both endpoints know the same probes and frame headers. Compare one
// digest of these numeric observations without printing half a million
// rows. Never hash media, local decoder results or a session identifier.
fn compact(out: &mut impl Write, role: Role, report: &Report) -> io::Result<()> {
    use ring::digest::{Context, SHA256};
    let t = &report.timing;
    let mut hash = Context::new(&SHA256);
    hash.update(b"DSP2");
    hash.update(&t.host_hz.to_be_bytes());
    hash.update(&t.laptop_hz.to_be_bytes());
    hash.update(&(t.probes.len() as u64).to_be_bytes());
    for p in &t.probes {
        for value in [p.h1, p.c2, p.c3, p.h4] {
            hash.update(&value.to_be_bytes());
        }
    }
    for f in &report.frames {
        hash.update(&f.tick.to_be_bytes());
        hash.update(&f.bytes.to_be_bytes());
        hash.update(&f.source_us.to_be_bytes());
        hash.update(&f.encoded_us.to_be_bytes());
    }
    let digest: String = hash
        .finish()
        .as_ref()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    writeln!(
        out,
        "session_limit_s={} probes={} observations_sha256={digest}",
        ShareLength::UpTo65Minutes.seconds(),
        t.probes.len()
    )?;

    // Group by scheduled source ticks, independent of clock changes. Empty
    // bins are absent. A late picture does not advance this minute index.
    const MINUTE: u32 = 60 * 60;
    for group in report
        .frames
        .chunk_by(|a, b| a.tick / MINUTE == b.tick / MINUTE)
    {
        let painted = group.iter().filter(|f| f.paint_us.is_some()).count();
        let first = group[0].tick;
        let last = group[group.len() - 1].tick;
        writeln!(
            out,
            "source_minute={} first_tick={first} last_tick={last} pictures={} skipped={} local_software_paints={}",
            first / MINUTE,
            group.len(),
            MINUTE as usize - group.len(),
            metric((role == Role::Laptop).then_some(painted))
        )?;
    }
    Ok(())
}

// Local counters and the two-clock picture probes are independent of
// decoder markers. The host can report them without a laptop paint window.
fn synthetic(out: &mut impl Write, role: Role, report: &Report) -> io::Result<()> {
    let engine = match role {
        Role::Host => "VideoEncode",
        Role::Laptop => "VideoDecode",
    };
    writeln!(
        out,
        "local_tcp_rtt_us={} local_retransmitted_bytes={} local_engine={engine} engine_samples={} engine_active={}",
        metric(report.tcp_rtt_us),
        metric(report.retransmitted_bytes),
        metric(report.engine_activity.map(|a| a.samples)),
        metric(report.engine_activity.map(|a| a.active)),
    )?;
    if let Some(m) = report.network_metrics() {
        writeln!(
            out,
            "picture_samples={} exchange_p95_us={} handoff_p95_us={} send_gap_p95_us={} arrival_gap_p95_us={} jitter_p95_us={}",
            m.samples,
            m.exchange_p95_us,
            m.handoff_p95_us,
            metric(m.send_gap_p95_us),
            metric(m.arrival_gap_p95_us),
            metric(m.jitter_p95_us),
        )?;
    }
    if role == Role::Laptop
        && let Some(s) = report.presentation_stats
    {
        writeln!(
            out,
            "gpu_wait_p95_us={} gpu_expired={} gpu_wake_limit={} dxgi_observed={} dxgi_intervals={} dxgi_gap_p95_refreshes={}",
            s.wait_p95_us,
            s.expired,
            s.wake_limit,
            s.observed,
            s.intervals,
            metric((s.intervals > 0).then_some(s.refresh_p95)),
        )?;
    }
    Ok(())
}

pub(super) fn write_report(out: &mut impl Write, role: Role, report: &Report) -> io::Result<()> {
    write_for(out, role, report, ShareLength::Trial)
}

fn write_presenter(
    out: &mut impl Write,
    role: Role,
    report: &Report,
    marker: Marker,
) -> io::Result<()> {
    let laptop = role == Role::Laptop;
    let Marker { full, .. } = marker;
    if laptop && TRIAL == "live_synthetic" {
        let presenter = match report.presenter {
            Presenter::Reference => "gdi",
            Presenter::D3d11 => "d3d11",
        };
        writeln!(
            out,
            "presenter={presenter} marker={full} scanout=unverified"
        )?;
        if let Some(misses) = report.gpu_misses {
            writeln!(
                out,
                "gpu_miss_readiness={} gpu_miss_busy={} gpu_miss_occluded={} gpu_miss_hidden={} gpu_miss_superseded={} gpu_miss_other={}",
                misses.readiness,
                misses.busy,
                misses.occluded,
                misses.hidden,
                misses.superseded,
                misses.other
            )?;
        }
    }
    Ok(())
}

fn write_header(
    out: &mut impl Write,
    role: Role,
    report: &Report,
    detailed: bool,
    label: &str,
) -> io::Result<Marker> {
    let timing = &report.timing;
    writeln!(
        out,
        "host_hz={} laptop_hz={}",
        timing.host_hz, timing.laptop_hz
    )?;
    if detailed {
        for (n, p) in timing.probes.iter().enumerate() {
            writeln!(out, "probe {n} {} {} {} {}", p.h1, p.c2, p.c3, p.h4)?;
        }
    } else {
        compact(out, role, report)?;
    }
    let marker = match report.presenter {
        Presenter::Reference => GDI,
        Presenter::D3d11 => DXGI,
    };
    write_presenter(out, role, report, marker)?;
    if label == "live_synthetic" && !cfg!(feature = "loopback-fixture") {
        synthetic(out, role, report)?;
    }
    Ok(marker)
}

struct FrameSummary {
    bounds: Vec<Option<Bounds>>,
    capture_paints: usize,
    payload: u64,
}

fn write_frames(
    out: &mut impl Write,
    report: &Report,
    valid_window: bool,
    display: bool,
    detailed: bool,
) -> io::Result<FrameSummary> {
    let mut bounds = Vec::with_capacity(report.frames.len());
    let mut capture_paints = 0;
    let mut payload = 0u64;
    for (i, f) in report.frames.iter().enumerate() {
        // A refresh is a real picture, but cannot supply a new latency
        // sample or replace the missing paint of the original acquisition.
        let interval = if display && i > 0 && report.frames[i - 1].source_us == f.source_us {
            None
        } else {
            let interval = valid_window
                .then(|| {
                    if display {
                        report.source_to_paint_us(f)
                    } else {
                        report.picture_to_paint_us(f)
                    }
                })
                .flatten();
            bounds.push(interval);
            capture_paints += usize::from(f.paint_us.is_some());
            interval
        };
        payload += u64::from(f.bytes);
        if !detailed {
            continue;
        }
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
    Ok(FrameSummary {
        bounds,
        capture_paints,
        payload,
    })
}

struct TimingInput<'a> {
    window: Result<Window, &'static str>,
    paints: &'a [u64],
    bounds: &'a [Option<Bounds>],
    capture_paints: usize,
    display: bool,
    detailed: bool,
    marker: Marker,
}

fn write_timing(
    out: &mut impl Write,
    report: &Report,
    input: TimingInput<'_>,
) -> io::Result<Vec<u64>> {
    let TimingInput {
        window,
        paints,
        bounds,
        capture_paints,
        display,
        detailed,
        marker,
    } = input;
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
            stages(out, report, display)?;
            cadence(
                out,
                marker,
                window,
                CadenceSamples {
                    paints,
                    gaps: &gaps,
                },
                detailed,
            )?;
            latency(out, marker, bounds, capture_paints)?;
        }
        Err(reason) => writeln!(out, "software_timing=unavailable reason={reason}")?,
    }
    Ok(gaps)
}

pub(super) fn write_for(
    out: &mut impl Write,
    role: Role,
    report: &Report,
    length: ShareLength,
) -> io::Result<()> {
    let detailed = length == ShareLength::Trial;
    let source_ticks = length.ticks() as usize;
    let label = if detailed {
        TRIAL
    } else {
        "live_display_session"
    };
    let laptop = role == Role::Laptop;
    let marker = write_header(out, role, report, detailed, label)?;
    let Marker { short, full } = marker;
    let paints: Vec<_> = report.frames.iter().filter_map(|f| f.paint_us).collect();
    let window = window(role, report, &paints);
    let display = label != "live_synthetic";
    let FrameSummary {
        bounds,
        capture_paints,
        payload,
    } = write_frames(out, report, window.is_ok(), display, detailed)?;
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
    let endpoint = if laptop { "laptop" } else { "host" };
    let missing = source_ticks - report.frames.len();
    if display {
        writeln!(
            out,
            "captures={} refreshes={} local_capture_{short}s={} local_refresh_{short}s={}",
            bounds.len(),
            report.frames.len() - bounds.len(),
            metric(laptop.then_some(capture_paints)),
            metric(laptop.then_some(paints.len() - capture_paints))
        )?;
    }
    writeln!(
        out,
        "endpoint={endpoint} source_ticks={source_ticks} skipped_source_ticks={missing} decoded_pictures={} withheld_{short}s={}",
        metric(laptop.then_some(decoded)),
        metric(laptop.then_some(withheld))
    )?;
    let gaps = write_timing(
        out,
        report,
        TimingInput {
            window,
            paints: &paints,
            bounds: &bounds,
            capture_paints,
            display,
            detailed,
            marker,
        },
    )?;
    writeln!(
        out,
        "payload_bytes={payload} missing_source_ticks={missing} longest_{short}_gap_us={}",
        metric(gaps.iter().max())
    )?;
    writeln!(
        out,
        "{label}=complete connection=confirmed encoder=completed transfer=confirmed decoder=confirmed pictures={} local_{full}s={} requested_bps={} saved={} hardware=unverified display=unverified latency=unverified",
        report.frames.len(),
        metric((!paints.is_empty()).then_some(paints.len())),
        report.preset.bps(),
        report.saved
    )
}

#[cfg(test)]
#[path = "tests.rs"]
mod tests;
