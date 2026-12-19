//! One optional extension per non-END frame. The host appends a challenge
//! and 0..=8 audio blocks to FRM1. The laptop appends its answer to RCV1.
//! Only one challenge is outstanding. No extra connection or free-running
//! sender. All lengths are checked before reading a variable payload.
use super::*;
use crate::{Result, SessionId, live::Frame, record};
use ring::rand::{SecureRandom, SystemRandom};
use std::io::{Read, Write};

const IDENTITY: usize = 32;
const CHALLENGE: usize = IDENTITY + 16 + 2 * 16;
const ABSENT: [u8; 4] = [255; 4];

fn identity(id: &SessionId, frame: &Frame) -> [u8; IDENTITY] {
    let mut bytes = [0; IDENTITY];
    bytes[..20].copy_from_slice(&record(b"GPA1", id));
    bytes[20..24].copy_from_slice(&frame.tick.to_be_bytes());
    bytes[24..].copy_from_slice(&frame.source_us.to_be_bytes());
    bytes
}

impl Grants {
    fn encode(self, bytes: &mut [u8]) {
        bytes[..8].copy_from_slice(&self.audio.to_be_bytes());
        bytes[8..].copy_from_slice(&self.input.to_be_bytes());
    }

    fn decode(bytes: &[u8]) -> Result<Self> {
        Ok(Self {
            audio: u64::from_be_bytes(bytes[..8].try_into()?),
            input: u64::from_be_bytes(bytes[8..].try_into()?),
        })
    }

    fn audio(self) -> bool {
        self.audio % 2 == 1
    }

    fn input(self) -> bool {
        self.input % 2 == 1
    }
}

fn read<const N: usize>(input: &mut impl Read) -> Result<[u8; N]> {
    let mut bytes = [0; N];
    input.read_exact(&mut bytes)?;
    Ok(bytes)
}

fn age(start: Instant) -> u32 {
    start.elapsed().as_micros().try_into().unwrap_or(u32::MAX)
}

pub(in crate::live) struct Challenge {
    bytes: [u8; CHALLENGE],
    frame: Frame,
    started: Instant,
}

pub(in crate::live) struct Packet {
    challenge: Challenge,
    blocks: Vec<TimedBlock>,
    age: Duration,
}

impl Packet {
    pub(in crate::live) fn read(
        input: &mut impl Read,
        id: &SessionId,
        frames: &[Frame],
        arrived: Instant,
    ) -> Result<Self> {
        let (&frame, preceding) = frames.split_last().ok_or("missing frame")?;
        // Use the immediately preceding validated picture even across audio
        // silence or grant changes. Keep the acquisition in the challenge.
        let refresh_encoded_us = preceding
            .last()
            .filter(|previous| previous.source_us == frame.source_us)
            .map(|_| frame.encoded_us);
        let bytes = read::<CHALLENGE>(input)?;
        if bytes[..IDENTITY] != identity(id, &frame) {
            return Err("unexpected audio frame".into());
        }
        let count = usize::from(read::<1>(input)?[0]);
        let age = Duration::from_micros(u32::from_be_bytes(read(input)?).into());
        validate_audio_count(count, age, &bytes)?;
        let mut blocks = Vec::with_capacity(count);
        for _ in 0..count {
            let pts = u64::from_be_bytes(read(input)?);
            let captured = u64::from_be_bytes(read(input)?);
            let samples = read::<960>(input)?;
            let pcm =
                std::array::from_fn(|i| i16::from_le_bytes([samples[2 * i], samples[2 * i + 1]]));
            if !valid_pcm(&pcm) {
                return Err("invalid audio level".into());
            }
            blocks.push(TimedBlock {
                pts,
                pcm,
                captured_us: (captured != 0).then_some(captured),
                tick: frame.tick,
                source_us: frame.source_us,
                refresh_encoded_us,
                arrived,
            });
        }
        Ok(Self {
            challenge: Challenge {
                bytes,
                frame,
                started: arrived,
            },
            blocks,
            age,
        })
    }
}

fn validate_audio_count(count: usize, age: Duration, bytes: &[u8; CHALLENGE]) -> Result<()> {
    if count > BLOCKS
        || (count == 0 && !age.is_zero())
        || (count != 0
            && (!Grants::decode(&bytes[48..64])?.audio() || !Grants::decode(&bytes[64..])?.audio()))
    {
        return Err("invalid audio count or grant".into());
    }
    Ok(())
}

impl Action {
    fn code(self) -> u8 {
        match self {
            Self::Left => 1,
            Self::Right => 2,
            Self::A(true) => 3,
            Self::A(false) => 4,
            Self::B(true) => 5,
            Self::B(false) => 6,
        }
    }

    fn decode(code: u8) -> Result<Self> {
        Ok(match code {
            1 => Self::Left,
            2 => Self::Right,
            3 => Self::A(true),
            4 => Self::A(false),
            5 => Self::B(true),
            6 => Self::B(false),
            _ => return Err("invalid pad action".into()),
        })
    }
}

pub(in crate::live) struct Answer {
    challenge: Challenge,
    peer: Grants,
    reset: bool,
    focused: bool,
    pointer: Option<(u16, u16)>,
    age: Duration,
    actions: Vec<Action>,
}

