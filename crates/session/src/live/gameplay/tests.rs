use super::{protocol::Packet, *};
use crate::{Result, live::Frame};

const ID: [u8; 16] = [3; 16];

fn frame(tick: u32) -> Frame {
    let source_us = 10_000_000 + u64::from(tick) * 16_667;
    Frame {
        tick,
        source_us,
        encoded_us: source_us + 52,
        bytes: 42,
        decoded_us: None,
        paint_us: None,
    }
}

struct Pair {
    host: Session,
    laptop: Session,
    h: Handle,
    l: Handle,
    tick: u32,
}

impl Pair {
    fn new() -> Self {
        let (host, h) = Session::new(Role::Host);
        let (laptop, l) = Session::new(Role::Laptop);
        Self {
            host,
            laptop,
            h,
            l,
            tick: 0,
        }
    }

    fn exchange(
        &mut self,
        tamper_offer: impl FnOnce(&mut Vec<u8>),
        tamper_reply: impl FnOnce(&mut Vec<u8>),
    ) -> Result<()> {
        let f = frame(self.tick);
        let mut bytes = vec![];
        let challenge = self.host.offer(&mut bytes, &ID, f)?;
        tamper_offer(&mut bytes);
        let packet = Packet::read(&mut bytes.as_slice(), &ID, &[f], Instant::now())?;
        let mut answer = vec![];
        self.laptop.reply(&mut answer, packet, Some(99))?;
        tamper_reply(&mut answer);
        let reply = challenge.answer(&mut answer.as_slice())?;
        self.host.apply(reply, Some(100))?;
        self.tick += 1;
        Ok(())
    }

    fn step(&mut self) {
        self.exchange(|_| {}, |_| {}).unwrap();
    }

    fn active() -> Self {
        let mut p = Self::new();
        p.step();
        for handle in [&p.h, &p.l] {
            assert!(handle.set_audio(true));
            assert!(handle.set_input(true));
        }
        p.step();
        p.step();
        for handle in [&p.h, &p.l] {
            let status = handle.poll();
            assert!(status.input && status.audio);
            assert!(!status.pad_focused);
        }
        p
    }
}

#[test]
fn view_only_until_two_independent_grants_after_first_frame() {
    let mut p = Pair::new();
    for h in [&p.h, &p.l] {
        assert_eq!(h.poll().phase, Phase::Connecting);
        assert!(!h.set_audio(true));
        assert!(!h.set_input(true));
    }
    p.step();
    assert!(p.h.set_input(true));
    assert!(p.l.set_audio(true));
    p.step();
    for h in [&p.h, &p.l] {
        assert!(!h.poll().input && !h.poll().audio);
        assert!(!h.pad_event(PadEvent::Focus));
        assert!(!h.push_audio_at(0, [0; 480]));
    }
    assert!(p.l.set_input(true));
    p.step();
    p.step();
    assert!(p.l.poll().input && p.h.poll().input);
    assert!(!p.l.poll().audio && !p.h.poll().audio);
    assert!(!p.h.pad_event(PadEvent::Focus));
    assert!(!p.l.pad_event(PadEvent::Input(Action::Left)));
    assert!(p.h.set_audio(true));
    p.step();
    assert!(p.l.poll().audio && p.h.poll().audio);
    assert!(!p.l.push_audio_at(p.l.poll().audio_epoch, [0; 480]));
    assert!(p.h.pull_audio_at(p.h.poll().audio_epoch).is_none());
    assert_eq!(p.l.poll().roundtrip_us, Some(99));
}

#[test]
fn pts_and_video_markers_restart_only_after_fresh_approvals() {
    let mut p = Pair::active();
    let host = p.h.poll().audio_epoch;
    let laptop = p.l.poll().audio_epoch;
    let expected = frame(p.tick);
    for i in 0..3 {
        assert!(p.h.push_timed_audio_at(host, [i; 480], 10_000 + i as u64 * 10_000));
    }
    p.step();
    for i in 0..3 {
        let block = p.l.pull_audio_at(laptop).unwrap();
        assert_eq!(block.pts, i * 480);
        assert_eq!(block.pcm, [i as i16; 480]);
        assert_eq!(block.tick, expected.tick);
        assert_eq!(block.source_us, expected.source_us);
        assert_eq!(block.refresh_encoded_us, None);
        assert_eq!(block.captured_us, Some(10_000 + i * 10_000));
    }
    assert!(p.h.push_timed_audio_at(host, [0; 480], 40_000));
    // Output loss while a packet is in flight must not interrupt video.
    let l = p.l.clone();
    p.exchange(|_| assert!(l.set_audio(false)), |_| {}).unwrap();
    p.step();
    assert!(p.h.poll().input && p.l.poll().input);
    assert!(p.h.poll().audio_revoked && p.l.poll().audio_revoked);
    assert!(p.l.set_audio(true));
    p.step();
    assert!(!p.l.poll().audio && !p.h.poll().audio);
    assert!(p.h.set_audio(true));
    p.step();
    assert!(!p.h.push_audio_at(host, [9; 480]));
    assert!(p.h.push_audio_at(p.h.poll().audio_epoch, [2; 480]));
    p.step();
    assert!(p.l.pull_audio_at(laptop).is_none());
    let first = p.l.pull_audio_at(p.l.poll().audio_epoch).unwrap();
    assert_eq!(first.pts, 0);
    assert_eq!(first.pcm, [2; 480]);
}

