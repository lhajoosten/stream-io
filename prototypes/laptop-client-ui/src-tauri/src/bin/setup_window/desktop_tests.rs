use super::super::{Presenter, Preset, tests::args};
use super::*;
use stream_io_native_session::live::{Display, Frame, Timing};

fn live(role: Role) -> Live {
    let owner = Owner::parse(args(role).into_iter().skip(1), false).unwrap();
    Live {
        owner,
        state: State::Ready,
    }
}

impl Desktop {
    pub(in super::super) fn mock(owner: &Owner) -> Self {
        Self::package(
            owner,
            &std::env::temp_dir().join("stream-io-setup-window.exe"),
            Pins {
                motion_host: &"AB".repeat(32),
                host: &"CD".repeat(32),
                laptop: &"AB".repeat(32),
                host_1440: &"EF".repeat(32),
                laptop_1440: &"89".repeat(32),
            },
        )
        .unwrap()
    }
}

fn package(live: &Live) -> Desktop {
    Desktop::mock(&live.owner)
}

fn finish(worker: &mut Desktop) -> DesktopReply {
    let deadline = Instant::now() + Duration::from_secs(5);
    while worker.busy() {
        let reply = worker.poll();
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
    let pins = Pins {
        motion_host: &"AB".repeat(32),
        host: &"CD".repeat(32),
        laptop: &"AB".repeat(32),
        host_1440: &"EF".repeat(32),
        laptop_1440: &"89".repeat(32),
    };
    for role in [Role::Host, Role::Laptop] {
        let mut live = live(role);
        for bad in ["", "AA", &"GG".repeat(32), &"+1".repeat(32)] {
            for invalid in [
                Pins {
                    motion_host: bad,
                    ..pins
                },
                Pins { host: bad, ..pins },
                Pins {
                    laptop: bad,
                    ..pins
                },
                Pins {
                    host_1440: bad,
                    ..pins
                },
                Pins {
                    laptop_1440: bad,
                    ..pins
                },
            ] {
                assert!(Desktop::package(&live.owner, &window, invalid).is_none());
            }
        }
        for repeated in [
            Pins {
                host_1440: pins.host,
                ..pins
            },
            Pins {
                laptop_1440: pins.laptop,
                ..pins
            },
            Pins {
                motion_host: pins.host,
                ..pins
            },
        ] {
            assert!(Desktop::package(&live.owner, &window, repeated).is_none());
        }
        assert!(Desktop::package(&live.owner, &window.with_file_name("other.exe"), pins).is_none());
        live.owner.pin = [0x12; 32];
        assert!(Desktop::package(&live.owner, &window, pins).is_none());
        live.owner.pin = [0xab; 32];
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
            "desktop_saved",
            "desktop_retry",
            "desktop_trial_1_d3d11",
            "desktop_status()",
            "desktop_stop_0",
        ] {
            assert!(desktop.command(bad, &live, false, |_| panic!()).is_none());
        }
        if role == Role::Laptop {
            for bad in [
                "desktop_list",
                "desktop_trial_1",
                "desktop_session_15",
                "desktop_1440_trial_1",
                "desktop_1440_session_15",
            ] {
                assert!(desktop.command(bad, &live, false, |_| panic!()).is_none());
            }
        } else {
            assert!(
                desktop
                    .command("desktop_trial_0", &live, false, |_| panic!())
                    .is_none()
            );
        }
        live.owner.executable = window
            .parent()
            .unwrap()
            .join("other")
            .join(live.owner.executable.file_name().unwrap());
        assert!(Desktop::package(&live.owner, &window, pins).is_none());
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
                let Job::Share(share, length, Resolution::P1080) = job else {
                    panic!()
                };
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
fn host_1440_requires_exact_selected_source_and_never_reuses_it_for_fallback() {
    let live = live(Role::Host);
    let mut desktop = package(&live);
    for (width, height) in [(1920, 1080), (2560, 1080), (1920, 1440)] {
        let mut choices = inventory();
        choices[0].width = width;
        choices[0].height = height;
        desktop.phase = Phase::Ready(choices);
        // Even though the other display could be shared at 1440p, the
        // selected ordinal cannot be remapped or silently scaled up.
        assert!(
            desktop
                .command("desktop_1440_trial_0", &live, false, |_| panic!())
                .is_none()
        );
        assert!(!desktop.busy());
        assert!(
            desktop
                .command("desktop_trial_0", &live, false, |_| panic!())
                .is_none()
        );
    }

    for (command, expected) in [
        ("desktop_1440_trial_1", ShareLength::Trial),
        ("desktop_1440_session_1", ShareLength::UpTo65Minutes),
    ] {
        let mut choices = inventory();
        choices[0].width = 1920;
        choices[0].height = 1080;
        desktop.phase = Phase::Ready(choices);
        let start = Action::parse(command, Role::Host).unwrap();
        desktop
            .start(
                start,
                &live.owner,
                |_| "paired",
                move |job, _| {
                    let Job::Share(share, length, Resolution::P1440) = &job else {
                        panic!()
                    };
                    assert_eq!(*length, expected);
                    assert!(matches!(share.endpoint, Endpoint::Host(_)));
                    assert_eq!(
                        share.executable,
                        std::env::temp_dir().join("video-share-1440.exe")
                    );
                    assert_eq!(share.expected_sha256, [0xef; 32]);
                    // Exercise the real dispatch with Stop set before any approval.
                    assert!(matches!(
                        job.execute(&AtomicBool::new(true)),
                        Err(Failure::Cancelled)
                    ));
                    Err(Failure::At(Stage::Connection))
                },
            )
            .unwrap();
        assert_eq!(
            finish(&mut desktop),
            DesktopReply::Failed("failed", "connection")
        );
        assert!(
            desktop
                .command("desktop_session_1", &live, false, |_| panic!())
                .is_none()
        );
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
            Some(DesktopReply::State("stopping"))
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
fn decoder_uses_fixed_pin_selected_adapter_and_explicit_duration_on_every_run() {
    let live = live(Role::Laptop);
    let mut desktop = package(&live);
    for (action, expected, profile) in [
        ("desktop_trial_0", ShareLength::Trial, Resolution::P1080),
        (
            "desktop_session_0",
            ShareLength::UpTo65Minutes,
            Resolution::P1080,
        ),
        (
            "desktop_1440_trial_0",
            ShareLength::Trial,
            Resolution::P1440,
        ),
        (
            "desktop_1440_session_0",
            ShareLength::UpTo65Minutes,
            Resolution::P1440,
        ),
    ] {
        desktop
            .start(
                Action::parse(action, Role::Laptop).unwrap(),
                &live.owner,
                |_| "paired",
                move |job, _| {
                    let Job::Share(share, length, resolution) = job else {
                        panic!()
                    };
                    assert_eq!(length, expected);
                    assert_eq!(resolution, profile);
                    assert!(matches!(share.endpoint, Endpoint::Laptop(3)));
                    let (name, pin) = match profile {
                        Resolution::P1080 => ("video-decode.exe", [0xab; 32]),
                        Resolution::P1440 => ("video-decode-1440.exe", [0x89; 32]),
                    };
                    assert_eq!(share.executable, std::env::temp_dir().join(name));
                    assert_eq!(share.expected_sha256, pin);
                    Err(Failure::ViewerClosed)
                },
            )
            .unwrap();
        assert_eq!(finish(&mut desktop), DesktopReply::State("viewer"));
    }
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
        frames: [2, 4, 5]
            .map(|tick| Frame {
                tick,
                source_us: 0,
                encoded_us: 0,
                bytes: 1,
                decoded_us: Some(1),
                paint_us: (tick != 4).then_some(2),
            })
            .into(),
    };
    let elapsed = Duration::from_millis(28_321);
    assert_eq!(
        counts(Role::Host, ShareLength::Trial, report(), elapsed),
        (15, 3, 897, None, 28_321)
    );
    assert_eq!(
        counts(Role::Laptop, ShareLength::UpTo65Minutes, report(), elapsed),
        (3900, 3, 233997, Some(2), 28_321)
    );
}
