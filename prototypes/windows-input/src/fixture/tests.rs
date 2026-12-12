use super::{Action::*, Command::*, *};

fn approved() -> Fixture {
    let mut fixture = Fixture::default();
    fixture.apply(Focus(true));
    fixture.apply(StartSession);
    fixture.apply(Approve);
    assert!(fixture.status().starts_with("Control ON"));
    fixture
}

#[test]
fn requires_focus_trusted_session_and_separate_host_action() {
    let mut fixture = Fixture::default();
    assert!(fixture.status().starts_with("Control OFF"));
    fixture.apply(Approve);
    assert!(fixture.active.is_none());
    fixture.apply(StartSession);
    fixture.apply(Approve);
    assert!(fixture.active.is_none());
    fixture.apply(Focus(true));
    for (paired, authenticated) in [(false, false), (true, false), (false, true)] {
        fixture.replace(paired, authenticated).unwrap();
        fixture.apply(Approve);
        assert!(fixture.active.is_none());
        assert!(fixture.status().contains("untrusted"));
    }
    fixture.apply(StartSession);
    fixture.apply(Simulate(Right));
    fixture.apply(Simulate(A(true)));
    assert_eq!(fixture.position, 0);
    assert!(fixture.active.is_none());
    fixture.apply(Approve);
    fixture.apply(Simulate(A(true)));
    let grant = fixture.active.as_ref().unwrap().grant;
    fixture.apply(Approve);
    assert_eq!(fixture.active.as_ref().unwrap().grant, grant);
    assert!(fixture.status().contains("Held buttons: A"));
}

#[test]
fn model_clamps_motion_and_displays_simultaneous_holds_and_releases() {
    let mut fixture = approved();
    for _ in 0..10 {
        fixture.apply(Simulate(Right));
    }
    assert_eq!(fixture.position, 4);
    for _ in 0..10 {
        fixture.apply(Simulate(Left));
    }
    assert_eq!(fixture.position, -4);
    for (action, held) in [
        (A(true), "A"),
        (B(true), "A and B"),
        (A(false), "B"),
        (B(false), "none"),
    ] {
        fixture.apply(Simulate(action));
        assert!(
            fixture
                .status()
                .contains(&format!("Held buttons: {held}\r\n"))
        );
    }
    assert!(fixture.status().contains("Event 24"));
}

#[test]
fn every_exit_releases_both_buttons_and_rejects_delayed_events_after_return() {
    for exit in [Focus(false), Stop, Disconnect, StartSession, Revoke] {
        let mut fixture = approved();
        let old = fixture.active.as_ref().unwrap().grant;
        fixture.apply(Simulate(A(true)));
        fixture.apply(Simulate(B(true)));
        fixture.apply(exit);
        assert!(fixture.active.is_none(), "{exit:?}");
        assert!(fixture.status().contains("Held buttons: none"));
        assert!(fixture.deliver(old, 3, Right).is_err());
        if exit == Focus(false) {
            fixture.apply(Approve);
            assert!(fixture.active.is_none());
            fixture.apply(Focus(true));
        }
        if matches!(exit, Disconnect | Revoke) {
            fixture.apply(Approve);
            assert!(fixture.active.is_none());
            fixture.apply(StartSession);
        }
        fixture.apply(Simulate(Right));
        assert_eq!(fixture.position, 0);
        assert!(fixture.active.is_none());
        fixture.apply(Approve);
        let new = fixture.active.as_ref().unwrap().grant;
        assert_ne!(old, new);
        assert!(fixture.deliver(old, 1, Right).is_err());
        if matches!(exit, Disconnect | Revoke | StartSession) {
            assert_ne!(old.session, new.session);
            let stale_session = Grant {
                session: old.session,
                ..new
            };
            assert!(fixture.deliver(stale_session, 1, Right).is_err());
        }
        assert!(fixture.status().contains("Held buttons: none"));
        fixture.deliver(new, 1, Left).unwrap();
        assert_eq!(fixture.position, -1);
        fixture.apply(Stop);
        fixture.apply(Stop);
        assert!(fixture.active.is_none());
    }
}

#[test]
fn duplicate_stale_and_skipped_sequences_cannot_change_the_model() {
    let mut fixture = approved();
    let grant = fixture.active.as_ref().unwrap().grant;
    fixture.deliver(grant, 1, A(true)).unwrap();
    fixture.deliver(grant, 2, Right).unwrap();
    let before = fixture.status();
    for sequence in [0, 1, 2, 4, u64::MAX] {
        assert!(fixture.deliver(grant, sequence, A(false)).is_err());
        assert_eq!(fixture.status(), before);
    }
    fixture.deliver(grant, 3, A(false)).unwrap();
    assert!(fixture.status().contains("Held buttons: none"));
}

#[test]
fn exhaustion_never_wraps_ids_or_leaves_an_active_grant() {
    let mut fixture = approved();
    fixture.active.as_mut().unwrap().sequence = u64::MAX;
    fixture.apply(Simulate(Right));
    assert!(fixture.active.is_none());
    assert_eq!(fixture.position, 0);
    fixture.generation = u64::MAX;
    fixture.apply(Approve);
    assert!(fixture.active.is_none());
    fixture.apply(StartSession);
    assert!(fixture.session.is_none());
}
