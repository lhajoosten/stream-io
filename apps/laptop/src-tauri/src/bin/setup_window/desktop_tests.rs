use super::super::{Presenter, Preset, tests::args};
use super::*;
use std::time::Instant;
use stream_io_native_session::live::{Display, Frame, Timing};

#[test]
fn desktop_encoder_observations_keep_the_original_result_kind() {
    use stream_io_native_session::live::Limit;
    let exit = Failure::DesktopEncode {
        streaming: false,
        observation: EncoderObservation::ExitError,
    };
    assert_eq!(
        failed(exit, false),
        DesktopReply::Encode("failed", false, "exit_error")
    );
    assert_eq!(failed(exit, true), DesktopReply::State("list_failed"));
    let idle = Failure::DesktopEncode {
        streaming: true,
        observation: EncoderObservation::Deadline(Limit::Inactivity),
    };
    assert_eq!(
        failed(idle, false),
        DesktopReply::Encode("timeout", true, "inactivity")
    );
    assert_eq!(
        failed(Failure::At(Stage::Encode), false),
        DesktopReply::Failed("failed", "encode")
    );
}

fn live(role: Role) -> Live {
    let owner = Owner::parse(args(role).into_iter().skip(1), false).unwrap();
    Live {
        owner,
        state: State::Ready,
    }
}

