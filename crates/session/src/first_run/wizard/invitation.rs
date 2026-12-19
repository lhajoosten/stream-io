//! A short-lived rendezvous hint, never a credential. No names, identifiers,
//! addresses, code material or configurable destination in the payload.
use std::{
    io::ErrorKind,
    net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream, UdpSocket},
    sync::atomic::{AtomicBool, Ordering},
    thread,
    time::{Duration, Instant},
};

const INVITE: &[u8] = b"Stream IO pairing 1";
const UDP: u16 = 49017;
const TICK: Duration = Duration::from_millis(50);
pub(super) const TCP: u16 = 49018;
pub(super) const TIMEOUT: &str = "Found the gaming PC, but TCP 49018 timed out. If the code is still open, check the PC’s Private inbound rule on TCP 49018 for stream-io-setup-window.exe (installed or private kit) or stream-io-first-run.exe (standalone), and check for guest Wi-Fi or client isolation. Keep the firewall on.";
pub(super) const EXPIRED: &str =
    "Pairing stopped or timed out. Check both devices before trying a new code.";

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Lan {
    pub ip: Ipv4Addr,
    pub index: u32,
    network: Ipv4Addr,
    broadcast: Ipv4Addr,
}

pub(super) struct InvitationWindow<'a> {
    pub end: Instant,
    pub cancel: &'a AtomicBool,
}

#[derive(Default)]
struct Candidates(Option<(Ipv4Addr, Instant)>);

impl Candidates {
    fn observe(&mut self, ip: Ipv4Addr, now: Instant) -> Option<()> {
        if self.0.is_some_and(|(previous, _)| previous != ip) {
            return None;
        }
        self.0 = Some((ip, now));
        Some(())
    }

    fn fresh(self, now: Instant) -> Option<Ipv4Addr> {
        let (ip, last) = self.0?;
        (now.checked_duration_since(last)? <= Duration::from_secs(3)).then_some(ip)
    }
}

impl Lan {
    pub fn new(ip: Ipv4Addr, prefix: u8, index: u32) -> Option<Self> {
        if !(8..=30).contains(&prefix) || index == 0 {
            return None;
        }
        let mask = u32::MAX << (32 - prefix);
        let network = Ipv4Addr::from(u32::from(ip) & mask);
        let broadcast = Ipv4Addr::from(u32::from(ip) | !mask);
        // Reject even a private address when its subnet crosses a public range.
        (ip.is_private()
            && network.is_private()
            && broadcast.is_private()
            && network < ip
            && ip < broadcast)
            .then_some(Self {
                ip,
                index,
                network,
                broadcast,
            })
    }

    pub fn peer(self, ip: Ipv4Addr) -> bool {
        ip.is_private() && ip != self.ip && self.network < ip && ip < self.broadcast
    }

    fn invite(self, packet: &[u8], sender: SocketAddr) -> Option<Ipv4Addr> {
        let SocketAddr::V4(addr) = sender else {
            return None;
        };
        (packet == INVITE && addr.port() == UDP && self.peer(*addr.ip())).then_some(*addr.ip())
    }

    // Only the laptop receives invitations. Never choose between competing
    // senders, trust a packet's contents as an endpoint, or loop on a flood.
    pub fn find(self, end: Instant, cancel: &AtomicBool) -> Option<Ipv4Addr> {
        if cancel.load(Ordering::Acquire) || Instant::now() >= end {
            return None;
        }
        let socket = UdpSocket::bind((self.ip, UDP)).ok()?;
        socket.set_read_timeout(Some(TICK)).ok()?;
        self.collect_invitations(&socket, end, cancel)
    }

    fn collect_invitations(
        self,
        socket: &UdpSocket,
        end: Instant,
        cancel: &AtomicBool,
    ) -> Option<Ipv4Addr> {
        let mut candidates = Candidates::default();
        let mut bytes = [0; INVITE.len() + 1];
        for _ in 0..256 {
            if cancel.load(Ordering::Acquire) {
                return None;
            }
            if Instant::now() >= end {
                return candidates.fresh(Instant::now());
            }
            match socket.recv_from(&mut bytes) {
                Ok((size, addr)) => {
                    if let Some(ip) = self.invite(&bytes[..size], addr) {
                        candidates.observe(ip, Instant::now())?;
                    }
                }
                Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => (),
                Err(_) => return None,
            }
        }
        None
    }

