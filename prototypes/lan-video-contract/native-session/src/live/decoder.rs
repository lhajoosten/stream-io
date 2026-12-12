use super::{Frame, Result, ShareLength};
use std::io::{BufRead, BufReader, Read};

pub(super) struct Receipt(Vec<(u32, u64, u64)>);

fn number(field: Option<&str>) -> Result<u64> {
    let s = field.ok_or("missing field")?;
    if !s.bytes().all(|b| b.is_ascii_digit()) {
        return Err("nondecimal field".into());
    }
    Ok(s.parse()?)
}

impl Receipt {
    pub fn read(pipe: impl Read, length: ShareLength) -> Result<Self> {
        let mut input = BufReader::new(pipe);
        let mut frames = Vec::new();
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
                        || (paint != 0 && paint < decoded)
                        || fields.next().is_some()
                    {
                        return Err("invalid frame receipt".into());
                    }
                    frames.push((tick, decoded, paint));
                }
                Some("DONE")
                    if number(fields.next())? == frames.len() as u64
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
        let (mut last, mut painted) = (0, 0);
        for ((tick, decoded, paint), frame) in self.0.into_iter().zip(frames) {
            if tick != frame.tick || decoded < last || (paint != 0 && paint < painted) {
                return Err("frame mismatch".into());
            }
            last = decoded;
            frame.decoded_us = Some(decoded);
            if paint != 0 {
                painted = paint;
                frame.paint_us = Some(paint);
            }
        }
        if painted == 0 {
            return Err("missing software paint".into());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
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
            Receipt::read(s.as_bytes(), ShareLength::Trial).and_then(|r| r.verify(&mut [frame]))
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
