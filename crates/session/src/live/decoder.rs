use super::{Frame, GpuMisses, PresentationStats, Presenter, Result, ShareLength};
use std::io::{BufRead, BufReader, Read};
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};

#[derive(Debug)]
pub(super) enum ReceiptError {
    UnexpectedTick,
    InvalidFrame,
    UnexpectedReceipt,
    FrameMismatch,
    CountMismatch,
}

impl std::fmt::Display for ReceiptError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::UnexpectedTick => "unexpected decoder tick",
            Self::InvalidFrame => "invalid frame receipt",
            Self::UnexpectedReceipt => "unexpected decoder receipt",
            Self::FrameMismatch => "frame mismatch",
            Self::CountMismatch => "receipt count mismatch",
        })
    }
}

impl std::error::Error for ReceiptError {}

// Match live::pending_limit in the native decoder. It may need the full
// window before producing output, and END to release the last pictures.
const PENDING: usize = 16;
const LINE_LIMIT: u64 = 96;

pub(super) struct Window {
    initial: usize,
    submitted: SyncSender<u32>,
    released: Receiver<()>,
}

pub(super) struct Progress {
    submitted: Receiver<u32>,
    released: SyncSender<()>,
}

pub(super) fn window() -> (Window, Progress) {
    let (ticks, submitted) = sync_channel(PENDING);
    let (released, slots) = sync_channel(PENDING);
    (
        Window {
            initial: PENDING,
            submitted: ticks,
            released: slots,
        },
        Progress {
            submitted,
            released,
        },
    )
}

impl Window {
    pub fn reserve(&mut self, tick: u32) -> Result<()> {
        if self.initial > 0 {
            self.initial -= 1;
        } else {
            // Part of the supervised decoder write. Stop or timeout kills
            // the child, closing stdout and dropping the reader's sender.
            self.released.recv()?;
        }
        // Register before writing so even an immediate reply can match.
        self.submitted.try_send(tick)?;
        Ok(())
    }
}

impl Progress {
    fn complete(&self, tick: u32) -> Result<()> {
        // Never block the stdout reader, even during teardown. The final
        // PENDING releases fit without the worker needing to consume them.
        if self.submitted.try_recv()? != tick {
            return Err(ReceiptError::UnexpectedTick.into());
        }
        self.released.try_send(())?;
        Ok(())
    }
}

pub(super) struct Receipt {
    frames: Vec<(u32, u64, u64)>,
    gpu: Option<(GpuMisses, PresentationStats)>,
}

impl GpuMisses {
    fn record(&mut self, present: u64, reason: Option<&str>) -> Result<()> {
        match (present, reason) {
            (1.., Some("accepted")) => (),
            (0, Some("readiness")) => self.readiness += 1,
            (0, Some("busy")) => self.busy += 1,
            (0, Some("occluded")) => self.occluded += 1,
            (0, Some("hidden")) => self.hidden += 1,
            (0, Some("superseded")) => self.superseded += 1,
            (0, Some("other")) => self.other += 1,
            _ => return Err("invalid GPU receipt reason".into()),
        }
        Ok(())
    }
}

fn number(field: Option<&str>) -> Result<u64> {
    let s = field.ok_or("missing field")?;
    if !s.bytes().all(|b| b.is_ascii_digit()) {
        return Err("nondecimal field".into());
    }
    Ok(s.parse()?)
}

