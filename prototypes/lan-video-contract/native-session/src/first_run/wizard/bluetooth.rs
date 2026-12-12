//! Optional BLE rendezvous. A radio packet can be replayed or forged. Its
//! only effect is to suggest a LAN address to the usual code pairing flow.
#[cfg(windows)]
#[path = "bluetooth/native.rs"]
mod native;
#[cfg(windows)]
pub(super) use native::{advertise, find};

#[cfg(windows)]
use super::Lan;
use super::invitation::EXPIRED;
#[cfg(not(windows))]
use super::invitation::Lan;
use std::{
    net::Ipv4Addr,
    sync::{
        Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

type Step<T> = Result<T, &'static str>;
const UNAVAILABLE: &str = "Bluetooth invitation unavailable. Check Bluetooth LE on both PCs or choose network pairing on both.";
const NO_HINT: &str = "No recent Bluetooth invitation found. Keep the gaming PC nearby with a new code open on the same private network.";
const AMBIGUOUS: &str = "More than one Bluetooth invitation or too much traffic. Open a new code on just one gaming PC or choose network pairing.";

// Bluetooth Service Data (AD type 0x21) transmits the 128-bit UUID
// 848b5194-9819-4939-a6c1-8c045b134736 least significant octet first.
const UUID: [u8; 16] = 0x848b5194_9819_4939_a6c1_8c045b134736_u128.to_le_bytes();
const VERSION: u8 = 1;
const SIZE: usize = UUID.len() + 1 + 4;
const FRESH: Duration = Duration::from_secs(3);
const POLL: Duration = Duration::from_millis(40);
const EVENT_LIMIT: u16 = 256;

fn packet(lan: Lan) -> [u8; SIZE] {
    let mut bytes = [0; SIZE];
    bytes[..16].copy_from_slice(&UUID);
    bytes[16] = VERSION;
    bytes[17..].copy_from_slice(&lan.ip.octets());
    bytes
}

type Hint = (Ipv4Addr, SystemTime);

fn fresh(received: SystemTime, now: SystemTime) -> bool {
    now.duration_since(received).is_ok_and(|age| age <= FRESH)
}

// The WinRT timestamp comes from the local receiver. It rejects cached
// reports from before this scan, but cannot prove freshness of a sender.
fn hint(lan: Lan, bytes: &[u8], ticks: i64, start: SystemTime, now: SystemTime) -> Option<Hint> {
    if bytes.len() != SIZE || bytes[..16] != UUID || bytes[16] != VERSION {
        return None;
    }
    let ip = Ipv4Addr::from(<[u8; 4]>::try_from(&bytes[17..]).ok()?);
    // Windows.Foundation.DateTime counts 100 ns units since 1601 UTC.
    let elapsed = u64::try_from(ticks)
        .ok()?
        .checked_sub(116_444_736_000_000_000)?;
    let received = UNIX_EPOCH.checked_add(Duration::from_nanos(elapsed.checked_mul(100)?))?;
    (lan.peer(ip) && received >= start && fresh(received, now)).then_some((ip, received))
}

fn active(end: Instant, cancel: &AtomicBool) -> Step<()> {
    if cancel.load(Ordering::Acquire) || Instant::now() >= end {
        return Err(EXPIRED);
    }
    Ok(())
}

// Keep a single candidate for the entire scan. Account for callbacks before
// reading WinRT data outside the lock. Never return an address if another
// report is unresolved at the cutoff. Late callbacks cannot reopen a scan.
struct Scan {
    remaining: u16,
    pending: u16,
    result: Step<Option<Hint>>,
}

impl Scan {
    fn new() -> Self {
        Self {
            remaining: EVENT_LIMIT,
            pending: 0,
            result: Ok(None),
        }
    }

    fn begin(&mut self) -> bool {
        if self.result.is_err() {
            return false;
        }
        if self.remaining == 0 {
            self.result = Err(AMBIGUOUS);
            return false;
        }
        self.remaining -= 1;
        self.pending += 1;
        true
    }

    fn complete(&mut self, next: Step<Option<Hint>>) {
        self.pending -= 1;
        self.result = match (self.result, next) {
            (Err(error), _) | (_, Err(error)) => Err(error),
            (prior, Ok(None)) => prior,
            (Ok(Some((a, _))), Ok(Some((b, _)))) if a != b => Err(AMBIGUOUS),
            (Ok(Some(prior)), Ok(Some(hint))) => Ok(Some(prior.max(hint))),
            (Ok(None), hint) => hint,
        };
    }

    fn finish(&mut self, now: SystemTime) -> Step<Ipv4Addr> {
        let candidate = std::mem::replace(&mut self.result, Err(UNAVAILABLE))?;
        if self.pending != 0 {
            return Err(AMBIGUOUS);
        }
        candidate
            .filter(|(_, seen)| fresh(*seen, now))
            .map(|(ip, _)| ip)
            .ok_or(NO_HINT)
    }
}

// Never connect on the first observation. Check for competing invitations
// and loss of radio access until the full discovery window has elapsed.
fn collect(
    scan: &Mutex<Scan>,
    end: Instant,
    cancel: &AtomicBool,
    mut watching: impl FnMut() -> bool,
) -> Step<Ipv4Addr> {
    loop {
        if cancel.load(Ordering::Acquire) {
            return Err(EXPIRED);
        }
        if !watching() {
            return Err(UNAVAILABLE);
        }
        let left = end.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return scan
                .lock()
                .map_err(|_| UNAVAILABLE)?
                .finish(SystemTime::now());
        }
        scan.lock().map_err(|_| UNAVAILABLE)?.result?;
        thread::sleep(left.min(POLL));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const START: SystemTime = UNIX_EPOCH;
    const TICKS: i64 = 116_444_736_010_000_000;
    const PC: Ipv4Addr = Ipv4Addr::new(192, 168, 1, 21);

    fn lan(ip: Ipv4Addr) -> Lan {
        Lan::new(ip, 24, 1).unwrap()
    }

    fn decode(bytes: &[u8], ticks: i64) -> Option<Hint> {
        hint(
            lan(Ipv4Addr::new(192, 168, 1, 15)),
            bytes,
            ticks,
            START,
            START + Duration::from_secs(2),
        )
    }

    #[test]
    fn only_uuid_version_and_private_ip_fit_in_a_legacy_advertisement() {
        let bytes = packet(lan(PC));
        assert_eq!(
            bytes,
            [
                0x36, 0x47, 0x13, 0x5b, 0x04, 0x8c, 0xc1, 0xa6, 0x39, 0x49, 0x19, 0x98, 0x94, 0x51,
                0x8b, 0x84, 1, 192, 168, 1, 21,
            ]
        );
        // Two AD framing octets and space for a three-octet flags field.
        assert!(bytes.len() + 2 + 3 <= 31);
        assert_eq!(
            decode(&bytes, TICKS),
            Some((PC, START + Duration::from_secs(1)))
        );
    }

    #[test]
    fn exact_format_and_usable_same_subnet_peer_required() {
        let bytes = packet(lan(PC));
        for n in 0..SIZE {
            assert!(decode(&bytes[..n], TICKS).is_none());
        }
        let mut extended = bytes.to_vec();
        extended.push(0);
        assert!(decode(&extended, TICKS).is_none());
        for pos in 0..=16 {
            let mut foreign = bytes;
            foreign[pos] ^= 0x80;
            assert!(decode(&foreign, TICKS).is_none());
        }
        for address in [
            [127, 0, 0, 1],
            [169, 254, 1, 1],
            [8, 8, 8, 8],
            [192, 168, 1, 15],
            [192, 168, 1, 0],
            [192, 168, 1, 255],
            [192, 168, 2, 1],
        ] {
            let mut bad = bytes;
            bad[17..].copy_from_slice(&address);
            assert!(decode(&bad, TICKS).is_none());
        }
    }

    #[test]
    fn rejects_bad_cached_future_and_old_receive_timestamps() {
        let bytes = packet(lan(PC));
        for ticks in [i64::MIN, 0, TICKS + 10_000_001, i64::MAX] {
            assert!(decode(&bytes, ticks).is_none());
        }
        let now = START + Duration::from_secs(2);
        let laptop = lan(Ipv4Addr::new(192, 168, 1, 15));
        assert!(hint(laptop, &bytes, TICKS, now, now).is_none());
        assert!(hint(laptop, &bytes, TICKS, START, now + FRESH).is_none());
        let mut scan = Scan::new();
        assert!(scan.begin());
        scan.complete(Ok(decode(&bytes, TICKS)));
        assert_eq!(scan.finish(now + FRESH), Err(NO_HINT));
    }

    #[test]
    fn repeats_refresh_one_invitation_even_if_callbacks_complete_out_of_order() {
        let mut scan = Scan::new();
        let now = START + Duration::from_secs(5);
        assert!(scan.begin() && scan.begin() && scan.begin());
        scan.complete(Ok(Some((PC, now))));
        scan.complete(Ok(None));
        scan.complete(Ok(Some((PC, START))));
        assert_eq!(scan.finish(now), Ok(PC));
        assert!(!scan.begin());
        assert!(scan.finish(now).is_err());
    }

    #[test]
    fn an_unresolved_callback_or_second_host_prevents_selection() {
        let mut scan = Scan::new();
        assert!(scan.begin() && scan.begin());
        scan.complete(Ok(Some((PC, START))));
        assert_eq!(scan.finish(START), Err(AMBIGUOUS));
        scan.complete(Ok(Some((PC, START))));
        assert!(!scan.begin());
        assert!(scan.finish(START).is_err());

        let mut scan = Scan::new();
        assert!(scan.begin() && scan.begin() && scan.begin());
        scan.complete(Ok(Some((PC, START))));
        scan.complete(Ok(Some((Ipv4Addr::new(192, 168, 1, 22), START))));
        scan.complete(Ok(Some((PC, START))));
        assert_eq!(scan.finish(START), Err(AMBIGUOUS));
    }

    #[test]
    fn no_result_after_empty_scan_flood_or_read_failure() {
        assert_eq!(Scan::new().finish(START), Err(NO_HINT));
        let mut scan = Scan::new();
        for _ in 0..EVENT_LIMIT {
            assert!(scan.begin());
            scan.complete(Ok(Some((PC, START))));
        }
        assert!(!scan.begin());
        assert_eq!(scan.finish(START), Err(AMBIGUOUS));

        let mut scan = Scan::new();
        assert!(scan.begin() && scan.begin());
        scan.complete(Err(UNAVAILABLE));
        scan.complete(Ok(Some((PC, START))));
        assert_eq!(scan.finish(START), Err(UNAVAILABLE));
    }

    #[test]
    fn cancelled_or_expired_attempts_cannot_start() {
        let now = Instant::now();
        let cancel = AtomicBool::new(false);
        assert_eq!(active(now, &cancel), Err(EXPIRED));
        assert_eq!(active(now + FRESH, &cancel), Ok(()));
        cancel.store(true, Ordering::Release);
        assert_eq!(active(now + FRESH, &cancel), Err(EXPIRED));
    }

    #[test]
    fn watcher_loss_or_cancellation_discards_a_valid_report() {
        let scan = Mutex::new(Scan::new());
        let cancel = AtomicBool::new(false);
        assert!(scan.lock().unwrap().begin());
        scan.lock()
            .unwrap()
            .complete(Ok(Some((PC, SystemTime::now()))));
        let mut polls = 0;
        assert_eq!(
            collect(&scan, Instant::now() + FRESH, &cancel, || {
                polls += 1;
                polls == 1
            }),
            Err(UNAVAILABLE)
        );
        assert_eq!(polls, 2);
        cancel.store(true, Ordering::Release);
        assert_eq!(
            collect(&scan, Instant::now(), &cancel, || panic!()),
            Err(EXPIRED)
        );
    }
}