impl Challenge {
    fn verify_response(&self, input: &mut impl Read) -> Result<()> {
        if read::<4>(input)? != *b"GPI1" || read::<CHALLENGE>(input)? != self.bytes {
            return Err("unexpected pad response".into());
        }
        Ok(())
    }

    fn input_approved(&self, peer: Grants) -> Result<bool> {
        Ok(Grants::decode(&self.bytes[48..64])?.input()
            && peer.input()
            && Grants::decode(&self.bytes[64..])?.input == peer.input)
    }

    pub(in crate::live) fn answer(self, input: &mut impl Read) -> Result<Answer> {
        self.verify_response(input)?;
        let peer = Grants::decode(&read::<16>(input)?)?;
        let flags = read::<1>(input)?[0];
        let focused = flags & 1 != 0;
        let reset = flags & 2 != 0;
        let pointer = read_pointer(input)?;
        let age = Duration::from_micros(u32::from_be_bytes(read(input)?).into());
        let count = usize::from(read::<1>(input)?[0]);
        // A grant announced in this reply has not been acknowledged by
        // the host yet. Never accept input under a different grant.
        let approved = self.input_approved(peer)?;
        validate_pad_state(flags, pointer, count, age, approved)?;
        let actions = read_actions(input, count)?;
        Ok(Answer {
            challenge: self,
            peer,
            reset,
            focused,
            pointer,
            age,
            actions,
        })
    }
}

fn read_actions(input: &mut impl Read, count: usize) -> Result<Vec<Action>> {
    let mut actions = Vec::with_capacity(count);
    for _ in 0..count {
        actions.push(Action::decode(read::<1>(input)?[0])?);
    }
    Ok(actions)
}

fn validate_pad_state(
    flags: u8,
    pointer: Option<(u16, u16)>,
    count: usize,
    age: Duration,
    approved: bool,
) -> Result<()> {
    if flags > 3
        || (flags != 0 && !approved)
        || (flags & 1 == 0 && (pointer.is_some() || count != 0))
        || count > ACTIONS
        || (count == 0 && !age.is_zero())
    {
        return Err("invalid or unapproved pad state".into());
    }
    Ok(())
}

fn read_pointer(input: &mut impl Read) -> Result<Option<(u16, u16)>> {
    let coords = read::<4>(input)?;
    Ok(if coords == ABSENT {
        None
    } else {
        let x = u16::from_be_bytes(coords[..2].try_into()?);
        let y = u16::from_be_bytes(coords[2..].try_into()?);
        if x >= 1920 || y >= 1080 {
            return Err("outside image".into());
        }
        Some((x, y))
    })
}

impl State {
    fn validate_update(&self, peer: Grants, echoed: Grants, tick: u32) -> Result<()> {
        if self.status.phase == Phase::Ended
            || (self.status.phase == Phase::Live && self.status.tick >= tick)
            || self.sent != echoed
            || self.peer.audio > peer.audio
            || self.peer.input > peer.input
        {
            return Err("expired gameplay exchange".into());
        }
        Ok(())
    }

    fn update(
        &mut self,
        peer: Grants,
        echoed: Grants,
        tick: u32,
        roundtrip_us: Option<u64>,
    ) -> Result<()> {
        self.validate_update(peer, echoed, tick)?;
        // Invalidate even a pending grant on a peer withdrawal. The two
        // peers can become active one frame apart. A quick off/on change
        // while in flight must never reactivate a previously selected route.
        if self.peer.audio() && self.peer.audio != peer.audio {
            self.set_audio(false);
        }
        if self.peer.input() && self.peer.input != peer.input {
            self.set_input(false);
        }
        self.status.phase = Phase::Live;
        self.status.tick = tick;
        self.status.roundtrip_us = roundtrip_us;
        self.peer = peer;
        self.status.peer_audio = peer.audio();
        self.status.peer_input = peer.input();
        self.audio(peer.audio() && self.local.audio() && echoed.audio == self.local.audio);
        self.status.input = peer.input() && self.local.input() && echoed.input == self.local.input;
        Ok(())
    }
}

impl State {
    fn receive_audio(&mut self, age: Duration, blocks: Vec<TimedBlock>) -> Result<()> {
        // Previous reply precedes this host transmission. Conservatively
        // bound network + pipe time without assuming synchronized clocks.
        let oldest = self.last_round.checked_sub(age);
        if self.status.audio
            && !blocks.is_empty()
            && (oldest.is_none_or(|t| t.elapsed() >= AUDIO_AGE)
                || self.blocks.len() + blocks.len() > BLOCKS)
        {
            self.set_audio(false);
        }
        if self.status.audio
            && let Some(start) = oldest
        {
            for block in blocks {
                if block.pts != self.next_pts || !valid_time(self.last_capture, block.captured_us) {
                    return Err("unexpected audio time".into());
                }
                self.next_pts += 480;
                self.last_capture = block.captured_us;
                self.blocks.push_back((start, block));
            }
        }
        Ok(())
    }
}

