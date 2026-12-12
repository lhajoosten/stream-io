use super::*;
use std::{
    sync::mpsc,
    time::{Duration, Instant},
};
use stream_io_native_session::live::{
    EngineActivity, Frame, GpuMisses, PresentationStats, Probe, Timing,
};

pub(super) fn args(role: Role) -> Vec<OsString> {
    let (role, file) = if role == Role::Host {
        ("host", "video-encode.exe")
    } else {
        ("laptop", "video-decode.exe")
    };
    vec![
        "--live".into(),
        role.into(),
        "3".into(),
        std::env::temp_dir().join(file).into(),
        "aB".repeat(32).into(),
    ]
}

fn window(role: Role) -> Controller {
    Controller::new(args(role).into_iter())
}

fn send(controller: &mut Controller, action: &str) -> Snapshot {
    let Some(Reply::Live(reply)) = controller.command(action) else {
        panic!()
    };
    *reply
}

fn finish(controller: &mut Controller) -> Snapshot {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let reply = send(controller, "live_status");
        if !matches!(reply.0, "running" | "stopping") {
            return reply;
        }
        assert!(Instant::now() < deadline);
        thread::yield_now();
    }
}

#[test]
fn separate_modes_and_exact_launch_parameters() {
    let mut replay = Controller::new(std::iter::empty());
    assert_eq!(replay.initialization(), "");
    assert!(matches!(
        replay.command("setup_status"),
        Some(Reply::Replay(("idle", None)))
    ));
    assert!(replay.command("live_balanced").is_none());
    assert!(replay.command("live_balanced_d3d11").is_none());
    for (index, bad) in [
        (1, "guest"),
        (2, "+3"),
        (2, "4294967296"),
        (3, "video-decode.exe"),
        (4, "0"),
        (4, &"gg".repeat(32)),
        (4, &"+1".repeat(32)),
    ] {
        let mut launch = args(Role::Laptop);
        launch[index] = bad.into();
        let mut invalid = Controller::new(launch.into_iter());
        assert!(matches!(invalid, Controller::Invalid));
        assert!(invalid.command("live_balanced").is_none());
        assert!(invalid.command("setup_start").is_none());
    }
    let mut launch = args(Role::Host);
    launch.push("--approve-once".into());
    assert!(matches!(
        Controller::new(launch.into_iter()),
        Controller::Invalid
    ));
    let mut launch = args(Role::Laptop);
    launch[1] = "host".into();
    assert!(matches!(
        Controller::new(launch.into_iter()),
        Controller::Invalid
    ));
}

