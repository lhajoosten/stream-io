use super::*;

#[test]
fn explicit_selection_and_local_gain_are_required() {
    let names = ["A", "B", "A", " "].map(String::from);
    assert_eq!(select("2 mute", &names), Ok(Choice { index: 1, gain: 0 }));
    assert_eq!(
        select("2 level 5\r\n", &names),
        Ok(Choice { index: 1, gain: 5 })
    );
    assert_eq!(select("q", &names), Err(Error::Cancelled));
    for input in [
        "",
        "0 mute",
        "1 mute",
        "3 level 1",
        "4 mute",
        "5 mute",
        "2",
        "2 level",
        "2 level 0",
        "2 level -1",
        "2 level 6",
        "2 level 256",
        "2 mute level 1",
        "2 level 1 extra",
        "default level 1",
    ] {
        assert_eq!(select(input, &names), Err(Error::InvalidChoice), "{input}");
    }
    assert_eq!(select("1 mute", &[]), Err(Error::InvalidChoice));
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Fault {
    None,
    Start,
    Write,
    Lost,
    Starve,
    InvalidPadding,
    Stuck,
    Stop,
    Reset,
}

#[derive(Default)]
struct Trace {
    packets: Vec<Packet>,
    queued: u32,
    started: bool,
    shutdown: Vec<&'static str>,
}

struct Mock<'a> {
    trace: &'a mut Trace,
    fault: Fault,
}

impl Output for Mock<'_> {
    fn write(&mut self, packet: &Packet) -> Result {
        if self.fault == Fault::Write && self.trace.started {
            return Err(Error::Device);
        }
        self.trace.packets.push(*packet);
        self.trace.queued += SAMPLES as u32;
        assert!(self.trace.queued <= QUEUE_FRAMES);
        Ok(())
    }

    fn start(&mut self) -> Result {
        assert!(!self.trace.started);
        assert_eq!(self.trace.queued, QUEUE_FRAMES);
        if self.fault == Fault::Start {
            return Err(Error::Device);
        }
        self.trace.started = true;
        Ok(())
    }

    fn pending(&mut self) -> Result<u32> {
        assert!(self.trace.started);
        match self.fault {
            Fault::Lost if self.trace.packets.len() >= 20 => return Err(Error::OutputLost),
            Fault::Starve => return Ok(0),
            Fault::InvalidPadding => return Ok(QUEUE_FRAMES + 1),
            Fault::Stuck => (),
            _ => self.trace.queued -= SAMPLES as u32,
        }
        Ok(self.trace.queued)
    }

    fn stop(&mut self) -> Result {
        self.trace.shutdown.push("stop");
        if self.fault == Fault::Stop {
            Err(Error::Device)
        } else {
            Ok(())
        }
    }

    fn reset(&mut self) -> Result {
        self.trace.shutdown.push("reset");
        if self.fault == Fault::Reset {
            Err(Error::Device)
        } else {
            Ok(())
        }
    }
}

impl Drop for Mock<'_> {
    fn drop(&mut self) {
        self.trace.shutdown.push("drop");
    }
}

fn simulate(input: &str, fault: Fault, cancel_check: Option<u64>) -> (Result, Trace) {
    let mut trace = Trace::default();
    let mut checks = 0;
    let result = play(
        Mock {
            trace: &mut trace,
            fault,
        },
        select(input, &["synthetic".into()]).unwrap(),
        || {
            checks += 1;
            assert!(checks <= 200);
            if Some(checks) == cancel_check {
                return Err(Error::Cancelled);
            }
            Ok(Duration::from_millis(checks * 10))
        },
        || {},
    );
    assert_eq!(trace.shutdown, ["stop", "reset", "drop"]);
    (result, trace)
}

#[test]
fn muted_guards_and_capped_stereo_pcm_reach_the_sink_then_drain() {
    for (input, peak) in [("1 mute", 0), ("1 level 1", 100), ("1 level 5", 500)] {
        let (result, trace) = simulate(input, Fault::None, None);
        result.unwrap();
        assert_eq!(trace.packets.len(), 80);
        assert_eq!(trace.queued, 0);
        for (i, packet) in trace.packets.iter().enumerate() {
            assert!(packet.iter().all(|[l, r]| l == r));
            let max = packet.iter().map(|[l, _]| l.unsigned_abs()).max().unwrap();
            match i {
                0..10 | 70.. => assert_eq!(max, 0),
                10 | 69 => assert!(max < peak || max == 0 && peak == 0),
                _ => assert_eq!(max, peak),
            }
        }
    }
}

#[test]
fn cancellation_before_start_and_during_playback_always_releases() {
    for check in [1, 6, 50] {
        let (result, trace) = simulate("1 level 1", Fault::None, Some(check));
        assert_eq!(result, Err(Error::Cancelled));
        assert_eq!(trace.started, check > 6);
        assert!(trace.packets.len() < BLOCKS);
    }
}

#[test]
fn output_loss_stops_without_retrying_or_switching_outputs() {
    let (result, trace) = simulate("1 level 1", Fault::Lost, None);
    assert_eq!(result, Err(Error::OutputLost));
    assert_eq!(trace.packets.len(), 20);
}

#[test]
fn deadline_and_device_failures_are_terminal_including_shutdown_errors() {
    for (fault, error) in [
        (Fault::Start, Error::Device),
        (Fault::Write, Error::Device),
        (Fault::Starve, Error::Starved),
        (Fault::InvalidPadding, Error::Device),
        (Fault::Stuck, Error::Timeout),
        (Fault::Stop, Error::Device),
        (Fault::Reset, Error::Device),
    ] {
        assert_eq!(simulate("1 mute", fault, None).0, Err(error));
    }
}
