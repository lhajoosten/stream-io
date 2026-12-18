use std::time::Duration;

/// Host-local measurements for the two-picture display pipeline. There
/// is at most one entry per validated picture, never a packet or identity.
#[derive(Debug, Default)]
pub struct TransportMeasurements {
    pictures: Vec<Picture>,
}

#[derive(Debug)]
struct Picture {
    tick: u32,
    write_us: Option<u32>,
    wait_us: Option<u32>,
}

impl TransportMeasurements {
    pub(super) fn with_capacity(ticks: u32) -> Self {
        // Avoid reallocating in the transfer loop. The largest approved
        // session has 468,000 ticks (under 9 MiB of samples).
        Self {
            pictures: Vec::with_capacity(ticks as usize),
        }
    }

    pub(super) fn record(&mut self, tick: u32, write: Duration, wait: Option<Duration>) {
        // Even the longest session deadline fits in u32 microseconds.
        // Omit an anomalous value rather than truncating it.
        let micros = |d: Duration| u32::try_from(d.as_micros()).ok();
        // A full window blocks on the preceding picture. The latest one
        // is still outstanding when this operation completes.
        if let Some(oldest) = self.pictures.last_mut() {
            oldest.wait_us = wait.and_then(micros);
        }
        self.pictures.push(Picture {
            tick,
            write_us: micros(write),
            wait_us: None,
        });
    }

    /// Source tick and microseconds in the host send operation through
    /// the TLS flush. Includes framing, clock reads and any socket waits.
    pub fn writes(&self) -> impl Iterator<Item = (u32, u64)> + '_ {
        self.pictures
            .iter()
            .filter_map(|p| Some((p.tick, u64::from(p.write_us?))))
    }

    /// Oldest outstanding tick and microseconds consuming its reply on a
    /// full window. Excludes early replies, the final drain and END.
    pub fn ack_waits(&self) -> impl Iterator<Item = (u32, u64)> + '_ {
        self.pictures
            .iter()
            .filter_map(|p| Some((p.tick, u64::from(p.wait_us?))))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn full_window_charges_oldest_picture_not_latest_or_skipped_tick() {
        let mut transport = TransportMeasurements::default();
        transport.record(0, Duration::from_micros(12), None);
        transport.record(
            4,
            Duration::from_micros(55),
            Some(Duration::from_micros(20_000)),
        );
        // The reply for tick 4 arrives early. No blocking wait sample.
        transport.record(8, Duration::from_micros(30_000), None);
        transport.record(9, Duration::ZERO, Some(Duration::ZERO));
        assert_eq!(
            transport.writes().collect::<Vec<_>>(),
            [(0, 12), (4, 55), (8, 30_000), (9, 0)]
        );
        assert_eq!(
            transport.ack_waits().collect::<Vec<_>>(),
            [(0, 20_000), (8, 0)]
        );
    }
}
