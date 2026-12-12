use super::{Command::*, Role::*, *};
use crate::game::Audio;
use stream_io_native_session::live::gameplay::Session;

fn initial(role: Role) -> (Status, AudioStatus) {
    let (_session, handle) = Session::new(role);
    (handle.status(), Audio::new(role, handle).status())
}

#[test]
fn view_only_until_live_then_independent_local_choices() {
    for role in [Host, Laptop] {
        let (mut session, mut audio) = initial(role);
        assert!(audio.muted);
        assert!(!session.input && !session.audio);
        for phase in [Phase::Connecting, Phase::Ended] {
            session.phase = phase;
            for cmd in [
                List, Confirm, StopAudio, Mute, Unmute, Lower, Raise, Allow, Revoke,
            ] {
                assert!(!allowed(cmd, role, session, &audio, None));
            }
        }
        session.phase = Phase::Live;
        assert!(allowed(List, role, session, &audio, None));
        assert!(allowed(Allow, role, session, &audio, None));
        assert!(!allowed(Confirm, role, session, &audio, None));
        assert!(!allowed(Unmute, role, session, &audio, None));
        session.local_input = true;
        assert!(!allowed(Allow, role, session, &audio, None));
        assert!(allowed(Revoke, role, session, &audio, None));
        for state in [
            AudioState::Failed,
            AudioState::Lost,
            AudioState::Unconfirmed,
        ] {
            audio.state = state;
            assert_eq!(
                allowed(List, role, session, &audio, None),
                state != AudioState::Unconfirmed
            );
            assert!(allowed(Revoke, role, session, &audio, None));
        }
    }
}

#[test]
fn only_the_selected_current_output_can_be_approved() {
    let (mut session, mut audio) = initial(Host);
    session.phase = Phase::Live;
    audio.state = AudioState::Choosing;
    audio.devices = vec!["".into(), "Headphones & dock".into()];
    audio.snapshot = 4;
    let valid = Some(Choice {
        snapshot: 4,
        index: 1,
    });
    for choice in [
        None,
        Some(Choice {
            snapshot: 3,
            index: 1,
        }),
        Some(Choice {
            snapshot: 4,
            index: 0,
        }),
        Some(Choice {
            snapshot: 4,
            index: 2,
        }),
    ] {
        assert!(!allowed(Confirm, Host, session, &audio, choice));
    }
    assert!(allowed(Confirm, Host, session, &audio, valid));
    assert!(allowed(StopAudio, Host, session, &audio, None));
    audio.state = AudioState::Waiting;
    assert!(!allowed(Confirm, Host, session, &audio, valid));
    audio.state = AudioState::Choosing;
    audio.snapshot += 1;
    assert!(!allowed(Confirm, Laptop, session, &audio, valid));
}

#[test]
fn only_the_active_laptop_can_unmute_and_gain_is_bounded() {
    let (mut session, mut audio) = initial(Laptop);
    session.phase = Phase::Live;
    audio.state = AudioState::Active;
    assert!(!allowed(Unmute, Laptop, session, &audio, None));
    session.audio = true;
    assert!(allowed(Unmute, Laptop, session, &audio, None));
    assert!(!allowed(Unmute, Host, session, &audio, None));
    assert!(volume(&audio).contains("Muted"));
    audio.muted = false;
    assert!(allowed(Mute, Laptop, session, &audio, None));
    assert!(!allowed(Mute, Host, session, &audio, None));
    for level in 1..=5 {
        audio.level = level;
        assert_eq!(allowed(Lower, Laptop, session, &audio, None), level > 1);
        assert_eq!(allowed(Raise, Laptop, session, &audio, None), level < 5);
        assert!(!allowed(Raise, Host, session, &audio, None));
    }
}

#[test]
fn status_shows_grants_and_labels_software_timing() {
    let (mut session, mut audio) = initial(Host);
    assert!(profile(session).contains("Waiting"));
    assert!(diagnostics(session).contains("—"));
    assert!(timing(&audio).contains("—"));
    session.phase = Phase::Live;
    session.roundtrip_us = Some(4321);
    session.peer_input = true;
    session.local_audio = true;
    audio.blocks = 17;
    audio.offset_us = Some(-322);
    audio.drift_us = Some(54);
    assert!(profile(session).contains("Balanced"));
    assert!(profile(session).contains("8 Mbps requested"));
    assert!(diagnostics(session).contains("4321 µs (excludes display)"));
    assert!(timing(&audio).contains("-322 µs"));
    assert!(timing(&audio).contains("54 µs"));
    assert!(counters(&audio).contains("Blocks 17"));
    assert!(audio_status(session, &audio).contains("waiting for peer"));
    assert!(target(Host, session).contains("peer ready"));
    session.peer_input = false;
    session.input_revoked = true;
    assert!(target(Laptop, session).contains("revoked"));
    session.input = true;
    session.position = -2;
    session.b = true;
    assert!(target(Host, session).contains("Pos -2"));
    assert!(target(Host, session).contains("Held B"));
}

#[test]
fn only_plain_pad_keys_start_actions_and_local_controls_stay_local() {
    for (code, action) in [
        (0x25, Action::Left),
        (0x27, Action::Right),
        (0x20, Action::A(true)),
    ] {
        assert_eq!(key(code, true, false, false), Some(action));
        assert_eq!(key(code, true, true, false), None);
        assert_eq!(key(code, true, false, true), None);
    }
    assert_eq!(key(0x20, false, true, true), Some(Action::A(false)));
    for code in [9, 13, 27, 0x41, 0x5b, 0x7a] {
        assert_eq!(key(code, true, false, false), None);
    }
}

#[test]
fn test_picture_excludes_margins_and_maps_both_visible_edges() {
    for (w, h) in [(1920, 1080), (853, 480), (200, 300), (520, 107), (16, 9)] {
        let p = Picture::fit(w, h).unwrap();
        assert_eq!(p.point(p.x, p.y), Some((0, 0)));
        assert_eq!(
            p.point(p.x + p.width - 1, p.y + p.height - 1),
            Some((1919, 1079))
        );
        for (x, y) in [
            (p.x - 1, p.y),
            (p.x, p.y - 1),
            (p.x + p.width, p.y),
            (p.x, p.y + p.height),
        ] {
            assert_eq!(p.point(x, y), None);
        }
    }
    assert!(Picture::fit(15, 9).is_none());
    assert!(Picture::fit(16, 0).is_none());
}

#[test]
fn first_click_is_local_and_lost_drags_release() {
    use PointerAction::*;
    let (mut s, _) = initial(Laptop);
    let point = Some((11, 42));
    let down = Some(true);
    assert_eq!(pointer(s, false, point, down, false, true), Ignore);
    s.phase = Phase::Live;
    s.input = true;
    assert_eq!(pointer(s, false, point, down, false, true), Focus);
    assert_eq!(pointer(s, true, point, down, false, true), Focus);
    s.pad_focused = true;
    assert_eq!(pointer(s, true, point, Some(false), false, false), Ignore);
    assert_eq!(
        pointer(s, true, point, None, false, false),
        Send(11, 42, None)
    );
    assert_eq!(pointer(s, true, point, down, true, true), Ignore);
    assert_eq!(
        pointer(s, true, point, down, false, true),
        Send(11, 42, Some(Action::B(true)))
    );
    s.b = true;
    assert_eq!(pointer(s, true, point, None, false, false), Release);
    assert_eq!(pointer(s, true, None, Some(false), false, false), Release);
    assert_eq!(
        pointer(s, true, point, Some(false), true, false),
        Send(11, 42, Some(Action::B(false)))
    );
}
