use super::{Audio, Block, Capture, Devices, Duration, Error, Output, Result};
use crate::paired::MAX_PACKET;
use std::thread::sleep;
use stream_io_audio_clock::{SAMPLE_RATE, SAMPLES};

const POLL: Duration = Duration::from_millis(1);
const SKEW_US: i64 = 20_000;
const STALE_US: u64 = 120_000;
const STEP: u32 = SAMPLES as u32;
// 65 minutes + short drain grace, 100 submissions per second. Keep
// metadata only. Account for any excess as missing paint matches.
const MAX_MARKS: usize = 400_000;

fn micros(samples: usize) -> u64 {
    samples as u64 * 1_000_000 / SAMPLE_RATE
}

// One block under construction, in addition to the current native packet.
// Keep the first sample's timestamp across packet boundaries. A silent
// interval must not splice an old fragment into a fresh block.
#[derive(Default)]
struct Packetizer {
    partial: Vec<i16>,
    first_us: u64,
}

impl Packetizer {
    fn assemble(
        &mut self,
        packet: &[i16],
        first: u64,
        mut emit: impl FnMut([i16; SAMPLES], u64) -> Result,
    ) -> Result {
        if !(1..=MAX_PACKET).contains(&packet.len()) || first == 0 {
            return Err(Error::Capture);
        }
        if !self.partial.is_empty()
            && first.abs_diff(self.first_us.saturating_add(micros(self.partial.len()))) > 1000
        {
            self.partial.clear();
        }
        let mut start = 0;
        while start < packet.len() {
            if self.partial.is_empty() {
                self.first_us = first.checked_add(micros(start)).ok_or(Error::Timing)?;
            }
            let n = (packet.len() - start).min(SAMPLES - self.partial.len());
            self.partial.extend_from_slice(&packet[start..start + n]);
            if self.partial.len() == SAMPLES {
                let pcm =
                    std::array::from_fn(|i| (i32::from(self.partial[i]) * 10_000 / 32768) as i16);
                emit(pcm, self.first_us)?;
                self.partial.clear();
            }
            start += n;
        }
        Ok(())
    }
}

fn cleanup(result: Result, close: Result) -> Result {
    match close {
        Ok(()) => result,
        // A dead endpoint cannot play. All COM references are released
        // before reporting Lost. Other cleanup errors forbid another route.
        Err(Error::OutputLost) => Err(Error::OutputLost),
        Err(_) => Err(Error::CleanupUnconfirmed),
    }
}

impl Audio {
    pub(super) fn send(&self, epoch: u64, mut source: impl Capture) -> Result {
        let run = (|| {
            if !self.activate(epoch) {
                return Ok(());
            }
            source.start()?;
            let mut packet = Vec::with_capacity(MAX_PACKET);
            let mut blocks = Packetizer::default();
            while self.current(epoch) {
                packet.clear();
                let Some(first) = source.packet(&mut packet)? else {
                    sleep(POLL);
                    continue;
                };
                blocks.assemble(&packet, first, |pcm, first_us| {
                    if !self.channel.push(epoch, pcm, first_us) {
                        return Err(Error::Cancelled);
                    }
                    self.panel.lock().unwrap().status.blocks += 1;
                    Ok(())
                })?;
            }
            Ok(())
        })();
        let run = match run {
            Err(Error::Cancelled) if !self.current(epoch) => Ok(()),
            other => other,
        };
        cleanup(run, source.close())
    }

    pub(super) fn receive(
        &self,
        epoch: u64,
        mut sink: impl Output,
        devices: &impl Devices,
        marks: &mut Vec<Mark>,
    ) -> Result {
        let run = self.play(epoch, &mut sink, devices, marks);
        cleanup(run, flush(&mut sink))
    }

    fn play(
        &self,
        epoch: u64,
        sink: &mut impl Output,
        devices: &impl Devices,
        marks: &mut Vec<Mark>,
    ) -> Result {
        if !self.activate(epoch) {
            return Ok(());
        }
        let mut started = false;
        let mut audible = false;
        let mut queued = None;
        let mut next = 0;
        let mut baseline = None;
        while self.current(epoch) {
            let pending = sink.pending()?;
            if pending > 2 * STEP {
                return Err(Error::Device);
            }
            if started && (pending == 0 || (audible && self.status().muted)) {
                if pending == 0 {
                    self.panel.lock().unwrap().status.underruns += 1;
                }
                flush(sink)?;
                started = false;
                audible = false;
                continue;
            }
            // Never queue more than two blocks on the device. Read no
            // more than one candidate ahead of the next slot.
            if pending > STEP {
                sleep(POLL);
                continue;
            }
            if queued.is_none() {
                queued = self.channel.pull(epoch);
            }
            let Some(block) = &queued else {
                sleep(POLL);
                continue;
            };
            if block.pts != next {
                return Err(Error::Timing);
            }
            let pad_us = micros(pending as usize);
            let render_us = devices
                .clock_us()?
                .checked_add(pad_us)
                .ok_or(Error::Timing)?;
            let age_us = block.arrived.elapsed().as_micros() as u64;
            let Some(offset) = offset_us(block, age_us, pad_us) else {
                self.panel.lock().unwrap().status.dropped += 1;
                queued = None;
                next += u64::from(STEP);
                continue;
            };
            if offset > SKEW_US {
                sleep(POLL);
                continue;
            }
            let status = self.status();
            // Always prime a new route silently, even after an immediate
            // local unmute. Host PCM is already limited to +/- 10,000.
            let gain = if status.muted || status.blocks == 0 {
                0
            } else {
                status.level
            };
            let stereo = block
                .pcm
                .map(|s| [(i32::from(s) * i32::from(gain) / 100) as i16; 2]);
            if !self.current(epoch) {
                break;
            }
            match sink.write(&stereo) {
                Err(Error::Starved) => continue, // next poll flushes, then checks age again
                other => other?,
            }
            if !started {
                if !self.current(epoch) {
                    break;
                }
                sink.start()?;
                started = true;
            }
            audible |= gain > 0;
            if marks.len() < MAX_MARKS {
                marks.push(Mark {
                    epoch,
                    tick: block.tick,
                    capture_delta: offset + (age_us + pad_us) as i64,
                    render_us,
                });
            }
            let mut panel = self.panel.lock().unwrap();
            let status = &mut panel.status;
            status.blocks += 1;
            status.offset_us = Some(offset);
            let change = offset.abs_diff(*baseline.get_or_insert(offset));
            status.drift_us = Some(status.drift_us.unwrap_or(0).max(change));
            queued = None;
            next += u64::from(STEP);
        }
        Ok(())
    }
}

