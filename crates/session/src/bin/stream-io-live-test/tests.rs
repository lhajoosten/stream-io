use super::*;
use stream_io_native_session::live::{Frame, Preset, Probe, Timing};

fn trial() -> Report {
    // All inputs here are deterministic and synthetic. Independent clock
    // epochs and rates. Tick two is skipped and tick one gets no paint.
    let probe = |h1, h4, c2, c3| Probe {
        h1: h1 * 2u64,
        h4: h4 * 2u64,
        c2: c2 * 3u64,
        c3: c3 * 3u64,
    };
    let frame = |tick, source_us, encoded_us, decoded_us, paint_us| Frame {
        tick,
        source_us,
        encoded_us,
        decoded_us: Some(decoded_us),
        paint_us,
        bytes: 42,
    };
    Report {
        presenter: Presenter::Reference,
        gpu_misses: None,
        presentation_stats: None,
        engine_activity: None,
        tcp_rtt_us: None,
        retransmitted_bytes: None,
        preset: Preset::Balanced,
        saved: false,
        frames: vec![
            frame(0, 100, 850, 1_001_000, Some(1_100_000)),
            frame(1, 1050, 1600, 1_100_001, None),
            frame(3, 2500, 2900, 1_150_000, Some(1_200_001)),
        ],
        timing: Timing {
            host_hz: 2_000_000,
            laptop_hz: 3_000_000,
            probes: vec![
                probe(1, 30, 999_990, 1_000_000),
                probe(900, 1000, 1_000_900, 1_000_950),
                probe(1800, 2000, 1_001_800, 1_001_900),
                probe(3000, 3500, 1_003_400, 1_003_450),
                probe(5000, 400_000, 1_200_000, 1_350_000),
                probe(401_000, 401_500, 1_401_000, 1_401_050),
            ],
        },
    }
}

fn output(role: Role, report: &Report) -> String {
    let mut out = Vec::new();
    write_report(&mut out, role, report).unwrap();
    let text = String::from_utf8(out).unwrap();
    assert!(text.ends_with("hardware=unverified display=unverified latency=unverified\n"));
    text
}

#[cfg(not(feature = "loopback-fixture"))]
#[test]
fn joins_by_packet_position_and_accounts_for_both_edges() {
    let text = output(Role::Laptop, &trial());
    for line in [
        "frame 1 0 42 100 850 1001000 1100000 99098 100002",
        "frame 2 1 42 1050 1600 1100001 - - -",
        "frame 3 3 42 2500 2900 1150000 1200001 196599 198103",
        "endpoint=laptop source_ticks=900 skipped_source_ticks=897 decoded_pictures=3 withheld_paints=1",
        "software_timing=diagnostic clock=uncalibrated",
        "stage=source_to_encoded samples=3 p95_us=750",
        "stage=picture_exchange samples=3 p95_us=500",
        "stage=received_to_decoded samples=3 p95_us=146600",
        "stage=decoded_to_paint samples=2 p95_us=99000",
        "paint_window_us=350000 software_paints_per_s=5.714 paint_intervals=1 paint_gap_p95_us=100001 cadence_outliers=1 cadence_tolerance_us=8000",
        "head_gap_us=100000 tail_gap_us=149999 longest_gap_with_edges_us=149999 software_stalls=2 stall_over_us=100000",
        "paint_second=0 software_paints=2",
        "source_to_software_paint=diagnostic emitted=3 matched=2 unbracketed_paints=0 unknown=1 widest_bracket_us=1504",
        "matched_p95_lower_us=196599 matched_p95_mid_us=197351 matched_p95_upper_us=198103",
        "emitted_p95_lower_us=196599 emitted_p95_upper_us=unbounded",
        "payload_bytes=126 missing_source_ticks=897 longest_paint_gap_us=100001",
    ] {
        assert!(text.lines().any(|s| s == line), "missing {line}\n{text}");
    }
}

