use super::{Frame, Result, ShareLength};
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

pub(super) struct Receipt(Vec<(u32, u64, u64)>);

fn number(field: Option<&str>) -> Result<u64> {
    let s = field.ok_or("missing field")?;
    if !s.bytes().all(|b| b.is_ascii_digit()) {
        return Err("nondecimal field".into());
    }
    Ok(s.parse()?)
}

impl Receipt {
    pub fn read(pipe: impl Read, length: ShareLength, progress: Option<Progress>) -> Result<Self> {
        let mut input = BufReader::new(pipe);
        let mut frames = Vec::new();
        let (mut last, mut painted) = (0, 0);
        loop {
            let mut line = String::new();
            (&mut input).take(96).read_line(&mut line)?;
            let line = line.strip_suffix('\n').ok_or("truncated line")?;
            let mut fields = line.strip_suffix('\r').unwrap_or(line).split(' ');
            match fields.next() {
                Some("FRAME") if frames.len() < length.ticks() as usize => {
                    let tick = number(fields.next())?.try_into()?;
                    let decoded = number(fields.next())?;
                    let paint = number(fields.next())?;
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
                    return Ok(Self(frames));
                }
                _ => return Err("unexpected decoder receipt".into()),
            }
        }
    }

    pub fn verify(self, frames: &mut [Frame]) -> Result<()> {
        if self.0.len() != frames.len() {
            return Err("receipt count mismatch".into());
        }
        for ((tick, decoded, paint), frame) in self.0.into_iter().zip(frames) {
            if tick != frame.tick {
                return Err("frame mismatch".into());
            }
            frame.decoded_us = Some(decoded);
            if paint != 0 {
                frame.paint_us = Some(paint);
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
            assert!(Receipt::read(lines.as_bytes(), ShareLength::Trial, Some(progress)).is_err());
            assert_eq!(window.released.try_iter().count(), 2);
        }
    }

    #[test]
    fn require_exact_ticks_paint_and_receipt_eof() {
        let frame = Frame {
            tick: 0,
            source_us: 1,
            encoded_us: 2,
            bytes: 15,
            decoded_us: None,
            paint_us: None,
        };
        let check = |s: &str| {
            Receipt::read(s.as_bytes(), ShareLength::Trial, None)
                .and_then(|r| r.verify(&mut [frame]))
        };
        check("FRAME 0 1 2\r\nDONE 1\r\n").unwrap();
        for bad in [
            "",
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
