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