    pub fn listen(self, end: Instant, cancel: &AtomicBool) -> Result<TcpListener, &'static str> {
        const BUSY: &str = "Could not wait on TCP 49018. Check the selected network and close other Stream I/O sessions, then show a new code.";
        if cancel.load(Ordering::Acquire) || Instant::now() >= end {
            return Err(EXPIRED);
        }
        let listener = TcpListener::bind((self.ip, TCP)).map_err(|_| BUSY)?;
        listener.set_nonblocking(true).map_err(|_| BUSY)?;
        Ok(listener)
    }

    pub fn broadcast(
        self,
        listener: TcpListener,
        window: InvitationWindow<'_>,
        direct: impl Fn(Ipv4Addr) -> bool,
        ready: impl FnOnce() -> Result<(), &'static str>,
    ) -> Result<TcpStream, &'static str> {
        let InvitationWindow { end, cancel } = window;
        const FAILED: &str = "Could not send an invitation on this network. Check the private network or choose Bluetooth on both devices.";
        let sender = UdpSocket::bind((self.ip, UDP)).map_err(|_| FAILED)?;
        sender.set_broadcast(true).map_err(|_| FAILED)?;
        sender.set_ttl(1).map_err(|_| FAILED)?;
        sender.set_nonblocking(true).map_err(|_| FAILED)?;
        let mut next = Instant::now();
        accept_once(
            listener,
            end,
            cancel,
            || {
                if Instant::now() >= next {
                    next = Instant::now() + Duration::from_secs(1);
                    if !direct(self.broadcast) {
                        return Err(FAILED);
                    }
                    if sender
                        .send_to(INVITE, (self.broadcast, UDP))
                        .map_err(|_| FAILED)?
                        != INVITE.len()
                    {
                        return Err(FAILED);
                    }
                }
                Ok(())
            },
            ready,
        )
    }
}

fn connect_wait(start: Instant, deadline: Instant, now: Instant) -> Result<Duration, &'static str> {
    if now >= deadline {
        return Err(EXPIRED);
    }
    let end = deadline.min(start + Duration::from_secs(10));
    let left = end.saturating_duration_since(now);
    if left.is_zero() {
        return Err(TIMEOUT);
    }
    Ok(left.min(TICK))
}

// A single attempt for either discovery method. Only the completion
// check repeats. Both callbacks report true only on a connected socket.
pub(super) fn connect_once(
    deadline: Instant,
    cancel: &AtomicBool,
    start: impl FnOnce() -> Result<bool, &'static str>,
    mut completed: impl FnMut(Duration) -> Result<bool, &'static str>,
) -> Result<(), &'static str> {
    let started = Instant::now();
    let remaining = || {
        if cancel.load(Ordering::Acquire) {
            return Err(EXPIRED);
        }
        connect_wait(started, deadline, Instant::now())
    };
    remaining()?;
    let mut connected = start()?;
    loop {
        let left = remaining()?;
        if connected {
            return Ok(());
        }
        connected = completed(left)?;
    }
}