#[test]
fn only_fixed_role_specific_requests_reach_the_worker() {
    for role in [Role::Host, Role::Laptop] {
        let mut controller = window(role);
        assert!(controller.initialization().contains(if role == Role::Host {
            "'host'"
        } else {
            "'laptop'"
        }));
        for name in [
            "setup_start",
            "live_start",
            "live_retry",
            "live_retry_saved",
            "live_save_saved",
            "live_balanced other",
            "live_status()",
            "live_retry_d3d11",
            "live_retry_saved_d3d11",
            "live_balanced_d3d11_d3d11",
            "live_status_d3d11",
        ] {
            assert!(controller.command(name).is_none());
        }
        for (action, preset, save) in [
            ("live_balanced", Some(Preset::Balanced), false),
            ("live_low_latency", Some(Preset::LowLatency), false),
            ("live_high_quality", Some(Preset::HighQuality), false),
            ("live_saved", None, false),
            ("live_save_low_latency", Some(Preset::LowLatency), true),
            ("live_save_balanced", Some(Preset::Balanced), true),
            ("live_save_high_quality", Some(Preset::HighQuality), true),
        ] {
            if role == Role::Host && (save || preset.is_none()) {
                assert!(controller.command(action).is_none());
                assert!(controller.command(&format!("{action}_d3d11")).is_none());
                continue;
            }
            let Controller::Live(live) = &mut controller else {
                panic!()
            };
            live.command(action, move |request, retry, _| {
                assert!(retry.is_none());
                assert!(request.role == role);
                assert_eq!(request.presenter, Presenter::Reference);
                assert_eq!(request.preset, preset);
                assert_eq!(request.save_working, save);
                assert_eq!(request.expected_sha256, [0xab; 32]);
                assert_eq!(request.adapter, 3);
                assert_eq!(request.executable.as_os_str(), args(role)[3]);
                (Err(Failure::At(Stage::Connection)), Recovery::None)
            });
            assert_eq!(
                finish(&mut controller),
                ("failed", Some(("connection", "none", None)), None)
            );
            assert_eq!(send(&mut controller, "live_clear").0, "idle");
            let gpu = format!("{action}_d3d11");
            if role == Role::Host {
                assert!(controller.command(&gpu).is_none());
                continue;
            }
            let Controller::Live(live) = &mut controller else {
                panic!()
            };
            live.command(&gpu, move |request, retry, _| {
                assert!(retry.is_none());
                assert_eq!(request.presenter, Presenter::D3d11);
                assert_eq!(request.preset, preset);
                assert_eq!(request.save_working, save);
                (Err(Failure::D3d11Unavailable), Recovery::None)
            });
            let unavailable = ("d3d11_unavailable", None, None);
            assert_eq!(finish(&mut controller), unavailable);
            assert!(controller.command("live_retry").is_none());
            assert!(controller.command("live_retry_saved").is_none());
            assert_eq!(send(&mut controller, action), unavailable);
            assert_eq!(send(&mut controller, "live_clear").0, "idle");
        }
    }
}

#[test]
fn close_or_stop_waits_for_join_before_a_new_run() {
    let mut controller = window(Role::Laptop);
    for close in [true, false] {
        let Controller::Live(live) = &mut controller else {
            panic!()
        };
        let (release, wait) = mpsc::sync_channel(0);
        live.command("live_balanced", move |request, retry, stop| {
            wait.recv_timeout(Duration::from_secs(5)).unwrap();
            // The real API must cancel before reading a profile or prompting.
            assert!(stop.load(Ordering::Acquire));
            request.run_reviewed(retry, || stop.load(Ordering::Acquire))
        });
        assert_eq!(send(&mut controller, "live_status").0, "running");
        if close {
            assert!(!controller.allow_close());
        } else {
            assert_eq!(send(&mut controller, "live_stop").0, "stopping");
        }
        for action in ["live_save_balanced", "live_clear", "live_stop"] {
            assert_eq!(send(&mut controller, action).0, "stopping");
        }
        release.send(()).unwrap();
        assert_eq!(finish(&mut controller), ("cancelled", None, None));
        assert_eq!(send(&mut controller, "live_balanced").0, "cancelled");
        assert_eq!(send(&mut controller, "live_clear").0, "idle");
    }
    assert!(controller.allow_close());
    assert_eq!(send(&mut controller, "live_balanced").0, "halted");
}

#[test]
fn early_stop_panic_and_uncertain_teardown_never_rearm() {
    for reason in ["early", "panic", "cleanup"] {
        let mut controller = window(Role::Host);
        if reason == "early" {
            send(&mut controller, "live_stop");
        } else {
            let Controller::Live(live) = &mut controller else {
                panic!()
            };
            live.command("live_balanced", move |_, _, _| {
                assert_ne!(reason, "panic");
                (Err(Failure::Cleanup), Recovery::None)
            });
        }
        let label = if reason == "early" {
            "halted"
        } else {
            "cleanup"
        };
        assert_eq!(finish(&mut controller).0, label);
        assert!(controller.command("live_retry").is_none());
        assert!(controller.command("live_retry_saved").is_none());
        for action in ["live_clear", "live_balanced", "live_stop"] {
            assert_eq!(send(&mut controller, action), (label, None, None));
        }
    }
}

