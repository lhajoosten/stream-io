//! Diagnostics from the completed trial. No extra messages on the stream.
use super::{Report, timing::us};
use std::net::TcpStream;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NetworkMetrics {
    /// Host send to acknowledgment, including payload, decoder pipe and
    /// any wait before reading an overlapping reply. Not a pure network RTT.
    pub exchange_p95_us: u64,
    /// Laptop packet read complete to start of the reply. Includes waiting
    /// for decoder capacity, writing its pipe and local authorization checks.
    pub handoff_p95_us: u64,
    /// Spacing of consecutive host send starts (before the TLS writes).
    pub send_gap_p95_us: Option<u64>,
    /// Spacing of consecutive laptop packet read completions. A slow
    /// handoff can delay the next read even if data is already available.
    pub arrival_gap_p95_us: Option<u64>,
    /// Absolute change in spacing from send to receive, over samples - 1
    /// consecutive pairs. A single picture has no spacing measurement.
    pub jitter_p95_us: Option<u64>,
    pub samples: usize,
}

fn p95(mut values: Vec<u64>) -> Option<u64> {
    // Nearest rank ceil(0.95 n) = n - floor(n / 20).
    let n = values.len();
    let index = (n - n / 20).checked_sub(1)?;
    Some(*values.select_nth_unstable(index).1)
}

impl Report {
    /// Picture exchanges only. The clocks can have unrelated origins and
    /// frequencies, so convert each local interval before comparing them.
    pub fn network_metrics(&self) -> Option<NetworkMetrics> {
        let t = &self.timing;
        let pictures = self.network_pictures()?;
        let samples = pictures.len();

        let mut exchanges = Vec::with_capacity(samples);
        let mut handoffs = Vec::with_capacity(samples);
        for p in pictures {
            exchanges.push(us(p.h4 - p.h1, t.host_hz)?);
            handoffs.push(us(p.c3 - p.c2, t.laptop_hz)?);
        }
        let exchange_p95_us = p95(exchanges)?;
        let handoff_p95_us = p95(handoffs)?;

        let mut send_gaps = Vec::with_capacity(samples - 1);
        let mut arrival_gaps = Vec::with_capacity(samples - 1);
        let mut jitter = Vec::with_capacity(samples - 1);
        for pair in pictures.windows(2) {
            let sent = us(pair[1].h1 - pair[0].h1, t.host_hz)?;
            let received = us(pair[1].c2 - pair[0].c2, t.laptop_hz)?;
            send_gaps.push(sent);
            arrival_gaps.push(received);
            jitter.push(received.abs_diff(sent));
        }
        Some(NetworkMetrics {
            exchange_p95_us,
            handoff_p95_us,
            send_gap_p95_us: p95(send_gaps),
            arrival_gap_p95_us: p95(arrival_gaps),
            jitter_p95_us: p95(jitter),
            samples,
        })
    }
    fn network_pictures(&self) -> Option<&[super::timing::Probe]> {
        let t = &self.timing;
        let [_pre, pictures @ .., _end, _post] = t.probes.as_slice() else {
            return None;
        };
        let samples = pictures.len();
        if samples == 0
            || samples != self.frames.len()
            || t.host_hz == 0
            || t.laptop_hz == 0
            || !t.ordered(true)
        {
            return None;
        }
        Some(pictures)
    }
}

/// Cumulative outgoing bytes retransmitted and the local TCP RTT estimate
/// from one socket snapshot. A missing RTT does not invalidate the counter.
#[cfg(windows)]
pub(super) fn tcp_sample(stream: &TcpStream) -> Option<(u32, Option<u32>)> {
    use std::{os::windows::io::AsRawSocket, ptr};
    use windows_sys::Win32::Networking::WinSock::{SIO_TCP_INFO, SOCKET, TCP_INFO_v0, WSAIoctl};

    let version = 0u32;
    let size = size_of::<TCP_INFO_v0>() as u32;
    let mut returned = 0;
    // SAFETY: the WinSock v0 structure contains only integer fields.
    let mut info: TCP_INFO_v0 = unsafe { std::mem::zeroed() };
    // SAFETY: TcpStream keeps the borrowed socket alive. The synchronous
    // WinSock call uses distinct, correctly sized stack buffers for the
    // DWORD version, v0 output and byte count. No callback or pointer escapes.
    let status = unsafe {
        WSAIoctl(
            stream.as_raw_socket() as SOCKET,
            SIO_TCP_INFO,
            ptr::from_ref(&version).cast(),
            size_of::<u32>() as u32,
            ptr::from_mut(&mut info).cast(),
            size,
            &mut returned,
            ptr::null_mut(),
            None,
        )
    };
    tcp_info(status, returned, size, info.BytesRetrans, info.RttUs)
}