#[cfg(not(feature = "loopback-fixture"))]
#[test]
fn display_refreshes_keep_picture_receipts_but_never_replace_a_missing_capture_paint() {
    let mut report = trial();
    report.frames[0].paint_us = None;
    report.frames[1].source_us = report.frames[0].source_us;
    report.frames[1].paint_us = Some(1_100_002);
    assert_eq!(report.source_to_paint_us(&report.frames[1]), None);
    let text = output(Role::Laptop, &report);
    assert!(text.contains("stage=picture_exchange samples=3"));
    assert!(text.contains("stage=decoded_to_paint samples=2"));
    assert!(text.contains("pictures=3 local_software_paints=2"));
    if TRIAL == "live_synthetic" {
        assert!(!text.contains("captures="));
        assert!(text.contains("stage=source_to_encoded samples=3 p95_us=1500"));
        assert!(text.contains("emitted=3 matched=2 unbracketed_paints=0 unknown=1"));
    } else {
        assert!(text.contains("frame 2 1 42 100 1600 1100001 1100002 - -"));
        assert!(
            text.contains("captures=2 refreshes=1 local_capture_paints=1 local_refresh_paints=1")
        );
        assert!(text.contains("stage=source_to_encoded samples=2 p95_us=750"));
        assert!(text.contains("emitted=2 matched=1 unbracketed_paints=0 unknown=1"));
        assert!(
            output(Role::Host, &report).contains("local_capture_paints=- local_refresh_paints=-")
        );
    }
}

#[cfg(not(feature = "loopback-fixture"))]
#[test]
fn dxgi_markers_count_accepts_only_and_have_distinct_timing_keys() {
    let mut report = trial();
    report.presenter = Presenter::D3d11;
    report.gpu_misses = Some(stream_io_native_session::live::GpuMisses {
        hidden: 1,
        ..Default::default()
    });
    let text = output(Role::Laptop, &report);
    assert!(!text.contains("paint"), "{text}");
    assert_eq!(
        text.contains("gpu_miss_readiness=0 gpu_miss_busy=0 gpu_miss_occluded=0 gpu_miss_hidden=1 gpu_miss_superseded=0 gpu_miss_other=0"),
        TRIAL == "live_synthetic"
    );
    for fields in [
        "decoded_pictures=3 withheld_dxgi_accepts=1",
        "stage=decoded_to_dxgi_accept samples=2 p95_us=99000",
        "dxgi_accept_window_us=350000 dxgi_accepts_per_s=5.714 dxgi_accept_intervals=1 dxgi_accept_gap_p95_us=100001",
        "dxgi_accept_second=0 dxgi_accepts=2",
        "source_to_dxgi_accept=diagnostic emitted=3 matched=2 unbracketed_dxgi_accepts=0 unknown=1",
        "longest_dxgi_accept_gap_us=100001",
        "pictures=3 local_dxgi_accepts=2",
    ] {
        assert!(text.contains(fields), "missing {fields}\n{text}");
    }
}

#[cfg(not(feature = "loopback-fixture"))]
#[test]
fn a_single_paint_without_a_leading_anchor_has_no_gap_or_p95() {
    let mut report = trial();
    report.frames[0].source_us = 32; // within 2 us of PRE h4
    report.frames[2].paint_us = None;
    let text = output(Role::Laptop, &report);
    assert!(text.contains("paint_intervals=0 paint_gap_p95_us=-"));
    assert!(text.contains("longest_paint_gap_us=-"));
    assert!(text.contains("matched=0 unbracketed_paints=1 unknown=3"));
    assert!(text.contains("software_p95=unavailable reason=no_brackets"));
    assert!(!text.contains("emitted_p95"));
}

#[test]
fn host_does_not_infer_paints_or_omissions_from_absent_receipts() {
    let mut report = trial();
    for frame in &mut report.frames {
        frame.decoded_us = None;
        frame.paint_us = None;
    }
    let text = output(Role::Host, &report);
    assert!(text.contains("decoded_pictures=- withheld_paints=-"));
    assert!(text.contains("local_software_paints=-"));
    assert!(text.contains("software_timing=unavailable"));
    assert!(!text.contains("paint_gap_p95") && !text.contains("software_p95"));
    assert_eq!(
        text.contains("picture_samples=3 exchange_p95_us=500 handoff_p95_us=100 send_gap_p95_us=1200 arrival_gap_p95_us=1600 jitter_p95_us=400"),
        TRIAL == "live_synthetic" && !cfg!(feature = "loopback-fixture")
    );
}