impl State {
    fn apply_actions(&mut self, answer: Answer) -> Result<()> {
        let mut next = self.status;
        if answer.reset || !answer.focused {
            next.release();
        }
        next.pad_focused = answer.focused;
        next.pointer = answer.pointer;
        for action in answer.actions {
            if !next.button(action) {
                return Err("invalid button transition".into());
            }
            next.events += 1;
            match action {
                Action::Left => next.position = (next.position - 1).max(-4),
                Action::Right => next.position = (next.position + 1).min(4),
                Action::A(_) | Action::B(_) => (),
            }
        }
        self.status = next;
        Ok(())
    }
}

impl Session {
    /// Serialize only under the current enrollment permit. Copy bounded
    /// data out of the state lock before the first potentially blocking I/O.
    pub(in crate::live) fn offer(
        &self,
        output: &mut impl Write,
        id: &SessionId,
        frame: Frame,
    ) -> Result<Challenge> {
        let mut bytes = [0; CHALLENGE];
        bytes[..IDENTITY].copy_from_slice(&identity(id, &frame));
        SystemRandom::new()
            .fill(&mut bytes[IDENTITY..48])
            .map_err(|_| "random source unavailable")?;
        let mut wire = Vec::with_capacity(CHALLENGE + 5 + BLOCKS * 976);
        {
            let mut s = self.0.lock();
            if self.0.role != Role::Host || s.status.phase == Phase::Ended {
                return Err("inactive host".into());
            }
            s.sent = s.local;
            s.sent.encode(&mut bytes[48..64]);
            s.peer.encode(&mut bytes[64..]);
            wire.extend_from_slice(&bytes);
            wire.push(s.blocks.len() as u8);
            let oldest = s.blocks.front().map_or(0, |(start, _)| age(*start));
            wire.extend_from_slice(&oldest.to_be_bytes());
            for (_, block) in s.blocks.drain(..) {
                wire.extend_from_slice(&block.pts.to_be_bytes());
                wire.extend_from_slice(&block.captured_us.unwrap_or(0).to_be_bytes());
                for sample in block.pcm {
                    wire.extend_from_slice(&sample.to_le_bytes());
                }
            }
        }
        let started = Instant::now();
        output.write_all(&wire)?;
        Ok(Challenge {
            bytes,
            frame,
            started,
        })
    }

    /// The laptop received the frame and wrote it to the decoder. Update
    /// audio and sample the pad under a fresh enrollment permit.
    pub(in crate::live) fn reply(
        &self,
        output: &mut impl Write,
        packet: Packet,
        roundtrip_us: Option<u64>,
    ) -> Result<()> {
        let mut wire = Vec::with_capacity(4 + CHALLENGE + 26 + ACTIONS);
        let Packet {
            challenge,
            blocks,
            age: packet_age,
        } = packet;
        wire.extend_from_slice(b"GPI1");
        wire.extend_from_slice(&challenge.bytes);
        {
            let mut s = self.0.lock();
            if self.0.role != Role::Laptop {
                return Err("inactive laptop".into());
            }
            s.update(
                Grants::decode(&challenge.bytes[48..64])?,
                Grants::decode(&challenge.bytes[64..])?,
                challenge.frame.tick,
                roundtrip_us,
            )?;
            s.receive_audio(packet_age, blocks)?;
            let mut local = [0; 16];
            s.sent = s.local;
            s.sent.encode(&mut local);
            wire.extend_from_slice(&local);
            let focused = u8::from(s.status.pad_focused);
            let reset = u8::from(s.status.input && s.reset);
            wire.push(focused | (reset << 1));
            if let Some((x, y)) = s.status.pointer {
                wire.extend_from_slice(&x.to_be_bytes());
                wire.extend_from_slice(&y.to_be_bytes());
            } else {
                wire.extend_from_slice(&ABSENT);
            }
            let oldest = s.actions.front().map_or(0, |(at, _)| age(*at));
            wire.extend_from_slice(&oldest.to_be_bytes());
            wire.push(s.actions.len() as u8);
            wire.extend(s.actions.drain(..).map(|(_, action)| action.code()));
            s.reset = false;
            s.last_round = Instant::now();
        }
        output.write_all(&wire)?;
        Ok(())
    }

    /// The host applies an entire valid action batch atomically. Recheck
    /// local grant and challenge age after the final byte, under the permit.
    pub(in crate::live) fn apply(&self, answer: Answer, roundtrip_us: Option<u64>) -> Result<()> {
        let mut s = self.0.lock();
        if self.0.role != Role::Host {
            return Err("inactive host".into());
        }
        // The reply may race Stop. Consume the bounded reply without
        // applying it so the worker can signal Stop at the next boundary.
        if s.requested {
            return Ok(());
        }
        s.update(
            answer.peer,
            Grants::decode(&answer.challenge.bytes[48..64])?,
            answer.challenge.frame.tick,
            roundtrip_us,
        )?;
        s.last_round = Instant::now();
        if answer.challenge.started.elapsed() + answer.age >= ROUND {
            s.set_input(false);
        }
        if s.status.input {
            s.apply_actions(answer)?;
        }
        Ok(())
    }
}
