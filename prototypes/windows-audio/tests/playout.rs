use stream_io_audio_clock::{Block, CAPACITY, Error, Playout, SAMPLES, State};

fn block(pts: u64) -> Block {
    let mut pcm = [i16::MIN; SAMPLES];
    pcm[1] = i16::MAX;
    Block { pts, pcm }
}

fn running() -> Playout {
    let mut audio = Playout::default();
    audio.approve().unwrap();
    audio.resume_at(0).unwrap();
    audio
}

fn assert_inactive(audio: &mut Playout, state: State) {
    assert_eq!(audio.state(), state);
    assert_eq!(audio.queued(), 0);
    assert_eq!(audio.push(block(0)), Err(Error::InvalidState));
    assert!(matches!(audio.render(), Err(Error::InvalidState)));
}

#[test]
fn local_settings_cannot_enable_host_or_revive_disconnected_session() {
    let mut audio = Playout::default();
    audio.set_muted(false);
    audio.set_volume(70).unwrap();
    audio.output_lost();
    assert_eq!(audio.resume_at(0), Err(Error::InvalidState));
    assert_inactive(&mut audio, State::HostDisabled);
    audio.approve().unwrap();
    assert_inactive(&mut audio, State::NoOutput);
    audio.resume_at(0).unwrap();
    audio.push(block(0)).unwrap();
    audio.disconnect();
    audio.output_lost();
    audio.playback_failed();
    audio.disconnect();
    assert_eq!(audio.approve(), Err(Error::InvalidState));
    assert_eq!(audio.resume_at(0), Err(Error::InvalidState));
    assert_inactive(&mut audio, State::Disconnected);
    assert_inactive(&mut Playout::default(), State::HostDisabled);
}

#[test]
fn mute_and_gain_apply_at_render_even_to_buffered_samples() {
    let mut audio = running();
    for pts in [0, 480, 960, 1440] {
        audio.push(block(pts)).unwrap();
    }
    assert_eq!(audio.render().unwrap().pcm, [0; SAMPLES]);
    audio.set_muted(false);
    audio.set_volume(50).unwrap();
    assert_eq!(audio.set_volume(101), Err(Error::InvalidVolume));
    assert_eq!(&audio.render().unwrap().pcm[..2], &[-16384, 16383]);
    audio.set_volume(0).unwrap();
    assert_eq!(audio.render().unwrap().pcm, [0; SAMPLES]);
    audio.set_volume(100).unwrap();
    audio.set_muted(true);
    assert_eq!(audio.render().unwrap().pcm, [0; SAMPLES]);
    assert_eq!(audio.counters().underruns, 0);
}

#[test]
fn gap_inserts_silence_without_advancing_future_pcm() {
    let mut audio = running();
    audio.set_muted(false);
    audio.push(block(480)).unwrap();
    for invalid in [0, 480, 961] {
        assert_eq!(audio.push(block(invalid)), Err(Error::InvalidTimestamp));
    }
    let missing = audio.render().unwrap();
    assert_eq!((missing.pts, missing.pcm), (0, [0; SAMPLES]));
    let next = audio.render().unwrap();
    assert_eq!((next.pts, next.pcm), (480, block(480).pcm));
    assert_eq!(audio.push(block(480)), Err(Error::InvalidTimestamp));
    assert_eq!(audio.counters().underruns, 1);
}

#[test]
fn timestamp_exhaustion_fails_closed() {
    let mut audio = Playout::default();
    audio.approve().unwrap();
    assert_eq!(audio.resume_at(u64::MAX), Err(Error::InvalidTimestamp));
    audio.resume_at(u64::MAX - 480).unwrap();
    assert_eq!(audio.push(block(u64::MAX)), Err(Error::InvalidTimestamp));
    audio.render().unwrap();
    assert!(matches!(audio.render(), Err(Error::InvalidTimestamp)));
    assert_inactive(&mut audio, State::PlaybackFailed);
}

#[test]
fn video_markers_continue_through_saturation_loss_and_explicit_recovery() {
    let mut audio = running();
    for pts in [0, 480, 960, 1440] {
        audio.push(block(pts)).unwrap();
    }
    assert_eq!(audio.push(block(1920)), Err(Error::Overrun));
    assert_eq!(audio.queued(), CAPACITY);
    let mut video = Vec::new();
    for tick in (0..4800).step_by(160) {
        if tick % 800 == 0 {
            video.push(tick);
        }
        if tick % 480 != 0 {
            continue;
        }
        match tick {
            0..=1920 => assert_eq!(audio.render().unwrap().pts, tick),
            2400 => {
                audio.push(block(tick)).unwrap();
                audio.output_lost();
                assert_inactive(&mut audio, State::NoOutput);
            }
            2880 => {
                assert!(audio.muted());
                audio.resume_at(tick).unwrap();
                audio.push(block(tick)).unwrap();
                assert_eq!(audio.render().unwrap().pcm, [0; SAMPLES]);
            }
            3360 => {
                audio.push(block(tick)).unwrap();
                audio.playback_failed();
                assert_inactive(&mut audio, State::PlaybackFailed);
            }
            _ => {
                audio.disconnect();
                assert_inactive(&mut audio, State::Disconnected);
            }
        }
    }
    assert_eq!(video, [0, 800, 1600, 2400, 3200, 4000]);
    let counts = audio.counters();
    assert_eq!(
        (counts.high_water, counts.overruns, counts.underruns),
        (4, 1, 1)
    );
}