#[cfg(not(feature = "loopback-fixture"))]
#[test]
fn synthetic_diagnostics_distinguish_unknown_zero_and_observed_activity() {
    use stream_io_native_session::live::{EngineActivity, PresentationStats};

    let mut report = trial();
    report.retransmitted_bytes = Some(0);
    let host = output(Role::Host, &report);
    assert_eq!(
        host.contains("local_tcp_rtt_us=- local_retransmitted_bytes=0 local_engine=VideoEncode engine_samples=- engine_active=-"),
        TRIAL == "live_synthetic"
    );
    report.presenter = Presenter::D3d11;
    report.tcp_rtt_us = Some(128);
    report.engine_activity = Some(EngineActivity {
        samples: 9,
        active: 0,
    });
    report.presentation_stats = Some(PresentationStats::default());
    let laptop = output(Role::Laptop, &report);
    for line in [
        "local_tcp_rtt_us=128 local_retransmitted_bytes=0 local_engine=VideoDecode engine_samples=9 engine_active=0",
        "gpu_wait_p95_us=0 gpu_expired=0 gpu_wake_limit=0 dxgi_observed=0 dxgi_intervals=0 dxgi_gap_p95_refreshes=-",
    ] {
        assert_eq!(laptop.contains(line), TRIAL == "live_synthetic", "{laptop}");
    }
    report.presentation_stats = Some(PresentationStats {
        wait_p95_us: 281,
        expired: 1,
        observed: 2,
        intervals: 1,
        refresh_p95: 3,
        ..Default::default()
    });
    let text = output(Role::Laptop, &report);
    assert_eq!(
        text.contains("gpu_wait_p95_us=281 gpu_expired=1 gpu_wake_limit=0 dxgi_observed=2 dxgi_intervals=1 dxgi_gap_p95_refreshes=3"),
        TRIAL == "live_synthetic"
    );
}

#[cfg(feature = "loopback-fixture")]
#[test]
fn fixture_suppresses_brackets_and_statistics_even_with_matching_clocks() {
    let text = output(Role::Laptop, &trial());
    assert!(text.contains("frame 1 0 42 100 850 1001000 1100000 - -"));
    assert!(text.contains("software_timing=unavailable reason=loopback_fixture"));
    assert!(!text.contains("paint_window"));
    assert!(!text.contains("p95"));
}

#[cfg(not(feature = "loopback-fixture"))]
#[test]
fn missing_and_invalid_observations_withhold_diagnostics() {
    let check = |edit: fn(&mut Report), reason: &str| {
        let mut report = trial();
        edit(&mut report);
        let text = output(Role::Laptop, &report);
        assert!(text.contains(&format!("software_timing=unavailable reason={reason}")));
        assert!(!text.contains("paint_window"));
        assert!(text.contains("longest_paint_gap_us=-"));
        assert!(
            !text.contains("stage=")
                && !text.contains("software_p95")
                && !text.contains("paint_gap_p95")
        );
        assert!(
            text.lines()
                .filter(|s| s.starts_with("frame "))
                .all(|s| s.ends_with("- -"))
        );
    };
    check(|r| r.timing.host_hz = 0, "invalid_clock");
    check(|r| r.timing.laptop_hz = 0, "invalid_clock");
    check(|r| r.timing.probes[2].h1 = 1, "invalid_clock");
    check(|r| r.timing.probes.clear(), "missing_probes");
    check(
        |r| {
            r.timing.probes.pop();
        },
        "missing_probes",
    );
    check(|r| r.frames[1].decoded_us = None, "missing_receipts");
    check(|r| r.frames[2].paint_us = Some(u64::MAX), "invalid_window");
    check(|r| r.frames[0].paint_us = Some(1_300_000), "invalid_window");
    check(
        |r| {
            for f in &mut r.frames {
                f.paint_us = None;
            }
        },
        "no_paints",
    );
    assert_eq!(ticks_us(u64::MAX, 1), None);
}

#[test]
fn sparse_seconds_include_the_end_and_compare_exact_periods() {
    let mut out = Vec::new();
    let paints = [0, 8666, 17333, 41999, 66666, 3_000_000];
    let gaps: Vec<_> = paints.windows(2).map(|p| p[1] - p[0]).collect();
    cadence(
        &mut out,
        GDI,
        Window {
            start: 0,
            end: 3_000_000,
        },
        CadenceSamples {
            paints: &paints,
            gaps: &gaps,
        },
        true,
    )
    .unwrap();
    let text = String::from_utf8(out).unwrap();
    assert!(text.contains("paint_intervals=5 paint_gap_p95_us=2933334 cadence_outliers=3"));
    assert!(text.contains("paint_second=0 software_paints=5\npaint_second=2 software_paints=1"));
}

