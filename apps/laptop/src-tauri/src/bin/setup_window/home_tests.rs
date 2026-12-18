use super::super::{Controller, Presenter, tests::args};
use super::*;
use std::{
    ffi::OsString,
    sync::mpsc,
    time::{Duration, Instant},
};

const TIMEOUT: Duration = Duration::from_secs(5);

fn launch(role: Role) -> Vec<OsString> {
    let mut launch = args(role);
    launch[0] = "--home".into();
    launch[2] = "0".into();
    launch
}

fn home(role: Role) -> Home {
    let Controller::Home(home) = Controller::new(launch(role).into_iter()) else {
        panic!()
    };
    home
}

fn pairing(home: &mut Home, action: &str, status: fn(Role) -> &'static str) -> &'static str {
    let Some(Reply::Home(reply)) = home.dispatch(action, status, |_| panic!()) else {
        panic!()
    };
    reply
}

fn wait_until(mut done: impl FnMut() -> bool) {
    let deadline = Instant::now() + TIMEOUT;
    while !done() {
        assert!(Instant::now() < deadline);
        thread::yield_now();
    }
}

#[test]
fn only_exact_home_launch_exposes_pairing() {
    for (role, label) in [(Role::Host, "host"), (Role::Laptop, "laptop")] {
        let mut controller = Controller::new(launch(role).into_iter());
        assert_eq!(controller.title(), "Stream I/O");
        assert_eq!(
            controller.initialization(),
            format!("window.__SETUP_LIVE__ = '{label}'; window.__STREAM_HOME__ = true;")
        );
        assert!(controller.command("setup_start").is_none());
        for mut other in [
            Controller::new(args(role).into_iter()),
            Controller::new(std::iter::empty()),
        ] {
            assert!(!other.initialization().contains("__STREAM_HOME__"));
            for action in ["home_manage", "home_status", "home_adapter_0"] {
                assert!(other.command(action).is_none());
            }
        }
    }
    for (index, bad) in [
        (1, "both"),
        (2, "00"),
        (2, "1"),
        (2, "+0"),
        (3, "video-encode.exe"),
        (4, "bad"),
        (5, "--approve-once"),
    ] {
        let mut launch = launch(Role::Host);
        if index == launch.len() {
            launch.push(bad.into());
        } else {
            launch[index] = bad.into();
        }
        let mut invalid = Controller::new(launch.into_iter());
        assert!(matches!(invalid, Controller::Invalid));
        assert!(invalid.command("home_manage").is_none());
        assert!(invalid.command("live_balanced").is_none());
    }
}

#[test]
fn only_canonical_adapters_on_current_pair_keep_the_fixed_trial() {
    let mut home = home(Role::Laptop);
    assert_eq!(home.live.owner.adapter, 0);
    for index in 0..=15 {
        let action = format!("home_adapter_{index}");
        assert_eq!(
            pairing(&mut home, &action, |role| {
                assert!(role == Role::Laptop);
                "paired"
            }),
            "paired"
        );
        let request = home.live.owner.request("live_balanced").unwrap();
        assert_eq!(request.adapter, index);
        assert_eq!(request.presenter, Presenter::Reference);
        assert_eq!(request.expected_sha256, [0xab; 32]);
        assert_eq!(request.executable.as_os_str(), args(Role::Laptop)[3]);
    }
    for action in [
        "home_manage_host",
        "home_status ",
        "home_adapter_",
        "home_adapter_16",
        "home_adapter_256",
        "home_adapter_01",
        "home_adapter_+1",
        "home_adapter_0 ",
        "home_adapter_1_d3d11",
        "home_adapter_１",
    ] {
        assert!(home.dispatch(action, |_| panic!(), |_| panic!()).is_none());
    }
    assert_eq!(
        pairing(&mut home, "home_adapter_0", |_| "unpaired"),
        "unpaired"
    );
    assert_eq!(pairing(&mut home, "home_adapter_0", |_| "review"), "review");
    assert_eq!(
        pairing(&mut home, "home_adapter_0", |_| "unexpected"),
        "unavailable"
    );
    assert_eq!(home.live.owner.adapter, 15);
}

#[test]
fn native_dialog_excludes_trials_and_close_until_joined() {
    let mut home = home(Role::Host);
    let (release, wait) = mpsc::sync_channel(0);
    let caller = thread::current().id();
    assert!(matches!(
        home.dispatch(
            "home_manage",
            |_| panic!(),
            move |role| {
                assert!(role == Role::Host);
                assert_ne!(thread::current().id(), caller);
                wait.recv_timeout(TIMEOUT).unwrap();
            }
        ),
        Some(Reply::Home("busy"))
    ));
    assert!(!home.allow_close());
    for action in ["home_manage", "home_status", "home_adapter_3"] {
        assert_eq!(pairing(&mut home, action, |_| panic!()), "busy");
    }
    for action in ["live_balanced", "live_stop", "live_clear", "live_retry"] {
        assert!(home.dispatch(action, |_| panic!(), |_| panic!()).is_none());
    }
    release.send(()).unwrap();
    wait_until(|| home.manager.as_ref().unwrap().is_finished());
    assert_eq!(pairing(&mut home, "home_manage", |_| panic!()), "busy");
    assert_eq!(pairing(&mut home, "home_status", |_| "paired"), "paired");
    assert!(home.manager.is_none());
    assert!(home.allow_close());
    assert_eq!(
        pairing(&mut home, "home_manage", |_| panic!()),
        "unavailable"
    );
}

#[test]
fn closing_reaps_dialog_without_waiting_for_a_status_poll() {
    let mut home = home(Role::Host);
    assert!(matches!(
        home.dispatch("home_manage", |_| panic!(), |_| ()),
        Some(Reply::Home("busy"))
    ));
    wait_until(|| home.manager.as_ref().unwrap().is_finished());
    assert!(home.allow_close());
    assert!(home.manager.is_none());
    assert_eq!(
        pairing(&mut home, "home_status", |_| "paired"),
        "unavailable"
    );
}

#[test]
fn failed_dialog_disables_launch_until_reopen() {
    let mut home = home(Role::Host);
    assert_eq!(pairing(&mut home, "home_manage", |_| panic!()), "busy");
    wait_until(|| pairing(&mut home, "home_status", |_| panic!()) == "unavailable");
    assert!(matches!(home.live.state, State::Closed));
    assert!(home.allow_close());
}

#[test]
fn pairing_is_rechecked_before_trial_and_frozen_until_clear() {
    let mut home = home(Role::Laptop);
    assert_eq!(pairing(&mut home, "home_adapter_2", |_| "paired"), "paired");
    let (checked, check) = mpsc::sync_channel(1);
    home.dispatch(
        "live_balanced",
        move |role| {
            checked.send(role).unwrap();
            "review"
        },
        |_| panic!(),
    )
    .unwrap();
    wait_until(|| home.live.status().0 != "running");
    assert!(check.try_recv().unwrap() == Role::Laptop);
    assert_eq!(
        home.live.status(),
        ("failed", Some(("approval", "none", None)), None)
    );
    assert_eq!(pairing(&mut home, "home_manage", |_| panic!()), "busy");
    home.command("live_clear").unwrap();
    assert_eq!(home.live.owner.adapter, 2);

    let (release, wait) = mpsc::sync_channel(0);
    home.live.command("live_balanced", move |_, _, stop| {
        wait.recv_timeout(TIMEOUT).unwrap();
        assert!(stop.load(Ordering::Acquire));
        (Err(Failure::Cancelled), Recovery::None)
    });
    for action in ["home_status", "home_adapter_9", "home_manage"] {
        assert_eq!(pairing(&mut home, action, |_| panic!()), "busy");
    }
    assert!(!home.allow_close());
    release.send(()).unwrap();
    wait_until(|| home.live.status().0 == "cancelled");
    assert!(home.allow_close());
}

fn hardware(role: Role) -> Home {
    let mut home = home(role);
    let desktop = Desktop::mock(&home.live.owner);
    home.desktop = Some(Box::new(desktop));
    home
}

fn desktop(home: &mut Home, action: &str) -> DesktopReply {
    let Some(Reply::Desktop(reply, None)) = home.dispatch(action, |_| panic!(), |_| panic!())
    else {
        panic!()
    };
    reply
}

#[test]
fn desktop_requires_hardware_home_and_latest_pairing() {
    for role in [Role::Host, Role::Laptop] {
        for mut other in [
            Controller::new(std::iter::empty()),
            Controller::new(args(role).into_iter()),
            Controller::new(launch(role).into_iter()),
        ] {
            assert!(!other.initialization().contains("__STREAM_DESKTOP__"));
            for action in [
                "desktop_list",
                "desktop_trial_0",
                "desktop_session_0",
                "desktop_1440_trial_0",
                "desktop_1440_session_0",
                "desktop_1440_120_session_0",
                "desktop_1600_120_trial_0",
                "desktop_1800_120_session_0",
                "desktop_b120_trial_0",
                "desktop_b240_1440_120_session_0",
                "desktop_status",
                "desktop_stop",
            ] {
                assert!(other.command(action).is_none());
            }
        }
        let mut home = hardware(role);
        assert!(
            home.initialization()
                .contains("window.__STREAM_DESKTOP__ = true;")
        );
        assert_eq!(pairing(&mut home, "home_status", |_| "paired"), "paired");
        let (action, state) = if role == Role::Host {
            ("desktop_list", "listing")
        } else {
            ("desktop_session_0", "running")
        };
        assert!(
            matches!(home.dispatch(action, |_| "review", |_| panic!()), Some(Reply::Desktop(DesktopReply::State(label), None)) if label == state)
        );
        wait_until(|| match desktop(&mut home, "desktop_status") {
            DesktopReply::State(label) if label == state => false,
            reply => {
                assert_eq!(reply, DesktopReply::Failed("failed", "approval"));
                true
            }
        });
        assert_eq!(
            desktop(&mut home, "desktop_status"),
            DesktopReply::State("idle")
        );
        home.dispatch("home_manage", |_| panic!(), |_| ()).unwrap();
        assert_eq!(desktop(&mut home, action), DesktopReply::State("busy"));
        wait_until(|| pairing(&mut home, "home_status", |_| "paired") == "paired");
        home.dispatch("live_balanced", |_| "unpaired", |_| panic!())
            .unwrap();
        assert_eq!(desktop(&mut home, action), DesktopReply::State("busy"));
        wait_until(|| home.live.status().0 != "running");
        assert_eq!(desktop(&mut home, action), DesktopReply::State("busy"));
        home.command("live_clear").unwrap();
        assert_eq!(
            desktop(&mut home, "desktop_stop"),
            DesktopReply::State("unavailable")
        );
        assert_eq!(
            desktop(&mut home, action),
            DesktopReply::State("unavailable")
        );
    }
}

#[test]
fn desktop_stop_and_close_exclude_every_other_worker_until_join() {
    for (close, start) in [
        (true, "desktop_trial_0"),
        (false, "desktop_1440_session_0"),
        (true, "desktop_1600_120_trial_0"),
        (false, "desktop_1800_120_session_0"),
        (true, "desktop_b120_1440_trial_0"),
        (false, "desktop_b240_1600_120_session_0"),
    ] {
        let mut home = hardware(Role::Laptop);
        let (entered, worker) = mpsc::sync_channel(0);
        let (release, wait) = mpsc::sync_channel(0);
        let caller = thread::current().id();
        home.dispatch(
            start,
            move |role| {
                assert!(role == Role::Laptop);
                assert_ne!(thread::current().id(), caller);
                entered.send(()).unwrap();
                wait.recv_timeout(TIMEOUT).unwrap();
                "review"
            },
            |_| panic!(),
        )
        .unwrap();
        worker.recv_timeout(TIMEOUT).unwrap();
        if close {
            assert!(!home.allow_close());
        } else {
            assert_eq!(
                desktop(&mut home, "desktop_stop"),
                DesktopReply::State("stopping")
            );
        }
        assert_eq!(
            desktop(&mut home, "desktop_status"),
            DesktopReply::State("stopping")
        );
        for action in [
            "desktop_trial_0",
            "desktop_session_0",
            "desktop_1440_trial_0",
            "desktop_1440_session_0",
            "desktop_1440_120_session_0",
            "desktop_1600_120_trial_0",
            "desktop_1800_120_session_0",
        ] {
            assert_eq!(desktop(&mut home, action), DesktopReply::State("busy"));
        }
        for action in ["home_manage", "home_status", "home_adapter_1"] {
            assert_eq!(pairing(&mut home, action, |_| panic!()), "busy");
        }
        for action in ["live_stop", "live_balanced", "live_clear", "live_retry"] {
            assert!(home.command(action).is_none());
        }
        release.send(()).unwrap();
        wait_until(|| match desktop(&mut home, "desktop_status") {
            DesktopReply::State("stopping") => false,
            reply => {
                assert_eq!(reply, DesktopReply::State("cancelled"));
                true
            }
        });
        assert!(home.allow_close());
        assert_eq!(
            desktop(&mut home, "desktop_trial_0"),
            DesktopReply::State("unavailable")
        );
    }
}

#[test]
fn desktop_worker_panic_blocks_pairing_motion_and_desktop_rearm() {
    let mut home = hardware(Role::Host);
    assert_eq!(
        desktop(&mut home, "desktop_list"),
        DesktopReply::State("listing")
    );
    wait_until(|| desktop(&mut home, "desktop_status") == DesktopReply::State("cleanup"));
    for action in ["desktop_list", "desktop_stop", "desktop_status"] {
        assert_eq!(desktop(&mut home, action), DesktopReply::State("cleanup"));
    }
    assert_eq!(
        pairing(&mut home, "home_manage", |_| panic!()),
        "unavailable"
    );
    assert!(
        matches!(home.command("live_balanced"), Some(Reply::Live(reply)) if reply.0 == "halted")
    );
    assert!(home.allow_close());
}

#[test]
fn hardware_motion_repeated_start_uses_one_worker_and_keeps_stop() {
    for role in [Role::Host, Role::Laptop] {
        let mut home = hardware(role);
        let (entered, worker) = mpsc::sync_channel(0);
        let (release, wait) = mpsc::sync_channel(0);
        home.dispatch(
            "live_balanced",
            move |selected| {
                assert!(selected == role);
                entered.send(()).unwrap();
                wait.recv_timeout(TIMEOUT).unwrap();
                "paired"
            },
            |_| panic!(),
        )
        .unwrap();
        worker.recv_timeout(TIMEOUT).unwrap();
        for action in ["live_balanced", "live_high_quality", "live_clear"] {
            assert!(
                matches!(home.dispatch(action, |_| panic!(), |_| panic!()), Some(Reply::Live(reply)) if reply.0 == "running")
            );
        }
        assert!(home.command("live_retry").is_none());
        assert_eq!(pairing(&mut home, "home_manage", |_| panic!()), "busy");
        assert_eq!(
            desktop(&mut home, "desktop_1440_session_0"),
            DesktopReply::State("busy")
        );
        assert!(
            matches!(home.command("live_stop"), Some(Reply::Live(reply)) if reply.0 == "stopping")
        );
        // The real synthetic entry point sees Stop before loading any profile.
        release.send(()).unwrap();
        wait_until(|| home.live.status().0 != "stopping");
        assert_eq!(home.live.status().0, "cancelled");
        assert!(
            matches!(home.dispatch("live_balanced", |_| panic!(), |_| panic!()), Some(Reply::Live(reply)) if reply.0 == "cancelled")
        );
    }
}

#[test]
fn export_only_from_the_idle_hardware_viewer() {
    assert!(matches!(
        hardware(Role::Laptop).command("desktop_export"),
        Some(Reply::Export(Role::Laptop, _))
    ));
    assert!(hardware(Role::Host).command("desktop_export").is_none());
    assert!(home(Role::Laptop).command("desktop_export").is_none());
    assert!(
        hardware(Role::Laptop)
            .command("desktop_export_other")
            .is_none()
    );
}

#[test]
#[cfg(not(windows))]
fn export_requires_installed_pair_storage() {
    let Some(Reply::Export(role, export)) = hardware(Role::Laptop).command("desktop_export") else {
        panic!()
    };
    assert!(export(role).is_err());
}

#[test]
fn offline_host_export_is_role_bound() {
    assert!(matches!(
        hardware(Role::Host).command("desktop_host_export"),
        Some(Reply::Export(Role::Host, _))
    ));
    assert!(
        hardware(Role::Laptop)
            .command("desktop_host_export")
            .is_none()
    );
    assert!(home(Role::Host).command("desktop_host_export").is_none());
}