impl PresentationStats {
    fn parse<'a>(
        mut fields: impl Iterator<Item = &'a str>,
        readiness: usize,
        accepted: usize,
    ) -> Result<Self> {
        let stats = Self::read_fields(&mut fields)?;
        if fields.next().is_some()
            // The complete synthetic transfer (including decoder drain)
            // must fit this budget, even if a slot wait overruns a frame.
            || u128::from(stats.wait_p95_us) > ShareLength::Trial.transfer().as_micros()
            || !stats.consistent_counts(readiness, accepted)
        {
            return Err("invalid GPU statistics".into());
        }
        Ok(stats)
    }
    fn read_fields<'a>(fields: &mut impl Iterator<Item = &'a str>) -> Result<Self> {
        Ok(Self {
            wait_p95_us: number(fields.next())?,
            expired: number(fields.next())?.try_into()?,
            wake_limit: number(fields.next())?.try_into()?,
            observed: number(fields.next())?.try_into()?,
            intervals: number(fields.next())?.try_into()?,
            refresh_p95: number(fields.next())?.try_into()?,
        })
    }

    fn consistent_counts(&self, readiness: usize, accepted: usize) -> bool {
        self.expired <= readiness
            && self.wake_limit <= readiness - self.expired
            && self.observed <= accepted
            && self.intervals <= self.observed.saturating_sub(1)
            && (self.intervals == 0) == (self.refresh_p95 == 0)
    }
}

impl Receipt {
    pub fn read(
        pipe: impl Read,
        ticks: u32,
        presenter: Presenter,
        progress: Option<Progress>,
    ) -> Result<Self> {
        let mut input = BufReader::new(pipe);
        let mut reader = ReceiptReader::new(ticks, presenter, progress);
        loop {
            let mut line = String::new();
            (&mut input).take(LINE_LIMIT).read_line(&mut line)?;
            let line = line.strip_suffix('\n').ok_or("truncated line")?;
            if reader.accept(line, &mut input)? {
                return Ok(Self {
                    frames: reader.frames,
                    gpu: reader.gpu,
                });
            }
        }
    }

    pub fn verify(self, frames: &mut [Frame]) -> Result<Option<(GpuMisses, PresentationStats)>> {
        if self.frames.len() != frames.len() {
            return Err(ReceiptError::CountMismatch.into());
        }
        for ((tick, decoded, paint), frame) in self.frames.into_iter().zip(frames) {
            if tick != frame.tick {
                return Err(ReceiptError::FrameMismatch.into());
            }
            frame.decoded_us = Some(decoded);
            if paint != 0 {
                frame.paint_us = Some(paint);
            }
        }
        Ok(self.gpu)
    }
}

struct ReceiptReader {
    ticks: u32,
    tag: &'static str,
    progress: Option<Progress>,
    frames: Vec<(u32, u64, u64)>,
    gpu_misses: Option<GpuMisses>,
    gpu: Option<(GpuMisses, PresentationStats)>,
    accepted: usize,
    last: u64,
    painted: u64,
}

impl ReceiptReader {
    fn new(ticks: u32, presenter: Presenter, progress: Option<Progress>) -> Self {
        let (tag, gpu_misses) = match presenter {
            Presenter::Reference => ("FRAME", None),
            Presenter::D3d11 => ("GPU", Some(GpuMisses::default())),
        };
        Self {
            ticks,
            tag,
            progress,
            frames: Vec::new(),
            gpu_misses,
            gpu: None,
            accepted: 0,
            last: 0,
            painted: 0,
        }
    }

    fn accept(&mut self, line: &str, input: &mut impl BufRead) -> Result<bool> {
        let mut fields = line.strip_suffix('\r').unwrap_or(line).split(' ');
        match fields.next() {
            Some(kind) if self.can_read_frame(kind) => {
                self.frame(fields)?;
                Ok(false)
            }
            Some("STATS") if self.can_read_stats(line) => {
                let misses = self.gpu_misses.ok_or("unexpected GPU statistics")?;
                let stats = PresentationStats::parse(fields, misses.readiness, self.accepted)?;
                self.gpu = Some((misses, stats));
                Ok(false)
            }
            Some("DONE") if self.done(fields, input)? => Ok(true),
            _ => Err(ReceiptError::UnexpectedReceipt.into()),
        }
    }

