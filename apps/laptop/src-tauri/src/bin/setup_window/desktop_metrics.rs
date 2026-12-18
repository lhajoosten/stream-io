//! Completed GDI desktop sessions only. Summarize after teardown on the
//! worker. Keep all timestamps local and only expose bounded aggregates.
use super::{Report, Role};
use stream_io_native_session::live::{Probe, TransportMeasurements};

// Sample count, nearest-rank p95 and p99, max (all µs), earliest tick
// attaining that max. The gap belongs to the later painted picture.
pub(super) type Stage = Option<(usize, u64, u64, u64, u32)>;
pub type MetricsV1 = (
    // Acquisitions, paints of first pictures only, receiver handoff,
    // first tick after the longest skipped run, if present.
    (usize, Option<usize>, Stage, Option<u32>),
    Option<u64>, // Host span from first picture send to last picture ACK.
    Stage,       // Source to encoded, first picture of each acquisition.
    Stage,       // Encoded to send.
    Stage,       // Picture exchange, including decoder handoff and ACK.
    Stage,       // Received to decoded.
    Stage,       // Decoded to GDI paint.
    Stage,       // Between consecutive credited GDI paints.
    Stage,       // Full-window ACK wait.
    Stage,       // TLS write.
    Option<u32>, // Local TCP RTT estimate in µs.
    Option<u32>, // Local retransmitted bytes.
);

#[derive(Copy, Clone, Default, Debug, PartialEq, Eq)]
pub(super) struct Metrics {
    pub(super) acquisitions: usize,
    pub(super) acquisition_paints: Option<usize>,
    pub(super) handoff: Stage,
    pub(super) skip_end: Option<u32>,
    pub(super) active: Option<u64>,
    pub(super) source: Stage,
    pub(super) queued: Stage,
    pub(super) exchange: Stage,
    pub(super) decode: Stage,
    pub(super) paint: Stage,
    pub(super) gap: Stage,
    pub(super) ack_wait: Stage,
    pub(super) tls_write: Stage,
    pub(super) tcp_rtt_us: Option<u32>,
    pub(super) retransmitted_bytes: Option<u32>,
}

impl Metrics {
    pub(super) fn into_v1(self) -> MetricsV1 {
        (
            (
                self.acquisitions,
                self.acquisition_paints,
                self.handoff,
                self.skip_end,
            ),
            self.active,
            self.source,
            self.queued,
            self.exchange,
            self.decode,
            self.paint,
            self.gap,
            self.ack_wait,
            self.tls_write,
            self.tcp_rtt_us,
            self.retransmitted_bytes,
        )
    }
}

const MAX_SAFE_INTEGER: u64 = (1 << 53) - 1;

fn summary(samples: impl Iterator<Item = (u32, u64)>) -> Stage {
    let mut values = Vec::new();
    let mut worst = None;
    for (tick, us) in samples.filter(|(_, us)| *us <= MAX_SAFE_INTEGER) {
        if worst.is_none_or(|(max, _)| us > max) {
            worst = Some((us, tick));
        }
        values.push(us);
    }
    let (max, tick) = worst?;
    let n = values.len();
    // ceil(n * (1 - 1/k)) = n - floor(n/k). Reuse one stage buffer.
    let p95 = *values.select_nth_unstable(n - n / 20 - 1).1;
    let p99 = *values.select_nth_unstable(n - n / 100 - 1).1;
    Some((n, p95, p99, max, tick))
}

fn micros(ticks: u64, hz: u64) -> Option<u64> {
    (u128::from(ticks) * 1_000_000)
        .checked_div(hz.into())?
        .try_into()
        .ok()
}

// Frames are ordered by packet, not by scheduled tick. A partial set of
// probes cannot safely identify which exchanges belong to which frames.
fn pictures(report: &Report, pipelined: bool) -> &[Probe] {
    let timing = &report.timing;
    match timing.probes.as_slice() {
        [_pre, packets @ .., _end, _post]
            if packets.len() == report.frames.len() && timing.ordered(pipelined) =>
        {
            packets
        }
        _ => &[],
    }
}