// One TCP accept consumes this attempt, even for an invalid peer. Drop both
// the listener and invite guard before starting authentication.
pub(super) fn accept_once(
    listener: TcpListener,
    end: Instant,
    cancel: &AtomicBool,
    mut announce: impl FnMut() -> Result<(), &'static str>,
    ready: impl FnOnce() -> Result<(), &'static str>,
) -> Result<TcpStream, &'static str> {
    let mut ready = Some(ready);
    while !cancel.load(Ordering::Acquire) && Instant::now() < end {
        announce()?;
        // Never reveal a code before the first datagram was sent or a
        // running Bluetooth publisher was confirmed on this listener.
        if let Some(show) = ready.take() {
            if cancel.load(Ordering::Acquire) || Instant::now() >= end {
                return Err(EXPIRED);
            }
            show()?;
        }
        match listener.accept() {
            Ok((socket, _)) => return Ok(socket),
            Err(e) if e.kind() == ErrorKind::WouldBlock => (),
            Err(_) => {
                return Err("Connection interrupted. Check both devices and show a new code.");
            }
        }
        thread::sleep(TICK);
    }
    Err(EXPIRED)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ip(s: &str) -> Ipv4Addr {
        s.parse().unwrap()
    }

    #[test]
    fn only_usable_hosts_on_the_selected_private_subnet() {
        for (addr, prefix) in [
            ("127.0.0.1", 24),
            ("169.254.1.1", 16),
            ("0.0.0.0", 0),
            ("10.0.1.1", 7),
            ("172.16.0.1", 11),
            ("192.168.10.1", 15),
            ("192.168.1.0", 24),
            ("10.1.1.255", 24),
            ("10.1.1.2", 31),
            ("10.1.1.2", 255),
        ] {
            assert!(Lan::new(ip(addr), prefix, 1).is_none());
        }
        let lan = Lan::new(ip("172.20.14.129"), 26, 1).unwrap();
        assert_eq!(lan.broadcast, ip("172.20.14.191"));
        for addr in [
            "172.20.14.128",
            "172.20.14.129",
            "172.20.14.191",
            "172.20.14.192",
            "192.168.0.2",
            "8.8.8.8",
        ] {
            assert!(!lan.peer(ip(addr)));
        }
        assert!(lan.peer(ip("172.20.14.190")));
    }

    #[test]
    fn fixed_invitation_rejects_bad_sources_and_trailing_data() {
        let lan = Lan::new(ip("192.168.1.3"), 24, 1).unwrap();
        let addr = SocketAddr::from((ip("192.168.1.4"), UDP));
        assert_eq!(lan.invite(INVITE, addr), Some(ip("192.168.1.4")));
        for source in [
            "[::1]:49017",
            "192.168.1.4:49018",
            "192.168.1.3:49017",
            "192.168.2.4:49017",
            "203.0.113.1:49017",
        ] {
            assert!(lan.invite(INVITE, source.parse().unwrap()).is_none());
        }
        for packet in [
            &INVITE[1..],
            b"Stream IO pairing 1\0",
            b"Stream IO pairing 2",
        ] {
            assert!(lan.invite(packet, addr).is_none());
        }
    }

    #[test]
    fn only_a_single_recent_invitation_can_be_used() {
        let first = ip("192.168.3.8");
        let now = Instant::now();
        let later = now + Duration::from_secs(5);
        let mut candidates = Candidates::default();
        assert_eq!(candidates.observe(first, now), Some(()));
        assert_eq!(candidates.fresh(later), None);
        let mut candidates = Candidates::default();
        candidates.observe(first, now).unwrap();
        candidates.observe(first, later).unwrap();
        assert_eq!(candidates.fresh(later), Some(first));
        let mut candidates = Candidates::default();
        candidates.observe(first, now).unwrap();
        assert_eq!(candidates.observe(ip("192.168.3.9"), later), None);
    }

    #[test]
    fn pre_cancel_and_expiry_prevent_both_invitation_roles() {
        let lan = Lan::new(ip("192.168.9.9"), 24, 1).unwrap();
        for stopped in [false, true] {
            let end = Instant::now() + Duration::from_secs(u64::from(stopped));
            let cancel = AtomicBool::new(stopped);
            assert!(lan.find(end, &cancel).is_none());
            assert_eq!(lan.listen(end, &cancel).unwrap_err(), EXPIRED);
        }
    }

    #[test]
    fn timeout_advice_identifies_installed_and_standalone_pc_programs() {
        let start = Instant::now();
        let message = connect_wait(
            start,
            start + Duration::from_secs(180),
            start + Duration::from_secs(10),
        )
        .unwrap_err();
        assert_eq!(
            message,
            "Found the gaming PC, but TCP 49018 timed out. If the code is still open, check the PC’s Private inbound rule on TCP 49018 for stream-io-setup-window.exe (installed or private kit) or stream-io-first-run.exe (standalone), and check for guest Wi-Fi or client isolation. Keep the firewall on."
        );
    }

    #[test]
    fn connect_uses_ten_seconds_capped_by_the_original_deadline() {
        let start = Instant::now();
        let limit = start + Duration::from_secs(10);
        let deadline = start + Duration::from_secs(180);
        let tail = Duration::from_millis(7);
        assert_eq!(connect_wait(start, deadline, start), Ok(TICK));
        assert_eq!(connect_wait(start, deadline, limit - tail), Ok(tail));
        assert_eq!(connect_wait(start, deadline, limit), Err(TIMEOUT));
        assert_eq!(connect_wait(start, start + tail, start), Ok(tail));
        assert_eq!(
            connect_wait(start, start + tail, start + tail),
            Err(EXPIRED)
        );
    }

    #[test]
    fn one_connect_with_bounded_wait_and_no_retry() {
        let end = Instant::now() + Duration::from_secs(180);
        let cancel = AtomicBool::new(false);
        let mut polls = 0;
        connect_once(
            end,
            &cancel,
            || Ok(false),
            |wait| {
                assert!(wait <= TICK);
                polls += 1;
                Ok(polls == 3)
            },
        )
        .unwrap();
        assert_eq!(polls, 3);
        connect_once(end, &cancel, || Ok(true), |_| panic!()).unwrap();
        assert_eq!(
            connect_once(end, &cancel, || Err("refused"), |_| panic!()),
            Err("refused")
        );
        assert_eq!(
            connect_once(end, &cancel, || Ok(false), |_| Err("denied")),
            Err("denied")
        );
    }

    #[test]
    fn cancellation_and_expiry_stop_connect_even_on_late_success() {
        let end = Instant::now() + Duration::from_secs(180);
        let cancel = AtomicBool::new(false);
        assert_eq!(
            connect_once(Instant::now(), &cancel, || panic!(), |_| panic!()),
            Err(EXPIRED)
        );
        assert_eq!(
            connect_once(
                end,
                &cancel,
                || Ok(false),
                |_| {
                    cancel.store(true, Ordering::Release);
                    Ok(true)
                }
            ),
            Err(EXPIRED)
        );
        assert_eq!(
            connect_once(end, &cancel, || panic!(), |_| panic!()),
            Err(EXPIRED)
        );
    }

    #[test]
    fn loopback_invite_failure_closes_listener_before_sending() {
        let socket = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        socket.set_nonblocking(true).unwrap();
        let addr = socket.local_addr().unwrap();
        let mut lan = Lan::new(ip("192.168.9.9"), 24, 1).unwrap();
        lan.ip = Ipv4Addr::LOCALHOST;
        let result = lan.broadcast(
            socket,
            InvitationWindow {
                end: Instant::now() + Duration::from_secs(1),
                cancel: &AtomicBool::new(false),
            },
            |_| false,
            || panic!("invitation failed"),
        );
        assert!(result.is_err());
        assert!(TcpListener::bind(addr).is_ok());
    }

    #[test]
    fn loopback_cancellation_during_wait_stops_the_next_announcement() {
        let socket = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        socket.set_nonblocking(true).unwrap();
        let addr = socket.local_addr().unwrap();
        let cancel = AtomicBool::new(false);
        let result = accept_once(
            socket,
            Instant::now() + Duration::from_secs(2),
            &cancel,
            || {
                assert!(!cancel.swap(true, Ordering::AcqRel));
                Ok(())
            },
            || panic!("invitation cancelled"),
        );
        assert!(cancel.load(Ordering::Acquire));
        assert_eq!(result.unwrap_err(), EXPIRED);
        assert!(TcpListener::bind(addr).is_ok());
    }

    #[test]
    fn loopback_accept_consumes_listener_and_stops_on_cancel_or_expiry() {
        for stopped in [false, true] {
            let socket = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
            socket.set_nonblocking(true).unwrap();
            let addr = socket.local_addr().unwrap();
            let end = Instant::now() + Duration::from_secs(u64::from(stopped));
            let result = accept_once(
                socket,
                end,
                &AtomicBool::new(stopped),
                || panic!(),
                || panic!(),
            );
            assert_eq!(result.unwrap_err(), EXPIRED);
            assert!(TcpListener::bind(addr).is_ok());
        }
        let socket = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        socket.set_nonblocking(true).unwrap();
        let addr = socket.local_addr().unwrap();
        let client = TcpStream::connect(addr).unwrap();
        let announced = std::cell::Cell::new(false);
        let mut ready = false;
        let server = accept_once(
            socket,
            Instant::now() + Duration::from_secs(1),
            &AtomicBool::new(false),
            || {
                announced.set(true);
                Ok(())
            },
            || {
                assert!(announced.get());
                ready = true;
                Ok(())
            },
        )
        .unwrap();
        assert!(ready);
        assert_eq!(client.local_addr().unwrap(), server.peer_addr().unwrap());
        assert!(TcpStream::connect_timeout(&addr, Duration::from_millis(150)).is_err());
    }
}