#[test]
fn nearest_rank_counts_unknowns_and_ranks_endpoints_independently() {
    let summarize = |bounds: &[Option<Bounds>]| {
        let mut out = Vec::new();
        latency(&mut out, GDI, bounds, bounds.len()).unwrap();
        String::from_utf8(out).unwrap()
    };
    let mut rows = [Some((45, 49)); 100];
    rows[95..].fill(None);
    assert!(summarize(&rows).contains("emitted_p95_lower_us=45 emitted_p95_upper_us=49"));
    rows[94] = None;
    assert!(summarize(&rows).contains("emitted_p95_lower_us=45 emitted_p95_upper_us=unbounded"));
    let disjoint = summarize(&[Some((20, 40)), Some((10, 100))]);
    assert!(
        disjoint.contains("matched_p95_lower_us=20 matched_p95_mid_us=55 matched_p95_upper_us=100")
    );
    assert_eq!(p95((1..=20).rev()), Some(19));
    assert_eq!(p95((1..=19).rev()), Some(19));
    assert_eq!(p95(std::iter::empty()), None);
}

#[cfg(not(feature = "loopback-fixture"))]
#[test]
fn full_duration_numeric_report_stays_compact_and_brackets_every_paint() {
    let length = ShareLength::UpTo65Minutes;
    let n = length.ticks();
    let stamp = |i: u32| 1_000_000 + u64::from(i) * 1_000_000 / 60;
    let report = Report {
        presenter: Presenter::Reference,
        gpu_misses: None,
        presentation_stats: None,
        engine_activity: None,
        tcp_rtt_us: None,
        retransmitted_bytes: None,
        preset: Preset::Balanced,
        saved: false,
        frames: (0..n)
            .map(|tick| Frame {
                tick,
                source_us: stamp(tick) + 5000,
                encoded_us: stamp(tick) + 8000,
                decoded_us: Some(stamp(tick + 1) + 2000),
                paint_us: Some(stamp(tick + 1) + 4000),
                bytes: 42,
            })
            .collect(),
        timing: Timing {
            host_hz: 2_000_000,
            laptop_hz: 3_000_000,
            probes: (0..n + 3)
                .map(|i| Probe {
                    h1: stamp(i) * 2,
                    c2: (stamp(i) + 1000) * 3,
                    c3: (stamp(i) + 2000) * 3,
                    h4: (stamp(i) + 3000) * 2,
                })
                .collect(),
        },
    };
    let mut out = Vec::new();
    let started = std::time::Instant::now();
    write_for(&mut out, Role::Laptop, &report, length).unwrap();
    println!(
        "Generated {n} numeric rows, {} report bytes, {:?}",
        out.len(),
        started.elapsed()
    );
    assert!(out.len() < 16 * 1024);
    let text = String::from_utf8(out).unwrap();
    assert_eq!(text.matches("source_minute=").count(), 65);
    assert!(
        text.contains(
            "source_minute=64 first_tick=230400 last_tick=233999 pictures=3600 skipped=0"
        )
    );
    assert!(text.contains(
        "source_ticks=234000 skipped_source_ticks=0 decoded_pictures=234000 withheld_paints=0"
    ));
    assert!(text.contains("emitted=234000 matched=234000 unbracketed_paints=0 unknown=0"));
    assert!(text.contains("emitted_p95_lower_us=2998 emitted_p95_upper_us=18669"));
    assert!(text.contains("hardware=unverified display=unverified latency=unverified"));
}

#[cfg(not(feature = "loopback-fixture"))]
#[test]
fn only_synthetic_adjacent_picture_exchanges_may_overlap() {
    let mut report = trial();
    report.timing.probes[2].h1 = report.timing.probes[1].h4 - 1;
    let text = output(Role::Laptop, &report);
    assert_eq!(
        text.contains("software_timing=diagnostic"),
        TRIAL == "live_synthetic"
    );
    report.timing.probes[2].h4 = report.timing.probes[1].h4 - 1;
    assert!(output(Role::Laptop, &report).contains("reason=invalid_clock"));
}