    fn can_read_frame(&self, kind: &str) -> bool {
        kind == self.tag && self.gpu.is_none() && self.frames.len() < self.ticks as usize
    }

    fn can_read_stats(&self, line: &str) -> bool {
        self.gpu.is_none() && self.accepted > 0 && line.len() + 1 < LINE_LIMIT as usize
    }

    fn done<'a>(
        &self,
        mut fields: impl Iterator<Item = &'a str>,
        input: &mut impl BufRead,
    ) -> Result<bool> {
        Ok(self.gpu.is_some() == self.gpu_misses.is_some()
            && self.painted != 0
            && number(fields.next())? == self.frames.len() as u64
            && fields.next().is_none()
            && input.fill_buf()?.is_empty())
    }

    fn frame<'a>(&mut self, mut fields: impl Iterator<Item = &'a str>) -> Result<()> {
        let tick = number(fields.next())?.try_into()?;
        let decoded = number(fields.next())?;
        let paint = number(fields.next())?;
        if let Some(misses) = &mut self.gpu_misses {
            misses.record(paint, fields.next())?;
            self.accepted += usize::from(paint != 0);
        }
        if !self.valid_frame(tick, decoded, paint) || fields.next().is_some() {
            return Err(ReceiptError::InvalidFrame.into());
        }
        self.last = decoded;
        self.painted = self.painted.max(paint);
        if let Some(window) = &self.progress {
            window.complete(tick)?;
        }
        self.frames.push((tick, decoded, paint));
        Ok(())
    }
    fn valid_frame(&self, tick: u32, decoded: u64, paint: u64) -> bool {
        tick < self.ticks
            && decoded != 0
            && decoded >= self.last
            && (paint == 0 || (paint >= decoded && paint >= self.painted))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fmt::Write;

    fn frame(tick: u32) -> Frame {
        Frame {
            tick,
            source_us: 1,
            encoded_us: 2,
            bytes: 15,
            decoded_us: None,
            paint_us: None,
        }
    }

    #[test]
    fn malformed_receipt_preserves_typed_diagnostic() {
        let error = Receipt::read("FRAME 0 2 1\n".as_bytes(), 1, Presenter::Reference, None)
            .err()
            .expect("paint before decode must fail");
        assert_eq!(error.to_string(), "invalid frame receipt");
        assert_eq!(
            super::super::evidence::classify(error.as_ref()),
            (super::super::evidence::Cause::InvalidReceipt, None)
        );
    }

    #[test]
    fn each_withheld_gpu_marker_has_exactly_one_local_reason() {
        let mut lines = String::from("GPU 0 10 12 accepted\n");
        let mut frames = vec![frame(0)];
        for (i, reason) in [
            "readiness",
            "busy",
            "occluded",
            "hidden",
            "superseded",
            "other",
        ]
        .into_iter()
        .enumerate()
        {
            for _ in 0..=i {
                let tick = 2 * frames.len() as u32;
                writeln!(lines, "GPU {tick} 13 0 {reason}").unwrap();
                frames.push(frame(tick));
            }
        }
        writeln!(lines, "STATS 15 1 0 1 0 0\nDONE {}", frames.len()).unwrap();
        let receipt = Receipt::read(
            lines.as_bytes(),
            ShareLength::Trial.ticks(),
            Presenter::D3d11,
            None,
        )
        .unwrap();
        assert_eq!(
            receipt.verify(&mut frames).unwrap().unwrap().0,
            GpuMisses {
                readiness: 1,
                busy: 2,
                occluded: 3,
                hidden: 4,
                superseded: 5,
                other: 6,
            }
        );
        assert_eq!(frames[0].paint_us, Some(12));
        assert!(
            frames[1..]
                .iter()
                .all(|f| f.decoded_us == Some(13) && f.paint_us.is_none())
        );
    }

    #[test]
    fn invalid_gpu_receipts_never_release_a_slot() {
        for bad in [
            "FRAME 5 11 13",
            "GPU 5 11 13",
            "GPU 5 11 0 accepted",
            "GPU 5 11 13 busy",
            "GPU 5 11 0 unknown",
            "GPU 5 11 0 Busy",
            "GPU 5 11 0  hidden",
            "GPU 5 11 0 other extra",
            "GPU 5 11 13 accepted ",
            "GPU 5 11 11 accepted", // regression across a withheld picture
            "GPU 5 9 0 hidden",
            "GPU 3 11 0 superseded", // duplicate
            "GPU 4 11 0 busy",       // skipped tick
        ] {
            let (mut window, progress) = window();
            for tick in [0, 3, 5] {
                window.reserve(tick).unwrap();
            }
            let lines = format!(
                "GPU 0 10 12 accepted\nGPU 3 10 0 busy\n{bad}\nSTATS 0 0 0 0 0 0\nDONE 3\n"
            );
            let result = Receipt::read(
                lines.as_bytes(),
                ShareLength::Trial.ticks(),
                Presenter::D3d11,
                Some(progress),
            );
            assert!(result.is_err(), "{bad}");
            assert_eq!(window.released.try_iter().count(), 2, "{bad}");
        }
    }

    #[test]
    fn gpu_trial_requires_an_acceptance_and_exact_completion() {
        let check = |s: &str| {
            Receipt::read(
                s.as_bytes(),
                ShareLength::Trial.ticks(),
                Presenter::D3d11,
                None,
            )
            .and_then(|r| r.verify(&mut [frame(0)]))
        };
        assert_eq!(
            check("GPU 0 1 2 accepted\nSTATS 0 0 0 0 0 0\nDONE 1\n").unwrap(),
            Some((GpuMisses::default(), PresentationStats::default()))
        );
        for bad in [
            "FRAME 0 1 2\nDONE 1\n",
            "GPU 0 1 0 hidden\nSTATS 0 0 0 0 0 0\nDONE 1\n",
            "GPU 1 1 2 accepted\nSTATS 0 0 0 0 0 0\nDONE 1\n",
            "GPU 0 1 2 accepted\nSTATS 0 0 0 0 0 0\nDONE 2\n",
            "GPU 0 1 2 accepted\nSTATS 0 0 0 0 0 0\nDONE 1\nx",
            "GPU 0 1 2 accepted\nDONE 1\n",
            "GPU 0 1 2 accepted\nDONE 1\nSTATS 0 0 0 0 0 0\n",
            "STATS 0 0 0 0 0 0\nGPU 0 1 2 accepted\nDONE 1\n",
            "GPU 0 1 2 accepted\nSTATS 0 0 0 0 0 0\nSTATS 0 0 0 0 0 0\nDONE 1\n",
        ] {
            assert!(check(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn gpu_statistics_require_bounded_fields_and_consistent_counts() {
        let read = |fields: &str| {
            let lines = format!(
                "GPU 0 1 2 accepted\nGPU 1 3 0 readiness\nGPU 2 4 5 accepted\nGPU 3 6 7 accepted\nSTATS {fields}\r\nDONE 4\r\n"
            );
            Receipt::read(
                lines.as_bytes(),
                ShareLength::Trial.ticks(),
                Presenter::D3d11,
                None,
            )
            .and_then(|r| r.verify(&mut [frame(0), frame(1), frame(2), frame(3)]))
        };
        // One disjoint period can leave fewer than observed - 1 valid gaps.
        assert_eq!(
            read("20000 0 1 3 1 2").unwrap().unwrap().1,
            PresentationStats {
                wait_p95_us: 20000,
                expired: 0,
                wake_limit: 1,
                observed: 3,
                intervals: 1,
                refresh_p95: 2,
            }
        );
        for fields in [
            "0 0 0 0 0",
            "0 0 0 0 0 0 0",
            "0 0 0 0 0 0 ",
            "0  0 0 0 0 0",
            "0 0 +1 0 0 0",
            "-1 0 0 0 0 0",
            "0 0 0 a 0 0",
            "0 0 0 1\t0 0",
            "18446744073709551616 0 0 0 0 0",
            "30000001 0 0 0 0 0", // exceeds the entire transfer budget
            "0 18446744073709551615 1 0 0 0",
            "0 0 0 2 1 4294967296",
            "0 1 1 0 0 0", // both subsets claim the only readiness miss
            "0 2 0 0 0 0",
            "0 0 2 0 0 0",
            "0 0 0 4 0 0", // only three acceptances
            "0 0 0 0 1 1",
            "0 0 0 2 2 1",
            "0 0 0 2 1 0",
            "0 0 0 2 0 1",
        ] {
            assert!(read(fields).is_err(), "{fields}");
        }
        let oversized = format!("{} 0 0 0 0 0", "0".repeat(78));
        assert!(read(&oversized).is_err()); // 96 bytes including STATS and CRLF
    }

    #[test]
    fn gpu_statistics_cannot_precede_more_frames_or_release_a_slot() {
        let (mut window, progress) = window();
        window.reserve(0).unwrap();
        window.reserve(1).unwrap();
        let lines = "GPU 0 1 2 accepted\nSTATS 0 0 0 0 0 0\nGPU 1 3 4 accepted\nDONE 2\n";
        assert!(
            Receipt::read(
                lines.as_bytes(),
                ShareLength::Trial.ticks(),
                Presenter::D3d11,
                Some(progress)
            )
            .is_err()
        );
        assert_eq!(window.released.try_iter().count(), 1);
    }

    #[test]
    fn only_valid_ordered_receipts_release_capacity() {
        let (empty, progress) = window();
        assert!(progress.complete(0).is_err());
        assert!(empty.released.try_recv().is_err());
        for bad in [
            "FRAME 3 11 13\n", // duplicate
            "FRAME 4 11 13\n", // skipped tick
            "FRAME 5 9 13\n",  // decode regression
            "FRAME 5 11 11\n", // paint regression across a hidden frame
            "FRAME 5 11 10\n", // paint before decode
            "FRAME 5 11 13 extra\n",
            "FRAME 5 11 13",
        ] {
            let (mut window, progress) = window();
            for tick in [0, 3, 5] {
                window.reserve(tick).unwrap();
            }
            let lines = format!("FRAME 0 10 12\nFRAME 3 10 0\n{bad}");
            assert!(
                Receipt::read(
                    lines.as_bytes(),
                    ShareLength::Trial.ticks(),
                    Presenter::Reference,
                    Some(progress)
                )
                .is_err()
            );
            assert_eq!(window.released.try_iter().count(), 2);
        }
    }

    #[test]
    fn require_exact_ticks_paint_and_receipt_eof() {
        let check = |s: &str| {
            Receipt::read(
                s.as_bytes(),
                ShareLength::Trial.ticks(),
                Presenter::Reference,
                None,
            )
            .and_then(|r| r.verify(&mut [frame(0)]))
        };
        assert_eq!(check("FRAME 0 1 2\r\nDONE 1\r\n").unwrap(), None);
        for bad in [
            "",
            "GPU 0 1 2 accepted\nDONE 1\n",
            "DONE 0\n",
            "FRAME 1 2 3\nDONE 1\n",
            "FRAME 0 2 1\nDONE 1\n",
            "FRAME 0 2 0\nDONE 1\n",
            "FRAME 0 1 2\nDONE 1",
            "FRAME 0 1 2\nSTATS 0 0 0 0 0 0\nDONE 1\n",
            "FRAME 0 1 2\nDONE 1\nx",
            "FRAME 0 1 2\nDONE 2\n",
            "FRAME 0 1 2 3\nDONE 1\n",
        ] {
            assert!(check(bad).is_err());
        }
    }
}