#[test]
fn refresh_clock_tracks_video_even_if_the_original_picture_had_no_audio() {
    let p = Pair::active();
    let original = frame(p.tick - 1);
    let mut frames = vec![original];
    for tick in p.tick..=p.tick + 10 {
        let mut current = frame(tick);
        let refresh = tick < p.tick + 10;
        if refresh {
            current.source_us = original.source_us;
        }
        frames.push(current);
        let sample = current.encoded_us - 1_000;
        assert!(p.h.push_timed_audio_at(p.h.poll().audio_epoch, [0; 480], sample));
        let mut wire = vec![];
        let challenge = p.host.offer(&mut wire, &ID, current).unwrap();
        assert_eq!(&wire[24..32], &current.source_us.to_be_bytes());
        let packet = Packet::read(&mut wire.as_slice(), &ID, &frames, Instant::now()).unwrap();
        let mut answer = vec![];
        p.laptop.reply(&mut answer, packet, None).unwrap();
        p.host
            .apply(challenge.answer(&mut answer.as_slice()).unwrap(), None)
            .unwrap();
        let block = p.l.pull_audio_at(p.l.poll().audio_epoch).unwrap();
        assert_eq!(block.tick, tick);
        assert_eq!(block.source_us, current.source_us);
        assert_eq!(block.captured_us, Some(sample));
        assert_eq!(
            block.refresh_encoded_us,
            refresh.then_some(current.encoded_us)
        );
    }
}

#[test]
fn focus_loss_coalescing_and_revoke_clear_held_actions() {
    use PadEvent::*;
    let mut p = Pair::active();
    assert!(p.l.pad_event(Focus));
    assert!(p.l.pad_event(Input(Action::A(true))));
    assert!(!p.l.pad_event(Input(Action::A(true))));
    assert!(!p.l.pad_event(Input(Action::B(false))));
    for i in 0..1920 {
        assert!(p.l.pad_event(Pointer(i, 1079)));
    }
    p.step();
    assert!(p.h.poll().a);
    assert_eq!(p.h.poll().pointer, Some((1919, 1079)));
    assert!(p.l.pad_event(Input(Action::Right)));
    assert!(p.l.pad_event(Blur));
    assert!(!p.l.pad_event(Input(Action::Left)));
    assert!(p.l.pad_event(Focus));
    assert!(p.l.pad_event(Input(Action::B(true))));
    p.step();
    let status = p.h.poll();
    assert_eq!((status.position, status.events), (0, 2));
    assert!(!status.a && status.b && status.pointer.is_none());
    assert!(!p.l.pad_event(Pointer(1920, 1079)));
    p.step();
    assert!(!p.h.poll().b && !p.h.poll().pad_focused);
    assert!(p.l.pad_event(Focus));
    assert!(p.l.pad_event(Input(Action::A(true))));
    assert!(p.l.pad_event(PointerLeft));
    p.step();
    assert!(!p.h.poll().a && !p.h.poll().pad_focused);
    // Host revocation between offer and delivery, even with rapid re-enable.
    assert!(p.l.pad_event(Focus));
    assert!(p.l.pad_event(Input(Action::Right)));
    let h = p.h.clone();
    p.exchange(
        |_| {},
        |_| {
            assert!(h.set_input(false));
            assert!(h.set_input(true));
        },
    )
    .unwrap();
    assert_eq!(p.h.poll().position, 0);
    p.step();
    assert!(p.l.poll().input_revoked);
    assert!(!p.h.poll().input && p.h.poll().audio);
}

