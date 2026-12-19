use super::*;

fn row(name: &str) -> serde_json::Value {
    let rows: Vec<serde_json::Value> = serde_json::from_str(include_str!(
        "../../../../../../tests/fixtures/desktop-transitions.json"
    ))
    .unwrap();
    rows.into_iter().find(|row| row["name"] == name).unwrap()
}

fn context(name: &str, live: &Live, action: &str, listing: bool) -> serde_json::Value {
    let case = row(name);
    let role = match live.owner.role {
        Role::Host => "host",
        Role::Laptop => "laptop",
    };
    assert_eq!(case["role"], role, "{name}");
    assert_eq!(case["command"], action, "{name}");
    assert_eq!(case["listing"], listing, "{name}");
    case
}

fn check(name: &str, reply: DesktopReply) {
    let DesktopReply::State(label) = reply else {
        panic!("unexpected reply for {name}: {reply:?}");
    };
    assert_eq!(
        serde_json::to_value(crate::desktop_state_reply(label, None::<Box<History>>)).unwrap(),
        row(name)["reply"],
        "{name}"
    );
}

fn command(desktop: &mut Desktop, live: &Live, name: &str, action: &str, listing: bool) {
    let case = context(name, live, action, listing);
    let (reply, history) = desktop
        .command(case["command"].as_str().unwrap(), live, false, |_| panic!())
        .unwrap();
    assert!(history.is_none());
    check(name, reply);
}

fn launch(desktop: &mut Desktop, live: &Live, name: &str, command: &str, result: Failure) {
    let case = context(name, live, command, false);
    let action = Action::parse(case["command"].as_str().unwrap(), live.owner.role).unwrap();
    let reply = desktop
        .start(action, &live.owner, |_| "paired", move |_, _| Err(result))
        .unwrap();
    check(name, reply);
}

fn completed(desktop: &Desktop) {
    let deadline = Instant::now() + Duration::from_secs(5);
    let Phase::Working(worker) = &desktop.phase else {
        panic!("expected a worker")
    };
    while !worker.handle.is_finished() {
        assert!(Instant::now() < deadline, "worker did not finish");
        thread::yield_now();
    }
}

#[test]
fn stopped_listing_discards_inventory_and_cleanup_blocks_both_host_modes() {
    let live = live(Role::Host);
    for cleanup in [false, true] {
        let mut desktop = package(&live);
        let (entered, started) = std::sync::mpsc::sync_channel(0);
        let case = context("list started", &live, "desktop_list", true);
        let reply = desktop
            .start(
                Action::parse(case["command"].as_str().unwrap(), live.owner.role).unwrap(),
                &live.owner,
                |_| "paired",
                move |_, stop| {
                    entered.send(()).unwrap();
                    let deadline = Instant::now() + Duration::from_secs(5);
                    while !stop.load(Ordering::Acquire) {
                        assert!(Instant::now() < deadline, "Stop was not observed");
                        thread::yield_now();
                    }
                    if cleanup {
                        Err(Failure::Cleanup)
                    } else {
                        Ok(Output::Inventory(inventory()))
                    }
                },
            )
            .unwrap();
        check("list started", reply);
        started.recv_timeout(Duration::from_secs(5)).unwrap();
        command(&mut desktop, &live, "stop listing", "desktop_stop", true);
        completed(&desktop);
        command(
            &mut desktop,
            &live,
            if cleanup {
                "listing cleanup"
            } else {
                "stopped listing"
            },
            "desktop_status",
            true,
        );
        if cleanup {
            command(
                &mut desktop,
                &live,
                "host manual after cleanup",
                "desktop_trial_0",
                false,
            );
            command(
                &mut desktop,
                &live,
                "host series after cleanup",
                "desktop_allow_0",
                false,
            );
        } else {
            for action in ["desktop_trial_0", "desktop_allow_0"] {
                assert!(
                    desktop
                        .command(action, &live, false, |_| panic!())
                        .is_none()
                );
            }
        }
    }
}

#[test]
fn laptop_cleanup_after_either_mode_blocks_manual_and_series_restart() {
    let live = live(Role::Laptop);
    for (start, action, result) in [
        (
            "laptop manual started",
            "desktop_trial_0",
            "laptop manual cleanup",
        ),
        (
            "laptop series started",
            "desktop_test_120",
            "laptop series cleanup",
        ),
    ] {
        let mut desktop = package(&live);
        launch(&mut desktop, &live, start, action, Failure::Cleanup);
        completed(&desktop);
        command(&mut desktop, &live, result, "desktop_status", false);
        command(
            &mut desktop,
            &live,
            "laptop manual after cleanup",
            "desktop_trial_0",
            false,
        );
        command(
            &mut desktop,
            &live,
            "laptop series after cleanup",
            "desktop_test_120",
            false,
        );
    }
}

#[test]
fn stale_host_selection_is_consumed_after_a_fresh_incompatible_scan() {
    let live = live(Role::Host);
    for action in ["desktop_1440_trial_0", "desktop_allow_0"] {
        let mut desktop = package(&live);
        desktop
            .start(
                Action::List,
                &live.owner,
                |_| "paired",
                |_, _| Ok(Output::Inventory(inventory())),
            )
            .unwrap();
        assert!(matches!(finish(&mut desktop), DesktopReply::Listed(_)));
        desktop
            .start(
                Action::List,
                &live.owner,
                |_| "paired",
                |_, _| {
                    let mut changed = inventory();
                    changed[0].width = 1920;
                    changed[0].height = 1080;
                    Ok(Output::Inventory(changed))
                },
            )
            .unwrap();
        assert!(matches!(finish(&mut desktop), DesktopReply::Listed(_)));
        assert!(
            desktop
                .command(action, &live, false, |_| panic!())
                .is_none()
        );
        // A failed selection consumes the whole scan; even a valid ordinal needs a new scan.
        assert!(
            desktop
                .command("desktop_trial_1", &live, false, |_| panic!())
                .is_none()
        );
    }
}

#[test]
fn host_manual_accepts_a_display_that_series_cannot_approve() {
    let live = live(Role::Host);
    let mut desktop = package(&live);
    let mut displays = inventory();
    displays[0].width = 1920;
    displays[0].height = 1080;
    desktop
        .start(
            Action::List,
            &live.owner,
            |_| "paired",
            move |_, _| Ok(Output::Inventory(displays)),
        )
        .unwrap();
    assert!(matches!(finish(&mut desktop), DesktopReply::Listed(_)));
    launch(
        &mut desktop,
        &live,
        "host manual started",
        "desktop_trial_0",
        Failure::Cancelled,
    );
    assert_eq!(finish(&mut desktop), DesktopReply::State("cancelled"));
    assert!(
        desktop
            .command("desktop_allow_0", &live, false, |_| panic!())
            .is_none()
    );
}
