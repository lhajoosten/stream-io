//! Diagnostics from the completed trial. No extra messages on the stream.
use super::{Report, timing::us};
use std::net::TcpStream;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NetworkMetrics {
    /// Host send to acknowledgment, including payload, decoder pipe and
    /// any wait before reading an overlapping reply. Not a pure network RTT.
    pub exchange_p95_us: u64,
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

        let mut exchanges = Vec::with_capacity(samples);
        let mut jitter = Vec::with_capacity(samples - 1);
        for p in pictures {
            exchanges.push(us(p.h4 - p.h1, t.host_hz)?);
        }
        for pair in pictures.windows(2) {
            let sent = us(pair[1].h1 - pair[0].h1, t.host_hz)?;
            let received = us(pair[1].c2 - pair[0].c2, t.laptop_hz)?;
            jitter.push(received.abs_diff(sent));
        }
        Some(NetworkMetrics {
            exchange_p95_us: p95(exchanges)?,
            jitter_p95_us: p95(jitter),
            samples,
        })
    }
}

/// Best-effort cumulative outgoing bytes retransmitted on this socket.
/// An unsupported provider or incomplete reply is distinct from zero.
#[cfg(windows)]
pub(super) fn retransmitted_bytes(stream: &TcpStream) -> Option<u32> {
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
    tcp_info_bytes(status, returned, size, info.BytesRetrans)
}

#[cfg(any(windows, test))]
fn tcp_info_bytes(status: i32, returned: u32, size: u32, bytes: u32) -> Option<u32> {
    (status == 0 && returned == size).then_some(bytes)
}

#[cfg(not(windows))]
pub(super) fn retransmitted_bytes(_: &TcpStream) -> Option<u32> {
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
        probes.push(probe(&(5000, 6000, 8000)));
        probes.push(probe(&(6000, 7000, 9000)));
        Report {
            presenter: Presenter::Reference,
            preset: Preset::Balanced,
            gpu_misses: None,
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
                jitter_p95_us: Some(40),
            })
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
        let metrics = trial(&pictures).network_metrics().unwrap();
        assert_eq!(metrics.exchange_p95_us, 19); // rank 20 of 0..=20
        assert_eq!(metrics.jitter_p95_us, Some(19)); // rank 19 of 1..=20
    }

    #[test]
    fn zero_measurement_and_missing_interval_are_distinct() {
        let mut report = trial(&[(1000, 1000, 1000)]);
        let one = report.network_metrics().unwrap();
        assert_eq!(one.exchange_p95_us, 0);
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

        let availability = match retransmitted_bytes(&client) {
            Some(_) => "available",
            None => "unavailable",
        };
        // Surface provider support even when the CI harness captures println!.
        writeln!(std::io::stdout(), "SIO_TCP_INFO loopback: {availability}")?;
        client.write_all(&[42])?;
        let mut byte = [0];
        server.read_exact(&mut byte)?;
        assert_eq!(byte, [42]);
        Ok(())
    }

    #[test]
    fn socket_stat_requires_success_and_complete_output() {
        assert_eq!(tcp_info_bytes(-1, 88, 88, 0), None);
        assert_eq!(tcp_info_bytes(0, 80, 88, 123), None);
        assert_eq!(tcp_info_bytes(0, 88, 88, 0), Some(0));
        assert_eq!(tcp_info_bytes(0, 88, 88, 123), Some(123));
    }
}