#[test]
fn reject_cross_session_replays_forged_grants_and_truncation() {
    let p = Pair::new();
    let mut offer = vec![];
    p.host.offer(&mut offer, &ID, frame(0)).unwrap();
    let verify = |wire: &[u8]| Packet::read(&mut &*wire, &ID, &[frame(0)], Instant::now());
    for end in 0..offer.len() {
        assert!(verify(&offer[..end]).is_err());
    }
    for i in 0..32 {
        let mut bytes = offer.clone();
        bytes[i] ^= 1;
        assert!(verify(&bytes).is_err());
    }
    let mut reply = vec![];
    p.laptop
        .reply(&mut reply, verify(&offer).unwrap(), None)
        .unwrap();
    assert!(
        p.laptop
            .reply(&mut vec![], verify(&offer).unwrap(), None)
            .is_err()
    );
    assert!(
        p.host
            .offer(&mut vec![], &ID, frame(0))
            .unwrap()
            .answer(&mut reply.as_slice())
            .is_err()
    );
    for i in 0..84 {
        let mut q = Pair::new();
        assert!(q.exchange(|_| {}, |bytes| bytes[i] ^= 1).is_err());
    }
    // A reply cannot grant itself access to the host fixture.
    for (offset, value) in [(100, 1), (100, 2), (109, 1), (109, 17)] {
        let mut q = Pair::new();
        assert!(
            q.exchange(
                |_| {},
                |bytes| {
                    bytes[offset] = value;
                    bytes.push(1);
                }
            )
            .is_err()
        );
    }
    // A valid challenge still cannot carry audio without both approvals.
    assert!(
        Pair::new()
            .exchange(
                |bytes| {
                    bytes[80] = 1;
                    bytes.extend([0; 976]);
                },
                |_| {}
            )
            .is_err()
    );
    // An unsolicited acknowledgement of a laptop grant must fail closed.
    assert!(Pair::new().exchange(|bytes| bytes[71] = 1, |_| {}).is_err());
}

#[test]
fn reject_malformed_or_replayed_audio_and_input() {
    for mutate in [0, 1, 2, 3] {
        let mut p = Pair::active();
        assert!(p.h.push_audio_at(p.h.poll().audio_epoch, [1; 480]));
        assert!(
            p.exchange(
                |bytes| match mutate {
                    0 => bytes[80] = 9,
                    1 => bytes[92] = 1,
                    2 => bytes[101..103].copy_from_slice(&i16::MIN.to_le_bytes()),
                    _ => bytes.truncate(bytes.len() - 1),
                },
                |_| {}
            )
            .is_err()
        );
    }
    for mutate in [0, 1, 2, 3, 4] {
        let mut p = Pair::active();
        assert!(p.l.pad_event(PadEvent::Focus));
        assert!(p.l.pad_event(PadEvent::Input(Action::Right)));
        assert!(
            p.exchange(
                |_| {},
                |bytes| match mutate {
                    0 => bytes[110] = 9,
                    1 => bytes[110] = 4,
                    2 => bytes[101..103].copy_from_slice(&1920u16.to_be_bytes()),
                    3 => bytes.truncate(bytes.len() - 1),
                    _ => bytes[99] = 0,
                }
            )
            .is_err()
        );
        assert_eq!(p.h.poll().position, 0);
    }
}

#[test]
fn queue_pressure_and_stale_rounds_fail_closed_without_stopping_video() {
    let mut p = Pair::active();
    let epoch = p.h.poll().audio_epoch;
    for _ in 0..BLOCKS {
        assert!(p.h.push_audio_at(epoch, [0; 480]));
    }
    assert!(!p.h.push_audio_at(epoch, [0; 480]));
    assert!(p.l.pad_event(PadEvent::Focus));
    for _ in 0..ACTIONS {
        assert!(p.l.pad_event(PadEvent::Input(Action::Left)));
    }
    assert!(!p.l.pad_event(PadEvent::Input(Action::Left)));
    p.step();
    assert_eq!(p.h.poll().position, 0);
    assert!(p.h.poll().input_revoked && p.l.poll().audio_revoked);
    assert_eq!(p.l.poll().phase, Phase::Live);

    let mut p = Pair::active();
    assert!(p.l.pad_event(PadEvent::Focus));
    assert!(p.l.pad_event(PadEvent::Input(Action::A(true))));
    p.step();
    assert!(p.h.poll().a);
    assert!(p.l.pad_event(PadEvent::Input(Action::Left)));
    p.exchange(
        |_| {},
        |bytes| bytes[105..109].copy_from_slice(&250_000u32.to_be_bytes()),
    )
    .unwrap();
    assert_eq!(p.h.poll().position, 0);
    assert!(!p.h.poll().a && !p.h.poll().input && p.h.poll().audio);

    for ui in [true, false] {
        let p = Pair::active();
        if ui {
            p.h.lock().last_poll -= HEARTBEAT;
        } else {
            p.h.lock().last_round -= ROUND;
        }
        assert!(!p.h.status().audio && !p.h.status().input);
        assert!(!p.h.set_input(true));
    }
}