// Only the first picture of each acquisition can earn credit. The span
// runs between its first and last credited GDI markers, excluding neither
// gaps nor idle time. It cannot establish physical scanout or changed pixels.
pub(super) fn capture_gaps(role: Role, report: &Report) -> (Stage, Option<u64>) {
    if role != Role::Laptop {
        return (None, None);
    }
    let captures = report.frames.chunk_by(|a, b| a.source_us == b.source_us);
    let mut previous = None;
    let mut first = None;
    let gaps = summary(captures.filter_map(|group| {
        let f = group.first()?;
        let at = f.paint_us?;
        first.get_or_insert(at);
        Some((f.tick, at.checked_sub(previous.replace(at)?)?))
    }));
    let span = previous
        .zip(first)
        .and_then(|(end, start)| end.checked_sub(start))
        .filter(|us| (1..=MAX_SAFE_INTEGER).contains(us));
    (gaps, span)
}

pub(super) fn desktop(
    role: Role,
    report: &Report,
    pipelined: bool,
    transport: &TransportMeasurements,
    skip_end: Option<u32>,
) -> Metrics {
    let frames = &report.frames;
    let captures = || frames.chunk_by(|a, b| a.source_us == b.source_us);
    let source = summary(captures().filter_map(|group| {
        let f = group.first()?;
        Some((f.tick, f.encoded_us.checked_sub(f.source_us)?))
    }));

    let packets = pictures(report, pipelined);
    let host_hz = report.timing.host_hz;
    let laptop_hz = report.timing.laptop_hz;
    let active = packets
        .first()
        .zip(packets.last())
        .and_then(|(first, last)| {
            micros(last.h4.checked_sub(first.h1)?, host_hz)
                .filter(|us| (1..=MAX_SAFE_INTEGER).contains(us))
        });
    let matched = || frames.iter().zip(packets);
    let queued =
        summary(matched().filter_map(|(f, p)| {
            Some((f.tick, micros(p.h1, host_hz)?.checked_sub(f.encoded_us)?))
        }));
    let exchange = summary(
        matched().filter_map(|(f, p)| Some((f.tick, micros(p.h4.checked_sub(p.h1)?, host_hz)?))),
    );
    let handoff = summary(
        matched().filter_map(|(f, p)| Some((f.tick, micros(p.c3.checked_sub(p.c2)?, laptop_hz)?))),
    );
    let acquisition_paints = (role == Role::Laptop).then(|| {
        captures()
            .filter(|group| group[0].paint_us.is_some())
            .count()
    });
    let (decode, paint, gap) = if role == Role::Laptop {
        let decode = summary(matched().filter_map(|(f, p)| {
            Some((f.tick, f.decoded_us?.checked_sub(micros(p.c2, laptop_hz)?)?))
        }));
        let paint = summary(
            frames
                .iter()
                .filter_map(|f| Some((f.tick, f.paint_us?.checked_sub(f.decoded_us?)?))),
        );
        let mut previous = None;
        let gap = summary(frames.iter().filter_map(|f| {
            let at = f.paint_us?;
            Some((f.tick, at.checked_sub(previous.replace(at)?)?))
        }));
        (decode, paint, gap)
    } else {
        (None, None, None)
    };
    Metrics {
        acquisitions: captures().count(),
        acquisition_paints,
        handoff,
        skip_end,
        active,
        source,
        queued,
        exchange,
        decode,
        paint,
        gap,
        ack_wait: summary(transport.ack_waits()),
        tls_write: summary(transport.writes()),
        tcp_rtt_us: report.tcp_rtt_us,
        retransmitted_bytes: report.retransmitted_bytes,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nearest_rank_preserves_first_worst_tick_and_omits_unsafe_samples() {
        let samples = (1..=100).rev().map(|n| (n * 2, u64::from(n)));
        assert_eq!(summary(samples), Some((100, 95, 99, 100, 200)));
        assert_eq!(
            summary([(3, 10), (6, u64::MAX), (7, 10)].into_iter()),
            Some((2, 10, 10, 10, 3))
        );
        assert_eq!(summary(std::iter::empty()), None);
        assert_eq!(micros(1, 0), None);
        assert_eq!(micros(u64::MAX, 1), None);
    }
}