#[cfg(any(windows, test))]
fn tcp_info(
    status: i32,
    returned: u32,
    size: u32,
    bytes: u32,
    rtt_us: u32,
) -> Option<(u32, Option<u32>)> {
    (status == 0 && returned == size).then_some((bytes, (rtt_us != 0).then_some(rtt_us)))
}

#[cfg(not(windows))]
pub(super) fn tcp_sample(_: &TcpStream) -> Option<(u32, Option<u32>)> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::live::{Frame, Presenter, Preset, Probe, Timing};

    fn trial(pictures: &[(u64, u64, u64)]) -> Report {
        // Input in microseconds, with independent counter rates and epochs.
        let probe = |&(sent, ack, received): &(u64, u64, u64)| Probe {
            h1: sent * 2,
            h4: ack * 2,
            c2: 90_000 + received * 3,
            c3: 90_000 + received * 3 + 1,
        };
        let mut probes = vec![probe(&(0, 1000, 0))];
        probes.extend(pictures.iter().map(probe));
        probes.push(probe(&(200_000, 201_000, 202_000)));
        probes.push(probe(&(201_000, 202_000, 203_000)));
        Report {
            presenter: Presenter::Reference,
            preset: Preset::Balanced,
            gpu_misses: None,
            presentation_stats: None,
            engine_activity: None,
            tcp_rtt_us: None,
            retransmitted_bytes: None,
            saved: false,
            frames: (0..pictures.len() as u32)
                .map(|tick| Frame {
                    tick,
                    source_us: 0,
                    encoded_us: 0,
                    bytes: 42,
                    decoded_us: None,
                    paint_us: None,
                })
                .collect(),
            timing: Timing {
                host_hz: 2_000_000,
                laptop_hz: 3_000_000,
                probes,
            },
        }
    }

    #[test]
    fn picture_only_with_overlap_and_unrelated_clocks() {
        let report = trial(&[(1000, 1150, 2000), (1100, 1190, 2060), (1200, 1300, 2180)]);
        // Host intervals 100, 100. Laptop intervals 60, 120.
        assert_eq!(
            report.network_metrics(),
            Some(NetworkMetrics {
                samples: 3,
                exchange_p95_us: 150,
                handoff_p95_us: 0,
                send_gap_p95_us: Some(100),
                arrival_gap_p95_us: Some(120),
                jitter_p95_us: Some(40),
            })
        );
    }

    #[test]
    fn late_ack_reads_burst_arrivals_and_slow_handoffs_have_distinct_signals() {
        // Model the two-picture window in ms. The host reads a reply only
        // after sending the next picture. A ready reply can sit unread.
        let run = |first_ack: u64, second_arrival: u64, first_handoff: u64| {
            let mut report = trial(&[
                (10_000, first_ack * 1000, 11_000),
                (24_000, 164_000, second_arrival * 1000),
                (162_000, 166_000, 163_000),
            ]);
            for (p, ms) in report.timing.probes[1..4]
                .iter_mut()
                .zip([first_handoff, 1, 1])
            {
                p.c3 = p.c2 + ms * 3000;
            }
            report.network_metrics().unwrap()
        };
        let baseline = NetworkMetrics {
            samples: 3,
            exchange_p95_us: 140_000,
            handoff_p95_us: 1000,
            send_gap_p95_us: Some(138_000),
            arrival_gap_p95_us: Some(138_000),
            jitter_p95_us: Some(0),
        };
        assert_eq!(run(25, 25, 1), baseline);
        let delayed = NetworkMetrics {
            exchange_p95_us: 150_000,
            ..baseline
        };
        assert_eq!(run(160, 25, 1), delayed);
        // Send gaps 14/138 ms vs full-packet read gaps 150/2 ms. Neither
        // exchange nor spacing alone identifies decoder backpressure.
        let burst = NetworkMetrics {
            arrival_gap_p95_us: Some(150_000),
            jitter_p95_us: Some(136_000),
            ..delayed
        };
        assert_eq!(run(160, 161, 1), burst);
        assert_eq!(
            run(160, 161, 148),
            NetworkMetrics {
                handoff_p95_us: 148_000,
                ..burst
            }
        );
    }

    #[test]
    fn nearest_rank_uses_separate_picture_and_interval_counts() {
        let mut received = 1000;
        let pictures: Vec<_> = (0..21)
            .map(|i| {
                let sent = 1000 + 100 * i;
                received += 100 + i;
                (sent, sent + i, received)
            })
            .collect();
        let mut report = trial(&pictures);
        for (i, p) in report.timing.probes[1..=21].iter_mut().enumerate() {
            p.c3 = p.c2 + i as u64 * 3;
        }
        let metrics = report.network_metrics().unwrap();
        assert_eq!(metrics.exchange_p95_us, 19); // rank 20 of 0..=20
        assert_eq!(metrics.handoff_p95_us, 19);
        assert_eq!(metrics.send_gap_p95_us, Some(100));
        assert_eq!(metrics.arrival_gap_p95_us, Some(119));
        assert_eq!(metrics.jitter_p95_us, Some(19)); // rank 19 of 1..=20
    }

    #[test]
    fn zero_measurement_and_missing_interval_are_distinct() {
        let mut report = trial(&[(1000, 1000, 1000)]);
        let one = report.network_metrics().unwrap();
        assert_eq!(one.exchange_p95_us, 0);
        assert_eq!(one.handoff_p95_us, 0);
        assert_eq!(one.send_gap_p95_us, None);
        assert_eq!(one.arrival_gap_p95_us, None);
        assert_eq!(one.jitter_p95_us, None);
        report = trial(&[(1000, 1000, 1000), (1050, 1050, 1050)]);
        assert_eq!(report.network_metrics().unwrap().jitter_p95_us, Some(0));
    }

    #[test]
    fn incomplete_unordered_or_unrepresentable_samples_fail_closed() {
        assert_eq!(trial(&[]).network_metrics(), None);
        let sample = || trial(&[(1000, 1150, 2000), (1100, 1190, 2060)]);
        let mut report = sample();
        report.timing.probes.pop();
        assert_eq!(report.network_metrics(), None);
        report = sample();
        report.timing.probes[2].h4 = 1;
        assert_eq!(report.network_metrics(), None);
        report = sample();
        report.timing.probes[2].c3 = 1;
        assert_eq!(report.network_metrics(), None);
        report = sample();
        report.timing.host_hz = 0;
        assert_eq!(report.network_metrics(), None);
        report = sample();
        report.timing.laptop_hz = 0;
        assert_eq!(report.network_metrics(), None);
        report = sample();
        report.timing.laptop_hz = 1;
        for p in &mut report.timing.probes[2..] {
            p.c2 = u64::MAX;
            p.c3 = u64::MAX;
        }
        assert!(report.timing.ordered(true));
        assert_eq!(report.network_metrics(), None);
        // The last handoff can overflow even with representable gaps.
        report.timing.probes[2].c2 = 100_000;
        assert!(report.timing.ordered(true));
        assert_eq!(report.network_metrics(), None);
    }

    #[cfg(windows)]
    #[test]
    fn tcp_info_on_disposable_loopback_preserves_the_stream() -> std::io::Result<()> {
        use std::{
            io::{Read, Write},
            net::{Ipv4Addr, TcpListener},
            time::Duration,
        };

        let timeout = Duration::from_secs(2);
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
        let mut client = TcpStream::connect_timeout(&listener.local_addr()?, timeout)?;
        let (mut server, peer) = listener.accept()?;
        assert_eq!(peer, client.local_addr()?);
        client.set_write_timeout(Some(timeout))?;
        server.set_read_timeout(Some(timeout))?;

        report_tcp_availability(&client)?;
        client.write_all(&[42])?;
        let mut byte = [0];
        server.read_exact(&mut byte)?;
        assert_eq!(byte, [42]);
        Ok(())
    }

    #[cfg(windows)]
    fn report_tcp_availability(client: &TcpStream) -> std::io::Result<()> {
        use std::io::Write;
        let availability = match tcp_sample(client) {
            Some((_, Some(rtt))) => {
                assert_ne!(rtt, 0);
                "available with RTT"
            }
            Some((_, None)) => "available without RTT",
            None => "unavailable",
        };
        // Surface provider support even when the CI harness captures println!.
        writeln!(std::io::stdout(), "SIO_TCP_INFO loopback: {availability}")?;
        Ok(())
    }

    #[test]
    fn socket_stat_requires_success_and_complete_output() {
        assert_eq!(tcp_info(-1, 88, 88, 0, 100), None);
        assert_eq!(tcp_info(0, 80, 88, 123, 100), None);
        assert_eq!(tcp_info(0, 88, 88, 0, 0), Some((0, None)));
        assert_eq!(tcp_info(0, 88, 88, 123, 0), Some((123, None)));
        assert_eq!(tcp_info(0, 88, 88, 0, 100), Some((0, Some(100))));
    }
}