#[test]
fn reports_local_active_span_and_gpu_misses_separately_from_the_laptop_interval() {
    let report = |hz, presenter| Report {
        presenter,
        retransmitted_bytes: Some(0),
        tcp_rtt_us: Some(714),
        engine_activity: Some(EngineActivity {
            samples: 2,
            active: 1,
        }),
        presentation_stats: (presenter == Presenter::D3d11).then_some(PresentationStats {
            wait_p95_us: 321,
            expired: 1,
            wake_limit: 0,
            observed: 2,
            intervals: 1,
            refresh_p95: 96,
        }),
        gpu_misses: (presenter == Presenter::D3d11).then_some(GpuMisses {
            readiness: 1,
            busy: 2,
            occluded: 3,
            hidden: 4,
            superseded: 5,
            other: 6,
        }),
        preset: Preset::LowLatency,
        saved: false,
        frames: (0..23)
            .map(|tick| Frame {
                tick,
                source_us: 0,
                encoded_us: 0,
                bytes: 11,
                decoded_us: Some(83_000 + u64::from(tick) * 80_000),
                paint_us: matches!(tick, 1 | 21).then_some(84_000 + u64::from(tick) * 80_000),
            })
            .collect(),
        timing: Timing {
            laptop_hz: hz,
            host_hz: 1_000_000,
            probes: (0..26)
                .map(|i| Probe {
                    h1: i * 80_000,
                    h4: i * 80_000 + 4_000,
                    c2: i * 80_000 + 1_000,
                    c3: i * 80_000 + 2_000,
                })
                .collect(),
        },
    };
    use Presenter::*;
    let gap = Some(1_600_000);
    let gdi = Some(("gdi", 2, gap, None, gap, None));
    let gpu = Some((
        "d3d11",
        2,
        gap,
        Some([1, 2, 3, 4, 5, 6]),
        gap,
        Some((321, 1, 0, 2, 1, 96)),
    ));
    let network = Some((4_000, Some(0), 23, 1_000, Some(80_000), Some(80_000)));
    let duration = Some(2_000_000);
    let clock = 1_000_000;
    for (role, hz, presenter, presentation, elapsed, exchanges, bytes) in [
        (
            Role::Laptop,
            clock,
            Reference,
            gdi,
            duration,
            network,
            Some(0),
        ),
        (
            Role::Host,
            clock,
            Reference,
            None,
            duration,
            network,
            Some(1430),
        ),
        (Role::Host, clock, D3d11, None, duration, network, None),
        (Role::Laptop, 0, Reference, gdi, None, None, Some(0)),
        (Role::Laptop, clock, D3d11, gpu, duration, network, None),
        (Role::Laptop, 0, D3d11, gpu, None, None, None),
    ] {
        let mut sample = report(hz, presenter);
        sample.retransmitted_bytes = bytes;
        let counts = (
            "Low Latency",
            false,
            23,
            253,
            presentation,
            elapsed,
            exchanges,
            bytes,
            Some(714),
            Some((2, 1)),
        );
        assert_eq!(snapshot(role, Ok(sample)), ("complete", None, Some(counts)));
    }
    for (stamps, misses, expected) in [
        (vec![8], None, ("d3d11", 1, None, None, None, None)),
        (
            vec![8, 8],
            Some(GpuMisses::default()),
            ("d3d11", 2, None, Some([0; 6]), Some(0), None),
        ),
        (
            vec![8, 9, 18],
            Some(GpuMisses::default()),
            ("d3d11", 3, Some(10), Some([0; 6]), Some(9), None),
        ),
    ] {
        let mut sample = report(clock, D3d11);
        sample.presentation_stats = None;
        sample.tcp_rtt_us = None;
        sample.engine_activity = None;
        sample.gpu_misses = misses;
        sample.frames.truncate(stamps.len());
        for (frame, stamp) in sample.frames.iter_mut().zip(stamps) {
            frame.paint_us = Some(stamp);
        }
        let (_, _, counts) = snapshot(Role::Laptop, Ok(sample));
        assert_eq!(counts.unwrap().4, Some(expected));
        assert_eq!(counts.unwrap().8, None);
        assert_eq!(counts.unwrap().9, None);
    }
    // At 20 gaps nearest rank discards only the largest gap.
    let mut sample = report(clock, Reference);
    sample.frames.truncate(21);
    for (i, frame) in sample.frames.iter_mut().enumerate() {
        frame.paint_us = Some((1 + i * (i + 1) / 2) as u64);
    }
    assert_eq!(
        presentation(&sample),
        ("gdi", 21, Some(210), None, Some(19), None)
    );
}