fn flush(sink: &mut impl Output) -> Result {
    let stop = sink.stop();
    let reset = sink.reset();
    match (stop, reset) {
        (Ok(()), Ok(())) => Ok(()),
        (Err(Error::OutputLost), Ok(()) | Err(Error::OutputLost))
        | (Ok(()), Err(Error::OutputLost)) => Err(Error::OutputLost),
        _ => Err(Error::CleanupUnconfirmed),
    }
}

// Positive = audio leads. Use two same-host deltas, never differences
// between absolute host and laptop clocks. This live estimate treats
// video receipt as the video marker. Late blocks are dropped, early
// blocks wait. Physical device latency remains unknown.
fn offset_us(block: &Block, age_us: u64, padding_us: u64) -> Option<i64> {
    // A refresh has no new acquisition. Use this picture's encode time
    // for both live scheduling and the host delta retained in Mark.
    let video_us = block.refresh_encoded_us.unwrap_or(block.source_us);
    let delta = i128::from(block.captured_us?) - i128::from(video_us);
    if age_us >= STALE_US || delta.abs() > i128::from(STALE_US) {
        return None;
    }
    let offset = delta as i64 - (age_us + padding_us) as i64;
    (offset >= -SKEW_US).then_some(offset)
}

pub struct Mark {
    pub epoch: u64,
    pub tick: u32,
    pub(super) capture_delta: i64,
    pub(super) render_us: u64,
}

impl Mark {
    /// Replace receipt with the paired decoder's successful paint timestamp.
    /// This is a submission estimate, not proof of device consumption.
    pub fn paint_offset(&self, paint_us: u64) -> Option<i64> {
        (i128::from(self.capture_delta) + i128::from(paint_us) - i128::from(self.render_us))
            .try_into()
            .ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    #[test]
    fn separate_packet_timestamps_and_limited_gain() {
        let mut packetizer = Packetizer::default();
        let mut got = Vec::new();
        let mut emit = |pcm, stamp| {
            got.push((pcm, stamp));
            Ok(())
        };
        packetizer
            .assemble(&[i16::MIN; 240], 1_000, &mut emit)
            .unwrap();
        packetizer
            .assemble(&[i16::MAX; 720], 6_000, &mut emit)
            .unwrap();
        packetizer.assemble(&[100; 240], 16_000, &mut emit).unwrap();
        packetizer.assemble(&[0; 480], 50_000, &mut emit).unwrap();
        assert_eq!(got.len(), 3);
        assert_eq!(got[0].0[0], -10_000);
        assert_eq!(got[0].0[479], 9999);
        assert_eq!(got[0].1, 1_000);
        assert_eq!(got[1].1, 11_000);
        assert_eq!(got[2], ([0; 480], 50_000));
        assert_eq!(
            packetizer.assemble(&[], 100, |_, _| Ok(())),
            Err(Error::Capture)
        );
    }

    #[test]
    fn guard_receipt_timing_and_compare_paint_on_distinct_clocks() {
        let mut block = Block {
            pcm: [0; 480],
            pts: 0,
            captured_us: Some(550_000),
            source_us: 500_000,
            refresh_encoded_us: None,
            tick: 8,
            arrived: Instant::now(),
        };
        assert_eq!(offset_us(&block, 1_000, 10_000), Some(39_000));
        assert_eq!(offset_us(&block, 20_000, 10_000), Some(20_000));
        assert_eq!(offset_us(&block, 60_000, 10_000), Some(-20_000));
        assert_eq!(offset_us(&block, 60_001, 10_000), None);
        block.captured_us = Some(620_000);
        assert_eq!(offset_us(&block, 120_000, 0), None);
        block.captured_us = Some(u64::MAX);
        assert_eq!(offset_us(&block, 0, 0), None);
        block.captured_us = None;
        assert_eq!(offset_us(&block, 0, 0), None);
        block.refresh_encoded_us = Some(900_000);
        assert_eq!(offset_us(&block, 0, 0), None);
        block.captured_us = Some(block.source_us);
        assert_eq!(offset_us(&block, 0, 0), None);
        block.captured_us = Some(900_000);
        assert_eq!(offset_us(&block, 10_000, 10_000), Some(-20_000));
        assert_eq!(offset_us(&block, 10_001, 10_000), None);
        block.captured_us = Some(1_020_000);
        assert_eq!(offset_us(&block, 119_999, 0), Some(1));
        assert_eq!(offset_us(&block, 120_000, 0), None);
        block.captured_us = Some(1_020_001);
        assert_eq!(offset_us(&block, 119_999, 0), None);
        let mark = Mark {
            epoch: 5,
            tick: 1,
            capture_delta: 5000,
            render_us: 10_000_000,
        };
        assert_eq!(mark.paint_offset(9_997_000), Some(2000));
        assert_eq!(mark.paint_offset(9_980_000), Some(-15000));
    }
}
