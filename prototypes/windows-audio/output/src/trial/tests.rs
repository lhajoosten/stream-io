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
    LostStop,
    LostReset,
    OpenLost,
    Cancel,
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
            Fault::Lost | Fault::LostStop | Fault::LostReset if self.trace.packets.len() >= 20 => {
                return Err(Error::OutputLost);
            }
            Fault::Starve => return Ok(0),
            Fault::InvalidPadding => return Ok(QUEUE_FRAMES + 1),
            Fault::Stuck => (),
            _ => self.trace.queued -= SAMPLES as u32,
        }
        Ok(self.trace.queued)
    }

    fn stop(&mut self) -> Result {
        self.trace.shutdown.push("stop");
        if matches!(self.fault, Fault::Stop | Fault::LostStop) {
            Err(Error::Device)
        } else {
            Ok(())
        }
    }

    fn reset(&mut self) -> Result {
        self.trace.shutdown.push("reset");
        if matches!(self.fault, Fault::Reset | Fault::LostReset) {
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
    let choice = select(input, &["synthetic".into()]).unwrap();
    let (finished, trace) = render(choice, fault, cancel_check);
    (finished.result(), trace)
}

fn render(choice: Choice, fault: Fault, cancel_check: Option<u64>) -> (Finished, Trace) {
    let mut trace = Trace::default();
    let mut checks = 0;
    let result = play(
        Mock {
            trace: &mut trace,
            fault,
        },
        choice,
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

#[test]
fn reselection_needs_separate_owner_opt_in() {
    let parse = |args: &str| mode(args.split_ascii_whitespace().map(OsString::from));
    assert_eq!(parse("--owner-approved"), Some(Mode::Single));
    assert_eq!(
        parse("--owner-approved --allow-reselection"),
        Some(Mode::AllowReselection)
    );
    for args in [
        "",
        "--allow-reselection",
        "--allow-reselection --owner-approved",
        "--owner-approved --owner-approved",
        "--owner-approved --allow-reselection extra",
    ] {
        assert_eq!(parse(args), None);
    }
}

struct Script<'a> {
    commands: std::str::Lines<'a>,
    lists: usize,
    faults: [Fault; 2],
    opens: Vec<(char, u8)>,
    traces: Vec<Trace>,
    cancel_after_read: Option<usize>,
    reads: usize,
}

impl<'a> Script<'a> {
    fn new(commands: &'a str, first: Fault) -> Self {
        Self {
            commands: commands.lines(),
            lists: 0,
            faults: [first, Fault::None],
            opens: Vec::new(),
            traces: Vec::new(),
            cancel_after_read: None,
            reads: 0,
        }
    }

    fn recover(&mut self) -> Result {
        run(self, Mode::AllowReselection)
    }
}

impl Console for Script<'_> {
    type Device = char;

    fn enumerate(&mut self) -> Result<Vec<(String, char)>> {
        self.lists += 1;
        let endpoints = match self.lists {
            1 => ['A', 'B'],
            2 => {
                assert_eq!(self.reads, 2);
                assert_eq!(self.traces[0].shutdown, ["stop", "reset", "drop"]);
                ['B', 'A']
            }
            _ => panic!("unexpected enumeration"),
        };
        Ok(endpoints.into_iter().map(|d| (d.to_string(), d)).collect())
    }

    fn read(&mut self, prompt: Prompt<'_>) -> Result<String> {
        let reply = self.commands.next();
        self.reads += 1;
        let reply = reply.ok_or(Error::InvalidChoice)?;
        match prompt {
            Prompt::Select => assert_eq!(self.reads, 1),
            Prompt::Reselect { lost } => {
                assert_eq!(self.reads, 2);
                assert_eq!(lost, self.faults[0] == Fault::Lost);
                assert_eq!(self.traces[0].shutdown, ["stop", "reset", "drop"]);
            }
            Prompt::Confirm { gain, code } => {
                assert_eq!((self.reads, self.lists), (3, 2));
                assert_eq!(gain, self.opens[0].1);
                assert_eq!(code.len(), 8);
                // Only an interactive reply can use the code just displayed.
                let wrong = u32::from_str_radix(code, 16).unwrap() ^ 1;
                return Ok(reply
                    .replace("{code}", code)
                    .replace("{wrong}", &format!("{wrong:08x}")));
            }
        }
        Ok(reply.into())
    }

    fn check_cancelled(&self) -> Result {
        if self.cancel_after_read == Some(self.reads) {
            Err(Error::Cancelled)
        } else {
            Ok(())
        }
    }

    fn render(&mut self, device: char, choice: Choice) -> Result<Finished> {
        let fault = self.faults[self.opens.len()];
        self.opens.push((device, choice.gain));
        if fault == Fault::OpenLost {
            return Err(Error::OutputLost);
        }
        let (finished, trace) = render(choice, fault, (fault == Fault::Cancel).then_some(50));
        self.traces.push(trace);
        Ok(finished)
    }
}

#[test]
fn manual_reselection_uses_fresh_order_and_keeps_mute() {
    let mut script = Script::new("1 mute\nreselect\n{code} 1 mute", Fault::None);
    script.recover().unwrap();
    assert_eq!(script.opens, [('A', 0), ('B', 0)]);
    for trace in script.traces {
        assert_eq!(trace.packets.len(), BLOCKS);
        assert!(trace.packets.iter().flatten().all(|frame| *frame == [0, 0]));
    }
}

#[test]
fn explicit_replay_after_loss_starts_silent_at_the_same_gain() {
    let mut script = Script::new("1 level 2\nreselect\n{code} 2 level 2", Fault::Lost);
    script.recover().unwrap();
    assert_eq!(script.opens, [('A', 2), ('A', 2)]);
    assert_eq!(script.traces[0].packets.len(), 20);
    let replay = &script.traces[1].packets;
    assert_eq!(replay.len(), BLOCKS);
    assert!(
        replay[..CONTENT.start]
            .iter()
            .flatten()
            .all(|f| *f == [0, 0])
    );
    assert_eq!(replay.iter().flatten().flatten().copied().max(), Some(200));
}

#[test]
fn queued_commands_and_wrong_codes_cannot_confirm_a_reordered_list() {
    for commands in [
        "1 level 5\r\nreselect\r\n1 level 5\r\n",
        "1 mute\r\nreselect\r\n1 mute\r\n",
        "1 level 5\nreselect\n{wrong} 1 level 5\n{code} 1 level 5",
        "1 mute\nreselect\n{wrong} 1 mute",
        "1 mute\nreselect\n{code}1 mute",
        "1 level 5\nreselect\n{code}",
    ] {
        for first in [Fault::None, Fault::Lost] {
            let mut script = Script::new(commands, first);
            assert_eq!(script.recover(), Err(Error::InvalidChoice), "{commands}");
            assert_eq!((script.lists, script.reads, script.opens.len()), (2, 3, 1));
        }
    }
}

#[test]
fn no_fallback_after_decline_invalid_consent_or_changed_gain() {
    for (commands, error, lists) in [
        ("1 level 2\nq", Error::OutputLost, 1),
        ("1 mute\nyes", Error::InvalidChoice, 1),
        ("1 mute\nreselect\nq", Error::Cancelled, 2),
        ("1 level 2\nreselect", Error::InvalidChoice, 2),
        ("1 level 2\nreselect\n1", Error::InvalidChoice, 2),
        (
            "1 level 2\nreselect\n{code} 1 level 3",
            Error::InvalidChoice,
            2,
        ),
        (
            "1 level 2\nreselect\n{code} 3 level 2",
            Error::InvalidChoice,
            2,
        ),
        (
            "1 mute\nreselect\n{code} 2 level 1",
            Error::InvalidChoice,
            2,
        ),
    ] {
        let mut script = Script::new(commands, Fault::Lost);
        assert_eq!(script.recover(), Err(error), "{commands}");
        assert_eq!(script.opens.len(), 1);
        assert_eq!(script.lists, lists);
    }
}

#[test]
fn cancellation_and_uncertain_release_block_new_streams() {
    for (fault, error) in [
        (Fault::Cancel, Error::Cancelled),
        (Fault::OpenLost, Error::OutputLost),
        (Fault::LostStop, Error::CleanupUnconfirmed),
        (Fault::LostReset, Error::CleanupUnconfirmed),
        (Fault::Stop, Error::CleanupUnconfirmed),
        (Fault::Reset, Error::CleanupUnconfirmed),
        (Fault::Starve, Error::Starved),
        (Fault::Stuck, Error::Timeout),
        (Fault::Write, Error::Device),
    ] {
        let mut script = Script::new("1 mute\nreselect\n{code} 1 mute", fault);
        assert_eq!(script.recover(), Err(error));
        assert_eq!((script.lists, script.reads, script.opens.len()), (1, 1, 1));
    }
    for read in 1..=3 {
        let mut script = Script::new("1 mute\nreselect\n{code} 1 mute", Fault::None);
        script.cancel_after_read = Some(read);
        assert_eq!(script.recover(), Err(Error::Cancelled));
        assert_eq!(script.opens.len(), usize::from(read > 1));
    }
}

#[test]
fn single_mode_never_offers_reselection_and_second_loss_is_terminal() {
    for fault in [Fault::None, Fault::Lost] {
        let mut script = Script::new("1 mute\nreselect\n{code} 1 mute", fault);
        assert_eq!(
            run(&mut script, Mode::Single).is_err(),
            fault == Fault::Lost
        );
        assert_eq!((script.lists, script.reads, script.opens.len()), (1, 1, 1));
    }
    let mut script = Script::new(
        "1 mute\nreselect\n{code} 1 mute\nreselect\n{code} 1 mute",
        Fault::Lost,
    );
    script.faults[1] = Fault::Lost;
    assert_eq!(script.recover(), Err(Error::OutputLost));
    assert_eq!((script.lists, script.reads, script.opens.len()), (2, 3, 2));
}

#[test]
fn received_samples_use_local_mute_and_abort_on_disconnect_before_reselection() {
    for gain in [0, 3] {
        let mut trace = Trace::default();
        let result = play_from(
            Mock {
                trace: &mut trace,
                fault: Fault::None,
            },
            Choice { index: 0, gain },
            || Ok(Duration::ZERO),
            || {},
            |index| {
                if index == 24 {
                    Err(Error::Session)
                } else {
                    Ok([10_000; SAMPLES])
                }
            },
        );
        assert_eq!(result.result(), Err(Error::Session));
        assert_eq!(trace.shutdown, ["stop", "reset", "drop"]);
        assert_eq!(trace.packets.len(), 24);
        for (i, packet) in trace.packets.iter().enumerate() {
            let s = if i < 10 { 0 } else { i16::from(gain) * 100 };
            assert_eq!(packet, &[[s, s]; SAMPLES]);
        }
    }
}