#[test]
fn stop_and_drop_are_terminal_for_every_handle() {
    let mut p = Pair::active();
    assert!(p.l.pad_event(PadEvent::Focus));
    assert!(p.l.pad_event(PadEvent::Input(Action::B(true))));
    p.step();
    assert!(p.h.poll().b && p.l.poll().b);
    p.h.stop();
    p.h.stop();
    drop(p.laptop);
    for handle in [p.h, p.l] {
        let status = handle.poll();
        assert_eq!(status.phase, Phase::Ended);
        assert!(!status.b && !status.input && !status.audio);
        assert!(!handle.set_audio(true));
        assert!(!handle.set_input(true));
        assert!(!handle.pad_event(PadEvent::Focus));
    }
}

#[test]
fn withdrawal_before_final_grant_echo_also_invalidates_the_pending_route() {
    let mut p = Pair::new();
    p.step();
    for h in [&p.h, &p.l] {
        assert!(h.set_audio(true));
        assert!(h.set_input(true));
    }
    p.step();
    // The host received both approvals but has not echoed the laptop's
    // request back. A local host failure now must retire both routes.
    assert!(p.h.poll().audio && p.h.poll().input);
    assert!(!p.l.poll().audio && !p.l.poll().input);
    assert!(p.h.set_audio(false) && p.h.set_input(false));
    p.step();
    assert!(p.h.set_audio(true) && p.h.set_input(true));
    p.step();
    p.step();
    for h in [&p.h, &p.l] {
        assert!(!h.poll().audio && !h.poll().input);
    }
    assert!(p.l.poll().audio_revoked && p.l.poll().input_revoked);
}

#[test]
fn transport_age_and_laptop_backlog_expire_the_route_without_freezing_video() {
    let mut p = Pair::active();
    assert!(p.h.push_audio_at(p.h.poll().audio_epoch, [0; 480]));
    p.exchange(
        |wire| wire[81..85].copy_from_slice(&120_000u32.to_be_bytes()),
        |_| {},
    )
    .unwrap();
    p.step();
    assert!(p.h.poll().input && p.l.poll().audio_revoked);

    let mut p = Pair::active();
    let epoch = p.l.poll().audio_epoch;
    assert!(p.h.push_audio_at(p.h.poll().audio_epoch, [0; 480]));
    p.step();
    p.l.lock().blocks.front_mut().unwrap().0 -= AUDIO_AGE;
    assert!(p.l.pull_audio_at(epoch).is_none());
    p.step();
    assert!(p.h.poll().audio_revoked && p.h.poll().input);

    let mut p = Pair::active();
    for _ in 0..BLOCKS {
        assert!(p.h.push_audio_at(p.h.poll().audio_epoch, [0; 480]));
    }
    p.step();
    assert!(p.h.push_audio_at(p.h.poll().audio_epoch, [0; 480]));
    p.step();
    assert!(p.h.poll().audio_revoked && p.l.poll().audio_revoked);
}

#[test]
fn only_a_complete_stop_for_this_authenticated_frame_stream_identifies_the_host() {
    use crate::{live::Timing, record};
    let stop = record(b"STOP", &ID);
    let p = Pair::active();
    for n in 0..stop.len() {
        assert!(
            Timing::default()
                .begin(&mut &stop[..n], &ID, b"FRM1", Some(&p.laptop))
                .is_err()
        );
    }
    for (id, tag) in [([0; 16], b"FRM1"), (ID, b"PRE1"), (ID, b"POST")] {
        assert!(
            Timing::default()
                .begin(&mut stop.as_slice(), &id, tag, Some(&p.laptop))
                .is_err()
        );
    }
    assert!(p.l.poll().input && p.l.poll().audio);
    assert_eq!(p.l.reason(), None);
    assert!(
        Timing::default()
            .begin(&mut stop.as_slice(), &ID, b"FRM1", Some(&p.laptop))
            .unwrap_err()
            .is::<crate::HostStopped>()
    );
    assert_eq!(p.l.reason(), Some(Reason::HostStopped));
    assert_eq!(p.l.poll().phase, Phase::Ended);
    assert!(!p.l.poll().input && !p.l.poll().audio);
}