#[test]
fn failures_never_report_counts() {
    assert_eq!(
        snapshot(Role::Laptop, Err(Failure::Timeout(Stage::Decode))),
        ("timeout", Some(("decode", "none", None)), None)
    );
    assert_eq!(
        snapshot(Role::Laptop, Err(Failure::At(Stage::Save))),
        ("failed", Some(("save", "none", None)), None)
    );
    assert_eq!(
        snapshot(Role::Laptop, Err(Failure::ViewerClosed)),
        ("viewer", None, None)
    );
    assert_eq!(
        snapshot(Role::Laptop, Err(Failure::D3d11DeviceLost)),
        ("d3d11_device_lost", None, None)
    );
}

#[test]
fn unavailable_access_is_advisory_and_never_arms_a_retry() {
    for (access, label) in [
        (Recovery::Unverified, "unverified"),
        (Recovery::Revoked, "revoked"),
    ] {
        let mut controller = window(Role::Laptop);
        let Controller::Live(live) = &mut controller else {
            panic!()
        };
        live.command("live_balanced", move |_, _, _| {
            (Err(Failure::Timeout(Stage::Transfer)), access)
        });
        let result = ("timeout", Some(("transfer", label, None)), None);
        assert_eq!(finish(&mut controller), result);
        assert!(controller.command("live_retry").is_none());
        assert!(controller.command("live_retry_saved").is_none());
        assert_eq!(send(&mut controller, "live_balanced"), result);
        assert_eq!(send(&mut controller, "live_clear").0, "idle");
    }
}

// Use production dispatch through Request::run_reviewed. Non-Windows builds
// cannot load the desktop approval directory or perform a private LAN run.
#[cfg(not(windows))]
#[test]
fn native_dispatch_requires_windows_approval_on_every_attempt() {
    for role in [Role::Host, Role::Laptop] {
        let mut controller = window(role);
        for action in ["live_balanced", "live_high_quality", "live_saved_d3d11"] {
            if role == Role::Host && action == "live_saved_d3d11" {
                assert!(controller.command(action).is_none());
                continue;
            }
            send(&mut controller, action);
            assert_eq!(
                finish(&mut controller),
                ("failed", Some(("approval", "none", None)), None)
            );
            assert_eq!(send(&mut controller, "live_clear").0, "idle");
        }
    }
}

#[test]
fn interrupted_results_preserve_unknowns_and_do_not_return_measurements() {
    use stream_io_native_session::live::Interruption;
    let interrupted =
        |step, last, limit| Err(Failure::Interrupted(Interruption { step, last, limit }));
    assert_eq!(
        snapshot(Role::Host, interrupted(Step::EncoderRead, None, None)),
        (
            "failed",
            Some(("encode", "none", Some((None, "encoder_read", None)))),
            None
        )
    );
    for (limit, label) in [
        (Limit::Inactivity, "inactivity"),
        (Limit::Total, "total"),
        (Limit::Socket, "socket"),
    ] {
        assert_eq!(
            snapshot(
                Role::Host,
                interrupted(Step::Ack, Some(Step::Send), Some(limit))
            ),
            (
                "timeout",
                Some(("transfer", "none", Some((Some(label), "ack", Some("send"))))),
                None
            )
        );
    }
    assert_eq!(
        snapshot(
            Role::Laptop,
            interrupted(
                Step::DecoderDrain,
                Some(Step::DecoderWrite),
                Some(Limit::Total)
            )
        ),
        (
            "timeout",
            Some((
                "decode",
                "none",
                Some((Some("total"), "decoder_drain", Some("decoder_write")))
            )),
            None
        )
    );
}
