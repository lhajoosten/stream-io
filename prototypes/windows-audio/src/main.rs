#![forbid(unsafe_code)]

use std::process::ExitCode;
use stream_io_audio_clock::{Block, Counters, Error, Playout, SAMPLE_RATE, SAMPLES};

const SECONDS: u64 = 30;
const MARKERS: u64 = 60 * SECONDS;
const BLOCKS: u64 = SAMPLE_RATE * SECONDS / SAMPLES as u64;
const OFFSET_LIMIT: u64 = 960;
const DRIFT_LIMIT: u64 = 240;
const RATE_PPM: i32 = 100;

// 375 Hz triangle at ±12,000. Its 128-sample period spans block boundaries.
fn tone(index: u64) -> i16 {
    let phase = (index % 128) as i16;
    375 * ((phase - 64).abs() - 32)
}

fn source(block: u64) -> Block {
    let pts = block * SAMPLES as u64;
    Block {
        pts,
        pcm: std::array::from_fn(|i| tone(pts + i as u64)),
    }
}

#[derive(Default)]
struct Report {
    samples: u64,
    mismatches: u64,
    markers: u64,
    first: i64,
    last: i64,
    peak: u64,
    drift: u64,
    counters: Counters,
}

impl Report {
    fn observe(&mut self, offset: i64) {
        if self.markers == 0 {
            self.first = offset;
        }
        self.markers += 1;
        self.last = offset;
        self.peak = self.peak.max(offset.unsigned_abs());
        self.drift = self.drift.max(offset.abs_diff(self.first));
    }

    fn passes(&self) -> bool {
        self.samples == SAMPLE_RATE * SECONDS
            && self.mismatches == 0
            && self.counters.underruns == 0
            && self.counters.overruns == 0
            && self.markers == MARKERS
            && self.peak <= OFFSET_LIMIT
            && self.drift <= DRIFT_LIMIT
    }

    fn consume(&mut self, block: Block, ppm: i32) {
        let start = self.samples;
        for (i, sample) in block.pcm.into_iter().enumerate() {
            let expected = match self.samples / SAMPLE_RATE {
                1..15 => tone(self.samples),
                15..29 => tone(self.samples) / 2,
                _ => 0,
            };
            if block.pts + i as u64 != self.samples || sample != expected {
                self.mismatches += 1;
            }
            self.samples += 1;
        }
        // The video schedule advances independently of the audio media PTS.
        // Locate each presentation marker in the stream consumed by the sink.
        while self.markers < MARKERS {
            let video_pts = self.markers * SAMPLE_RATE / 60;
            let position = video_pts * (1_000_000 + i64::from(ppm)) as u64 / 1_000_000;
            if position >= self.samples {
                break;
            }
            let audio_pts = block.pts + (position - start);
            self.observe(audio_pts as i64 - video_pts as i64);
        }
    }
}

fn rehearse(ppm: i32) -> Result<Report, Error> {
    let mut report = Report::default();
    let mut audio = Playout::default();
    audio.approve()?;
    audio.resume_at(0)?;
    audio.push(source(0))?;
    for block in 0..BLOCKS {
        if block + 1 < BLOCKS {
            audio.push(source(block + 1))?;
        }
        match block {
            100 => audio.set_muted(false),
            1500 => audio.set_volume(50)?,
            2900 => audio.set_muted(true),
            _ => {}
        }
        report.consume(audio.render()?, ppm);
    }
    audio.disconnect();
    report.counters = audio.counters();
    Ok(report)
}

fn main() -> ExitCode {
    let run = match rehearse(RATE_PPM) {
        Ok(run) => run,
        Err(error) => {
            eprintln!("synthetic audio stopped: {error:?}");
            return ExitCode::FAILURE;
        }
    };
    println!(
        "synthetic rate_ppm={RATE_PPM} samples={} mismatches={} markers={} \
         first_ticks={} last_ticks={} peak_abs_ticks={} peak_drift_ticks={} \
         underruns={} overruns={} max_queued={} pass={}",
        run.samples,
        run.mismatches,
        run.markers,
        run.first,
        run.last,
        run.peak,
        run.drift,
        run.counters.underruns,
        run.counters.overruns,
        run.counters.high_water,
        run.passes()
    );
    if run.passes() {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn actual_pcm_crosses_callbacks_and_detects_corruption() {
        let mut block = source(1);
        assert_eq!(&block.pcm[..3], &[0, 375, 750]);
        assert_eq!(block.pcm[32], 12_000);
        assert_eq!(block.pcm[96], -12_000);
        let mut run = Report::default();
        let mut first = source(0);
        first.pcm.fill(0);
        first.pcm[43] = 1;
        run.consume(first, 0);
        assert_eq!(run.mismatches, 1);
        block.pcm.fill(0);
        block.pts += 1;
        run.consume(block, 0);
        assert_eq!(run.mismatches, 1 + SAMPLES as u64);
        assert_eq!(run.last, 1);
    }

    #[test]
    fn signed_rate_skew_and_missing_markers() {
        let fast = rehearse(RATE_PPM).unwrap();
        assert!(fast.passes());
        assert_eq!(
            (fast.markers, fast.first, fast.last, fast.drift),
            (1800, 0, 143, 143)
        );
        assert_eq!(fast.counters.high_water, 2);
        let slow = rehearse(-200).unwrap();
        assert_eq!((slow.last, slow.drift), (-288, 288));
        assert!(!slow.passes());
        let incomplete = rehearse(1000).unwrap();
        assert!(incomplete.markers < MARKERS);
        assert!(!incomplete.passes());
    }

    #[test]
    fn limits_include_boundaries_and_keep_transient_peaks() {
        let transient = |initial, spike| {
            let mut run = Report {
                samples: SAMPLE_RATE * SECONDS,
                ..Report::default()
            };
            for marker in 0..MARKERS {
                run.observe(if marker == 1 { spike } else { initial });
            }
            run
        };
        let limit = transient(-720, -960);
        assert_eq!((limit.peak, limit.drift), (960, 240));
        assert!(limit.passes());
        assert!(!transient(721, 961).passes());
        assert!(!transient(0, -241).passes());
    }
}