// The shared launch fixture uses AB for the current role on both machines.
// Give the other role a different pin, like a real hardware kit.
fn with_pins<T>(role: Role, test: impl FnOnce(Pins<'_>) -> T) -> T {
    let (motion, decoder) = if role == Role::Host {
        ("AB", "67")
    } else {
        ("67", "AB")
    };
    test(Pins {
        motion_host: &motion.repeat(32),
        p1080: (&"CD".repeat(32), &decoder.repeat(32)),
        p1440: (&"EF".repeat(32), &"89".repeat(32)),
        p1440_120: (&"10".repeat(32), &"11".repeat(32)),
        p1600_120: (&"20".repeat(32), &"21".repeat(32)),
        p1800_120: (&"30".repeat(32), &"31".repeat(32)),
    })
}

impl Desktop {
    pub(in super::super) fn mock(owner: &Owner) -> Self {
        let window = std::env::temp_dir().join("stream-io-setup-window.exe");
        with_pins(owner.role, |pins| {
            Self::package(owner, &window, pins).unwrap()
        })
    }
}

fn package(live: &Live) -> Desktop {
    Desktop::mock(&live.owner)
}

fn finish(worker: &mut Desktop) -> DesktopReply {
    let deadline = Instant::now() + Duration::from_secs(5);
    while worker.busy() {
        let (reply, _) = worker.poll();
        if !worker.busy() {
            return reply;
        }
        assert!(Instant::now() < deadline);
        thread::yield_now();
    }
    panic!()
}

#[test]
fn desktop_uses_distinct_build_pins_and_fixed_installed_paths() {
    let window = std::env::temp_dir().join("stream-io-setup-window.exe");
    for role in [Role::Host, Role::Laptop] {
        let mut live = live(role);
        with_pins(role, |pins| {
            assert!(Desktop::package(&live.owner, &window, pins).is_some());
            for bad in ["", "AA", &"GG".repeat(32), &"+1".repeat(32)] {
                for index in 0..11 {
                    let mut invalid = pins;
                    let slots = [
                        &mut invalid.motion_host,
                        &mut invalid.p1080.0,
                        &mut invalid.p1080.1,
                        &mut invalid.p1440.0,
                        &mut invalid.p1440.1,
                        &mut invalid.p1440_120.0,
                        &mut invalid.p1440_120.1,
                        &mut invalid.p1600_120.0,
                        &mut invalid.p1600_120.1,
                        &mut invalid.p1800_120.0,
                        &mut invalid.p1800_120.1,
                    ];
                    *slots[index] = bad;
                    assert!(Desktop::package(&live.owner, &window, invalid).is_none());
                }
            }
            for duplicate in [
                pins.motion_host,
                pins.p1080.1,
                pins.p1440.1,
                pins.p1440_120.0,
                pins.p1600_120.1,
                &"ef".repeat(32),
            ] {
                let invalid = Pins {
                    p1800_120: (duplicate, pins.p1800_120.1),
                    ..pins
                };
                assert!(Desktop::package(&live.owner, &window, invalid).is_none());
            }
            assert!(
                Desktop::package(&live.owner, &window.with_file_name("other.exe"), pins).is_none()
            );
            live.owner.pin = [0x12; 32];
            assert!(Desktop::package(&live.owner, &window, pins).is_none());
            live.owner.pin = [0xab; 32];
            live.owner.executable = window
                .parent()
                .unwrap()
                .join("other")
                .join(live.owner.executable.file_name().unwrap());
            assert!(Desktop::package(&live.owner, &window, pins).is_none());
        });
    }
}

#[test]
fn desktop_only_accepts_canonical_commands_for_each_role() {
    for role in [Role::Host, Role::Laptop] {
        let live = live(role);
        let mut desktop = package(&live);
        for bad in [
            "desktop_list_0",
            "desktop_trial",
            "desktop_trial_01",
            "desktop_trial_16",
            "desktop_session_",
            "desktop_session_-1",
            "desktop_session_１",
            "desktop_session_+1",
            "desktop_session_0 ",
            "desktop_1440_list",
            "desktop_1440_status",
            "desktop_1440_stop",
            "desktop_1440_1440_trial_0",
            "desktop_1440_trial_00",
            "desktop_1440_session_16",
            "desktop_1440_session_+1",
            "desktop_1440_session_1 ",
            "desktop_1440_session_1_d3d11",
            "desktop_1080_trial_0",
            "desktop_1080_120_trial_0",
            "desktop_1440_60_trial_0",
            "desktop_1440_120_list",
            "desktop_1440_120_trial_00",
            "desktop_1600_trial_0",
            "desktop_1600_120_session_16",
            "desktop_1600_120_120_trial_0",
            "desktop_1800_120_session_0_d3d11",
            "desktop_1800_120_session_+1",
            "desktop_1800_120_status",
            "desktop_1800_120_stop",
            "desktop_b120_status",
            "desktop_b240_list",
            "desktop_b120_stop",
            "desktop_b120_1440_120_trial_01",
            "desktop_b240_1800_120_session_16",
            "desktop_b120_1080_trial_0",
            "desktop_b240_1800_session_0",
            "desktop_b120_b240_trial_0",
            "desktop_1440_b120_trial_0",
            "desktop_b0120_trial_0",
            "desktop_b+120_trial_0",
            "desktop_b２４０_trial_0",
            "desktop_b8_trial_0",
            "desktop_b60_1440_120_trial_0",
            "desktop_b241_1440_trial_0",
            "desktop_b120_trial_0_d3d11",
            "desktop_saved",
            "desktop_retry",
            "desktop_trial_1_d3d11",
            "desktop_status()",
            "desktop_stop_0",
        ] {
            assert!(Action::parse(bad, role).is_none(), "{bad}");
        }
        if role == Role::Laptop {
            for bad in [
                "desktop_list",
                "desktop_trial_1",
                "desktop_session_15",
                "desktop_1440_trial_1",
                "desktop_1440_session_15",
                "desktop_1440_120_trial_1",
                "desktop_1600_120_session_15",
                "desktop_1800_120_trial_2",
                "desktop_b120_trial_1",
                "desktop_b240_1800_120_session_15",
            ] {
                assert!(Action::parse(bad, role).is_none(), "{bad}");
            }
        } else {
            assert!(
                desktop
                    .command("desktop_trial_0", &live, false, |_| panic!())
                    .is_none()
            );
        }
    }
}

#[test]
fn in_app_motion_approval_is_bound_to_the_actual_request_on_either_role() {
    for role in [Role::Host, Role::Laptop] {
        let live = live(role);
        let desktop = package(&live);
        let motion = &desktop.motion;
        let mut request = live.owner.request("live_balanced").unwrap();
        assert!(motion.matches(&request));
        request.expected_sha256 = [0x00; 32];
        assert!(!motion.matches(&request));
        request.expected_sha256 = live.owner.pin;
        request.executable = desktop.p1440.executable.clone();
        assert!(!motion.matches(&request));
        request.executable = live.owner.executable.clone();
        request.role = if role == Role::Host {
            Role::Laptop
        } else {
            Role::Host
        };
        assert!(!motion.matches(&request));
    }
}

fn inventory() -> Vec<DisplayChoice> {
    [("2", "DISPLAY7", 7), ("9", "DISPLAY3", 3)]
        .map(|(output, label, number)| DisplayChoice {
            endpoint: Display::parse("3", output, "0x2704", "00000000:00016E4E", label).unwrap(),
            number,
            width: 2560,
            height: 1440,
        })
        .into()
}

#[test]
fn inventory_exposes_only_dimensions_and_numbers_and_is_consumed_once() {
    let live = live(Role::Host);
    let mut desktop = package(&live);
    let scan = |desktop: &mut Desktop| {
        desktop
            .start(
                Action::List,
                &live.owner,
                |_| "paired",
                |job, _| {
                    let Job::List(path, pin, adapter) = job else {
                        panic!()
                    };
                    assert_eq!(adapter, 3);
                    assert_eq!(path, std::env::temp_dir().join("video-share.exe"));
                    assert_eq!(pin, [0xcd; 32]);
                    Ok(Output::Inventory(inventory()))
                },
            )
            .unwrap();
        assert_eq!(
            finish(desktop),
            DesktopReply::Listed(vec![[7, 2560, 1440], [3, 2560, 1440]])
        );
    };
    scan(&mut desktop);
    desktop.forget_displays();
    assert!(
        desktop
            .command("desktop_trial_0", &live, false, |_| panic!())
            .is_none()
    );
    scan(&mut desktop);
    assert!(
        desktop
            .command("desktop_session_2", &live, false, |_| panic!())
            .is_none()
    );
    scan(&mut desktop);
    desktop
        .start(
            Action::parse("desktop_session_1", Role::Host).unwrap(),
            &live.owner,
            |_| "paired",
            |job, _| {
                let Job::Share(
                    share,
                    Selection {
                        collect: false,
                        length,
                        settings,
                    },
                ) = job
                else {
                    panic!()
                };
                assert_eq!(settings.profile(), Profile::P1080);
                assert_eq!(settings.override_mbps(), None);
                assert_eq!(length, ShareLength::UpTo65Minutes);
                assert!(matches!(share.endpoint, Endpoint::Host(_)));
                assert_eq!(
                    share.executable,
                    std::env::temp_dir().join("video-share.exe")
                );
                assert_eq!(share.expected_sha256, [0xcd; 32]);
                // Exercise the real Share boundary, already stopped before approval.
                assert_eq!(
                    share.run_window(length, || true).unwrap_err(),
                    Failure::Cancelled
                );
                Err(Failure::Timeout(Stage::Connection))
            },
        )
        .unwrap();
    assert_eq!(
        finish(&mut desktop),
        DesktopReply::Failed("timeout", "connection")
    );
    assert!(
        desktop
            .command("desktop_trial_1", &live, false, |_| panic!())
            .is_none()
    );
}

#[test]
fn dedicated_profiles_require_the_exact_selected_source_and_never_reuse_it_for_fallback() {
    let live = live(Role::Host);
    let mut desktop = package(&live);
    for name in [
        "1440",
        "1440_120",
        "1600_120",
        "1800_120",
        "b120_1440",
        "b240_1800_120",
    ] {
        let start = format!("desktop_{name}_trial_0");
        for (width, height) in [
            (1920, 1080),
            (2560, 1080),
            (1920, 1440),
            (2880, 1600),
            (2880, 1800),
        ] {
            let mut choices = inventory();
            choices[0].width = width;
            choices[0].height = height;
            desktop.phase = Phase::Ready(choices);
            // The second display is eligible. Never remap the chosen ordinal.
            assert!(
                desktop
                    .command(&start, &live, false, |_| panic!())
                    .is_none()
            );
            assert!(!desktop.busy());
            assert!(
                desktop
                    .command("desktop_trial_0", &live, false, |_| panic!())
                    .is_none()
            );
        }
    }
}

#[test]
fn all_profiles_bind_the_picked_display_or_laptop_adapter_to_fixed_helpers() {
    let matrix: Vec<serde_json::Value> = serde_json::from_str(include_str!(
        "../../../../../../tests/fixtures/desktop-profiles.json"
    ))
    .unwrap();
    let profiles = [
        (Profile::P1080, "", 0xcd, 0xab, (1080, 60)),
        (Profile::P1440, "-1440", 0xef, 0x89, (1440, 60)),
        (Profile::H1440, "-1440-120", 0x10, 0x11, (1440, 120)),
        (Profile::H1600, "-1600-120", 0x20, 0x21, (1600, 120)),
        (Profile::H1800, "-1800-120", 0x30, 0x31, (1800, 120)),
    ];
    for role in [Role::Host, Role::Laptop] {
        let live = live(role);
        let mut desktop = package(&live);
        for profile in profiles {
            exercise_profile(role, &mut desktop, &live, &matrix, profile);
        }
    }
}

type ProfileCase = (Profile, &'static str, u8, u8, (u32, u32));

fn exercise_profile(
    role: Role,
    desktop: &mut Desktop,
    live: &Live,
    matrix: &[serde_json::Value],
    (profile, suffix, host, laptop, format): ProfileCase,
) {
    assert_eq!(profile.height_and_fps(), format);
    let row = matrix.iter().find(|row| row["suffix"] == suffix).unwrap();
    assert_eq!(row["height"], format.0);
    assert_eq!(row["fps"], format.1);
    assert_eq!(row["host"], format!("video-share{suffix}.exe"));
    assert_eq!(row["laptop"], format!("video-decode{suffix}.exe"));
    let variants = [("", None), ("_b120", Some(120)), ("_b240", Some(240))];
    let modes = [
        ("trial", ShareLength::Trial),
        ("session", ShareLength::UpTo65Minutes),
    ];
    for ((prefix, mbps), (mode, expected)) in variants
        .into_iter()
        .flat_map(|variant| modes.into_iter().map(move |mode| (variant, mode)))
    {
        let expected_mbps = mbps.unwrap_or(u32::try_from(row["mbps"].as_u64().unwrap()).unwrap());
        let (index, program, pin) = match role {
            Role::Host => {
                let mut choices = inventory();
                choices[0].width = 1920;
                choices[0].height = 1080;
                desktop.phase = Phase::Ready(choices);
                (1, "video-share", host)
            }
            Role::Laptop => (0, "video-decode", laptop),
        };
        let command = format!("desktop{prefix}{}_{mode}_{index}", suffix.replace('-', "_"));
        let start = Action::parse(&command, role).unwrap();
        desktop
                        .start(
                            start,
                            &live.owner,
                            |_| "paired",
                            move |job, _| {
                                let Job::Share(share, selected) = &job else {
                                    panic!()
                                };
                                assert_eq!(selected.length, expected);
                                assert_eq!(selected.settings.profile(), profile);
                                assert_eq!(selected.settings.override_mbps(), mbps);
                                assert_eq!(selected.settings.height_and_fps(), format);
                                assert_eq!(selected.settings.mbps(), expected_mbps);
                                match role {
                                    Role::Host => {
                                        assert!(matches!(share.endpoint, Endpoint::Host(_)))
                                    }
                                    Role::Laptop => {
                                        assert!(matches!(share.endpoint, Endpoint::Laptop(3)))
                                    }
                                }
                                assert_eq!(
                                    share.executable,
                                    std::env::temp_dir().join(format!("{program}{suffix}.exe"))
                                );
                                assert_eq!(share.expected_sha256, [pin; 32]);
                                // Exercise the real dispatch with Stop set before any approval.
                                assert!(matches!(
                                    job.execute(&AtomicBool::new(true)),
                                    Ok(Output::Result(DesktopReply::State("cancelled"), history)) if history.observed == 0 && history.events.is_empty()
                                ));
                                Err(match role {
                                    Role::Host => Failure::At(Stage::Connection),
                                    Role::Laptop => Failure::ViewerClosed,
                                })
                            },
                        )
                        .unwrap();
        if role == Role::Laptop {
            assert_eq!(finish(desktop), DesktopReply::State("viewer"));
        } else {
            assert_eq!(
                finish(desktop),
                DesktopReply::Failed("failed", "connection")
            );
            assert!(
                desktop
                    .command("desktop_session_1", live, false, |_| panic!())
                    .is_none()
            );
        }
    }
}

#[test]
fn empty_inventory_and_failed_scan_are_distinct() {
    let live = live(Role::Host);
    let mut desktop = package(&live);
    for (outcome, reply) in [
        (Ok(Output::Inventory(vec![])), DesktopReply::Listed(vec![])),
        (
            Err(Failure::At(Stage::Setup)),
            DesktopReply::State("list_failed"),
        ),
        (
            Err(Failure::Timeout(Stage::Setup)),
            DesktopReply::State("list_failed"),
        ),
    ] {
        desktop
            .start(Action::List, &live.owner, |_| "paired", move |_, _| outcome)
            .unwrap();
        assert_eq!(finish(&mut desktop), reply);
        assert!(
            desktop
                .command("desktop_trial_0", &live, false, |_| panic!())
                .is_none()
        );
    }
}

#[test]
fn stop_discards_unreaped_inventory_but_never_masks_uncertain_cleanup() {
    let live = live(Role::Host);
    for clean in [true, false] {
        let mut desktop = package(&live);
        let (entered, started) = std::sync::mpsc::sync_channel(0);
        desktop
            .start(
                Action::List,
                &live.owner,
                |_| "paired",
                move |_, _| {
                    entered.send(()).unwrap();
                    if clean {
                        Ok(Output::Inventory(inventory()))
                    } else {
                        Err(Failure::Cleanup)
                    }
                },
            )
            .unwrap();
        started.recv_timeout(Duration::from_secs(5)).unwrap();
        assert_eq!(
            desktop.command("desktop_stop", &live, false, |_| panic!()),
            Some((DesktopReply::State("stopping"), None))
        );
        if clean {
            assert_eq!(finish(&mut desktop), DesktopReply::State("cancelled"));
            assert!(
                desktop
                    .command("desktop_trial_0", &live, false, |_| panic!())
                    .is_none()
            );
        } else {
            assert_eq!(finish(&mut desktop), DesktopReply::State("cleanup"));
        }
    }
}

#[test]
fn high_rate_rechecks_pairing_before_either_role_can_launch() {
    for role in [Role::Host, Role::Laptop] {
        let live = live(role);
        let mut desktop = package(&live);
        if role == Role::Host {
            desktop.phase = Phase::Ready(inventory());
        }
        let start = Action::parse("desktop_1800_120_session_0", role).unwrap();
        desktop
            .start(start, &live.owner, |_| "review", |_, _| panic!())
            .unwrap();
        assert_eq!(
            finish(&mut desktop),
            DesktopReply::Failed("failed", "approval")
        );
        if role == Role::Host {
            assert!(
                desktop
                    .command("desktop_1440_120_trial_0", &live, false, |_| panic!())
                    .is_none()
            );
        }
    }
}

#[test]
fn host_share_preserves_the_discovery_port_conflict_result() {
    let live = live(Role::Host);
    let mut desktop = package(&live);
    desktop.phase = Phase::Ready(inventory());
    desktop
        .start(
            Action::parse("desktop_1440_120_session_0", Role::Host).unwrap(),
            &live.owner,
            |_| "paired",
            |_, _| Err(Failure::HostDiscoveryPortInUse),
        )
        .unwrap();
    assert_eq!(
        finish(&mut desktop),
        DesktopReply::Failed("failed", "host_discovery_port_in_use")
    );
}

#[test]
fn successful_reports_count_distinct_pictures_skips_and_local_paints_separately() {
    let report = || Report {
        preset: Preset::Balanced,
        presenter: Presenter::Reference,
        saved: false,
        presentation_stats: None,
        gpu_misses: None,
        engine_activity: None,
        tcp_rtt_us: None,
        retransmitted_bytes: None,
        timing: Timing {
            laptop_hz: 1_000_000,
            host_hz: 1_000_000,
            probes: vec![],
        },
        frames: [0, 4, 5]
            .map(|tick| Frame {
                tick,
                source_us: 0,
                encoded_us: 0,
                bytes: tick + 1,
                decoded_us: Some(1),
                paint_us: (tick != 4).then_some(2),
            })
            .into(),
    };
    let elapsed = Duration::from_millis(28_321);
    let transport = TransportMeasurements::default();
    let mut host = (
        (1, None, None, None),
        None,
        Some((1, 0, 0, 0, 0)),
        None,
        None,
        None,
        None,
        None,
        None,
        None,
        None,
        None,
    );
    let mut single = report();
    single.frames.truncate(1);
    assert_eq!(
        counts(
            Role::Host,
            Profile::H1440,
            ShareLength::Trial,
            CompletedAttempt {
                report: single,
                elapsed,
                transport: &transport
            },
        )
        .into_v1(),
        (15, 1, 1799, None, 28_321, 1, 0, host)
    );
    host.0.3 = Some(4);
    let mut laptop = host;
    laptop.0.1 = Some(1);
    laptop.6 = Some((2, 1, 1, 1, 0));
    laptop.7 = Some((1, 0, 0, 0, 5));
    assert_eq!(
        counts(
            Role::Host,
            Profile::P1080,
            ShareLength::Trial,
            CompletedAttempt {
                report: report(),
                elapsed,
                transport: &transport
            },
        )
        .into_v1(),
        (15, 3, 897, None, 28_321, 12, 3, host)
    );
    assert_eq!(
        counts(
            Role::Laptop,
            Profile::P1440,
            ShareLength::UpTo65Minutes,
            CompletedAttempt {
                report: report(),
                elapsed,
                transport: &transport
            },
        )
        .into_v1(),
        (3900, 3, 233997, Some(2), 28_321, 12, 3, laptop)
    );
    for profile in [Profile::H1440, Profile::H1600, Profile::H1800] {
        assert_eq!(
            counts(
                Role::Host,
                profile,
                ShareLength::Trial,
                CompletedAttempt {
                    report: report(),
                    elapsed,
                    transport: &transport
                },
            )
            .into_v1(),
            (15, 3, 1797, None, 28_321, 12, 3, host)
        );
        assert_eq!(
            counts(
                Role::Laptop,
                profile,
                ShareLength::UpTo65Minutes,
                CompletedAttempt {
                    report: report(),
                    elapsed,
                    transport: &transport
                },
            )
            .into_v1(),
            (3900, 3, 467997, Some(2), 28_321, 12, 3, laptop)
        );
    }
}

#[test]
fn desktop_stages_match_picture_probes_and_exclude_refreshes_from_capture_latency() {
    use stream_io_native_session::live::Probe;
    // Independent clock rates and epochs. The first two exchanges overlap.
    let probe = |send: u64, ack: u64, receive: u64| Probe {
        h1: send * 2,
        h4: ack * 2,
        c2: (receive + 10_000) * 3,
        c3: (receive + 10_001) * 3,
    };
    let frame = |tick, source_us, encoded_us, decoded_us, paint_us| Frame {
        tick,
        source_us,
        encoded_us,
        bytes: 42,
        decoded_us: Some(decoded_us),
        paint_us,
    };
    let mut report = Report {
        preset: Preset::Balanced,
        presenter: Presenter::Reference,
        saved: false,
        presentation_stats: None,
        gpu_misses: None,
        engine_activity: None,
        tcp_rtt_us: None,
        retransmitted_bytes: None,
        timing: Timing {
            laptop_hz: 3_000_000,
            host_hz: 2_000_000,
            probes: vec![
                probe(1, 100, 10),
                probe(200, 400, 200),
                probe(300, 410, 300),
                probe(700, 735, 500),
                probe(800, 900, 800),
                probe(950, 1000, 900),
            ],
        },
        frames: vec![
            frame(0, 120, 130, 10230, Some(10250)),
            frame(3, 120, 295, 10399, None),
            frame(7, 500, 610, 10520, Some(10700)),
        ],
    };
    assert_eq!(
        metrics::capture_gaps(Role::Laptop, &report),
        (Some((1, 450, 450, 450, 7)), Some(450))
    );
    assert_eq!(metrics::capture_gaps(Role::Host, &report), (None, None));
    let transport = TransportMeasurements::default();
    let stages = metrics::desktop(Role::Laptop, &report, true, &transport, Some(7));
    assert_eq!(
        (
            stages.acquisitions,
            stages.acquisition_paints,
            stages.handoff,
            stages.skip_end
        ),
        (2, Some(2), Some((3, 1, 1, 1, 0)), Some(7))
    );
    assert_eq!(stages.active, Some(535));
    assert_eq!(stages.source, Some((2, 110, 110, 110, 7)));
    assert_eq!(stages.queued, Some((3, 90, 90, 90, 7)));
    assert_eq!(stages.exchange, Some((3, 200, 200, 200, 0)));
    assert_eq!(stages.decode, Some((3, 99, 99, 99, 3)));
    assert_eq!(stages.paint, Some((2, 180, 180, 180, 7)));
    assert_eq!(stages.gap, Some((1, 450, 450, 450, 7)));

    // A one-microsecond inversion within the clock conversion tolerance
    // should remove one sample, not create a zero or discard the stage.
    report.frames[1].encoded_us = 301;
    let inverted = metrics::desktop(Role::Host, &report, true, &transport, Some(7));
    assert_eq!(inverted.queued, Some((2, 90, 90, 90, 7)));
    assert_eq!(inverted.exchange, stages.exchange);
    assert_eq!(
        (inverted.decode, inverted.paint, inverted.gap),
        (None, None, None)
    );

    // Serial profiles reject overlapping probes. Independent codec
    // intervals remain available even if the probe join is incomplete.
    assert_eq!(
        metrics::desktop(Role::Host, &report, false, &transport, Some(7)).active,
        None
    );
    report.frames[0].paint_us = None;
    report.frames[1].paint_us = Some(10400);
    let refreshed = metrics::desktop(Role::Laptop, &report, true, &transport, Some(7));
    assert_eq!(refreshed.acquisition_paints, Some(1));
    assert_eq!(metrics::capture_gaps(Role::Laptop, &report), (None, None));
    assert_eq!(refreshed.gap, Some((1, 300, 300, 300, 7)));
    report.timing.probes.remove(2);
    let partial = metrics::desktop(Role::Laptop, &report, true, &transport, Some(7));
    assert_eq!(
        (
            partial.active,
            partial.queued,
            partial.exchange,
            partial.decode
        ),
        (None, None, None, None)
    );
    assert_eq!(
        (partial.source, partial.paint, partial.gap),
        (refreshed.source, refreshed.paint, refreshed.gap)
    );
}

#[test]
fn full_desktop_window_keeps_large_payload_and_all_gap_samples() {
    use stream_io_native_session::live::Probe;
    let length = ShareLength::UpTo65Minutes;
    let n = length.ticks_120();
    let mut frames = Vec::with_capacity(n as usize);
    let probe = |h1| Probe {
        h1,
        h4: h1 + 1_500,
        c2: h1 + 500,
        c3: h1 + 700,
    };
    let mut probes = vec![probe(0)];
    for tick in 0..n {
        let start = 10_000 + u64::from(tick) * 1_000_000 / 120;
        let encoded_us = start + 1_000 + u64::from(tick % 113);
        frames.push(Frame {
            tick,
            source_us: start,
            encoded_us,
            bytes: 125_000,
            decoded_us: Some(start + 4_000),
            paint_us: Some(start + 6_000),
        });
        probes.push(probe(start + 2_000));
    }
    probes.extend([probe(3_900_010_000), probe(3_900_012_000)]);
    let report = Report {
        preset: Preset::Balanced,
        presenter: Presenter::Reference,
        saved: false,
        presentation_stats: None,
        gpu_misses: None,
        engine_activity: None,
        tcp_rtt_us: Some(125),
        retransmitted_bytes: Some(0),
        timing: Timing {
            laptop_hz: 1_000_000,
            host_hz: 1_000_000,
            probes,
        },
        frames,
    };
    let transport = TransportMeasurements::default();
    let start = Instant::now();
    let result = counts(
        Role::Laptop,
        Profile::H1440,
        length,
        CompletedAttempt {
            report,
            elapsed: Duration::from_secs(3901),
            transport: &transport,
        },
    );
    eprintln!(
        "synthetic desktop summary ({} pictures): {:?}",
        n,
        start.elapsed()
    );
    assert_eq!(result.payload_bytes, 58_500_000_000);
    let metrics = result.metrics;
    assert_eq!(metrics.acquisitions, 468_000);
    assert_eq!(metrics.acquisition_paints, Some(468_000));
    assert_eq!(metrics.skip_end, None);
    assert_eq!(metrics.gap, Some((467_999, 8334, 8334, 8334, 3)));
    assert_eq!(
        (metrics.tcp_rtt_us, metrics.retransmitted_bytes),
        (Some(125), Some(0))
    );
}

#[test]
fn recorded_cleanup_survives_stop_and_closes_the_worker() {
    let live = live(Role::Laptop);
    let mut desktop = package(&live);
    let (sent, ready) = std::sync::mpsc::channel();
    desktop
        .start(
            Action::parse("desktop_trial_0", Role::Laptop).unwrap(),
            &live.owner,
            |_| "paired",
            move |_, _| {
                sent.send(()).unwrap();
                let history = History {
                    observed: 1,
                    summary: (0, 0, 0, 0, 0, 0, 0),
                    events: vec![(13, 0, 100, 0)],
                    capture_gap: None,
                    paint_span_us: None,
                    maxima: vec![(13, 0, 100, 0)],
                    collection: None,
                };
                Ok(Output::Result(
                    failed(Failure::Cleanup, false),
                    Box::new(history),
                ))
            },
        )
        .unwrap();
    ready.recv_timeout(Duration::from_secs(5)).unwrap();
    assert_eq!(
        desktop.command("desktop_stop", &live, false, |_| panic!()),
        Some((DesktopReply::State("stopping"), None))
    );
    let until = Instant::now() + Duration::from_secs(5);
    while desktop.busy() {
        let (reply, history) = desktop.poll();
        if !desktop.busy() {
            assert_eq!(reply, DesktopReply::State("cleanup"));
            assert_eq!(history.unwrap().events, [(13, 0, 100, 0)]);
        }
        assert!(Instant::now() < until);
        thread::yield_now();
    }
    assert_eq!(
        desktop.command("desktop_trial_0", &live, false, |_| panic!()),
        Some((DesktopReply::State("cleanup"), None))
    );
}

#[test]
fn series_commands_are_role_scoped_and_never_grant_a_different_display() {
    for name in ["desktop_test_60", "desktop_test_120"] {
        assert!(matches!(
            Action::parse(name, Role::Laptop),
            Some(Action::Test(0, Some(_)))
        ));
        assert!(Action::parse(name, Role::Host).is_none());
    }
    for bad in [
        "desktop_allow_16",
        "desktop_allow_01",
        "desktop_test_240",
        "desktop_test_60_session",
        "desktop_allow_0_session",
    ] {
        for role in [Role::Host, Role::Laptop] {
            assert!(Action::parse(bad, role).is_none());
        }
    }
    assert!(Action::parse("desktop_allow_0", Role::Laptop).is_none());
    let live = live(Role::Host);
    let mut desktop = package(&live);
    let mut displays = inventory();
    displays[0].width = 1920;
    desktop.phase = Phase::Ready(displays);
    for command in ["desktop_allow_0", "desktop_allow_1"] {
        assert!(
            desktop
                .start(
                    Action::parse(command, Role::Host).unwrap(),
                    &live.owner,
                    |_| "paired",
                    |_, _| panic!()
                )
                .is_none()
        );
    }
    desktop.phase = Phase::Ready(inventory());
    desktop
        .start(
            Action::parse("desktop_allow_1", Role::Host).unwrap(),
            &live.owner,
            |_| "paired",
            |job, _| {
                let Job::Series(share, None, _, _) = job else {
                    panic!()
                };
                assert!(matches!(share.endpoint,Endpoint::Host(d) if d==inventory()[1].endpoint));
                assert_eq!(share.expected_sha256, [0x10; 32]);
                Err(Failure::Cancelled)
            },
        )
        .unwrap();
    assert_eq!(finish(&mut desktop), DesktopReply::State("cancelled"));
}

#[test]
fn history_serialization_preserves_v1_positions() {
    let history = History {
        observed: 1,
        summary: (2, 3, 4, 5, 6, 7, 8),
        events: vec![(9, 10, 11, 12)],
        capture_gap: Some((13, 14, 15, 16, 17)),
        paint_span_us: Some(18),
        maxima: vec![(19, 20, 21, 22)],
        collection: Some("complete"),
    };
    assert_eq!(
        serde_json::to_value(history).unwrap(),
        serde_json::json!([
            1,
            [2, 3, 4, 5, 6, 7, 8],
            [[9, 10, 11, 12]],
            [13, 14, 15, 16, 17],
            18,
            [[19, 20, 21, 22]],
            "complete"
        ])
    );
}

#[test]
fn shared_command_cases_cover_roles_and_worker_states() {
    let cases: Vec<serde_json::Value> = serde_json::from_str(include_str!(
        "../../../../../../tests/fixtures/desktop-commands.json"
    ))
    .unwrap();
    for case in cases {
        let name = case["name"].as_str().unwrap();
        let role = match case["role"].as_str().unwrap() {
            "host" => Role::Host,
            "laptop" => Role::Laptop,
            other => panic!("unknown role: {other}"),
        };
        let command = case["command"].as_str().unwrap();
        let state = case["state"].as_str().unwrap();
        let live = live(role);
        let mut desktop = package(&live);
        let managing = match state {
            "ready" => false,
            "managing" => true,
            "cleanup" => {
                desktop.phase = Phase::Cleanup;
                false
            }
            other => panic!("unknown state: {other}"),
        };
        assert_eq!(
            Action::parse(command, role).is_some(),
            case["parsed"],
            "{name}"
        );
        let response = desktop.command(command, &live, managing, |_| panic!("unexpected worker"));
        let actual = response.map(|(reply, history)| match reply {
            DesktopReply::State(label) => {
                serde_json::to_value(crate::desktop_state_reply(label, history)).unwrap()
            }
            other => panic!("unexpected reply for {name}: {other:?}"),
        });
        assert_eq!(
            actual.unwrap_or(serde_json::Value::Null),
            case["reply"],
            "{name}"
        );
    }
}

#[path = "desktop_transition_tests.rs"]
mod transitions;
