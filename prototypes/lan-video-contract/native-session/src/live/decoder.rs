use super::{Frame, GpuMisses, Presenter, Result, ShareLength};
use std::io::{BufRead, BufReader, Read};
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};

// Match live::pending_limit in the native decoder. It may need the full
// window before producing output, and END to release the last pictures.
const PENDING: usize = 16;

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
            return Err("unexpected decoder tick".into());
        }
        self.released.try_send(())?;
        Ok(())
    }
}

pub(super) struct Receipt {
    frames: Vec<(u32, u64, u64)>,
    gpu_misses: Option<GpuMisses>,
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

impl Receipt {
    pub fn read(
        pipe: impl Read,
        length: ShareLength,
        presenter: Presenter,
        progress: Option<Progress>,
    ) -> Result<Self> {
        let mut input = BufReader::new(pipe);
        let mut frames = Vec::new();
        let (tag, mut gpu_misses) = match presenter {
            Presenter::Reference => ("FRAME", None),
            Presenter::D3d11 => ("GPU", Some(GpuMisses::default())),
        };
        let (mut last, mut painted) = (0, 0);
        loop {
            let mut line = String::new();
            (&mut input).take(96).read_line(&mut line)?;
            let line = line.strip_suffix('\n').ok_or("truncated line")?;
            let mut fields = line.strip_suffix('\r').unwrap_or(line).split(' ');
            match fields.next() {
                Some(kind) if kind == tag && frames.len() < length.ticks() as usize => {
                    let tick = number(fields.next())?.try_into()?;
                    let decoded = number(fields.next())?;
                    let paint = number(fields.next())?;
                    if let Some(misses) = &mut gpu_misses {
                        misses.record(paint, fields.next())?;
                    }
                    if tick >= length.ticks()
                        || decoded == 0
                        || decoded < last
                        || (paint != 0 && (paint < decoded || paint < painted))
                        || fields.next().is_some()
                    {
                        return Err("invalid frame receipt".into());
                    }
                    last = decoded;
                    painted = painted.max(paint);
                    if let Some(window) = &progress {
                        window.complete(tick)?;
                    }
                    frames.push((tick, decoded, paint));
                }
                Some("DONE")
                    if painted != 0
                        && number(fields.next())? == frames.len() as u64
                        && fields.next().is_none()
                        && input.fill_buf()?.is_empty() =>
                {
                    return Ok(Self { frames, gpu_misses });
                }
                _ => return Err("unexpected decoder receipt".into()),
            }
        }
    }

    pub fn verify(self, frames: &mut [Frame]) -> Result<Option<GpuMisses>> {
        if self.frames.len() != frames.len() {
            return Err("receipt count mismatch".into());
        }
        for ((tick, decoded, paint), frame) in self.frames.into_iter().zip(frames) {
            if tick != frame.tick {
                return Err("frame mismatch".into());
            }
            frame.decoded_us = Some(decoded);
            if paint != 0 {
                frame.paint_us = Some(paint);
            }
        }
        Ok(self.gpu_misses)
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
        writeln!(lines, "DONE {}", frames.len()).unwrap();
        let receipt =
            Receipt::read(lines.as_bytes(), ShareLength::Trial, Presenter::D3d11, None).unwrap();
        assert_eq!(
            receipt.verify(&mut frames).unwrap(),
            Some(GpuMisses {
                readiness: 1,
                busy: 2,
                occluded: 3,
                hidden: 4,
                superseded: 5,
                other: 6,
            })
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
            let lines = format!("GPU 0 10 12 accepted\nGPU 3 10 0 busy\n{bad}\nDONE 3\n");
            let result = Receipt::read(
                lines.as_bytes(),
                ShareLength::Trial,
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
            Receipt::read(s.as_bytes(), ShareLength::Trial, Presenter::D3d11, None)
                .and_then(|r| r.verify(&mut [frame(0)]))
        };
        assert_eq!(
            check("GPU 0 1 2 accepted\nDONE 1\n").unwrap(),
            Some(GpuMisses::default())
        );
        for bad in [
            "FRAME 0 1 2\nDONE 1\n",
            "GPU 0 1 0 hidden\nDONE 1\n",
            "GPU 1 1 2 accepted\nDONE 1\n",
            "GPU 0 1 2 accepted\nDONE 2\n",
            "GPU 0 1 2 accepted\nDONE 1\nx",
        ] {
            assert!(check(bad).is_err(), "{bad}");
        }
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
                    ShareLength::Trial,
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
            Receipt::read(s.as_bytes(), ShareLength::Trial, Presenter::Reference, None)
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
            "FRAME 0 1 2\nDONE 1\nx",
            "FRAME 0 1 2\nDONE 2\n",
            "FRAME 0 1 2 3\nDONE 1\n",
        ] {
            assert!(check(bad).is_err());
        }
    }
}
