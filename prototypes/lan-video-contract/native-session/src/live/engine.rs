//! Best-effort local evidence for the supervised synthetic codec.
use std::sync::mpsc::{Receiver, Sender};

/// Intervals with valid GPU engine data for this codec process and role.
/// Positive intervals show local activity without attributing individual frames.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EngineActivity {
    pub samples: usize,
    pub active: usize,
}

pub(super) struct Monitor {
    // Drop wakes the worker without ever joining a possibly stuck PDH call.
    _stop: Sender<()>,
    updates: Receiver<EngineActivity>,
}

impl Monitor {
    #[cfg(not(windows))]
    pub(super) fn start(_: u32, _: bool) -> Option<Self> {
        None
    }

    pub(super) fn snapshot(&self) -> Option<EngineActivity> {
        self.updates.try_recv().ok()
    }
}

#[cfg(any(windows, test))]
mod sampling {
    use super::{EngineActivity, Monitor};
    use std::{
        sync::{
            atomic::{AtomicBool, Ordering},
            mpsc::{self, RecvTimeoutError},
        },
        thread,
        time::Duration,
    };

    // A successful collection can advance the query clock without any
    // valid matching instances. None for the whole collection breaks the pair.
    pub(super) struct Collection {
        pub at: i64,
        pub active: Option<bool>,
    }

    // Reserve before spawning. If a provider hangs, even across repeated
    // trials there can only be one outstanding worker and query per process.
    struct Slot(&'static AtomicBool);
    impl Drop for Slot {
        fn drop(&mut self) {
            self.0.store(false, Ordering::Release);
        }
    }

    impl Monitor {
        #[cfg(windows)]
        pub(in crate::live) fn start(pid: u32, host: bool) -> Option<Self> {
            static BUSY: AtomicBool = AtomicBool::new(false);
            Self::spawn(&BUSY, Duration::from_secs(1), move || {
                let mut query = super::pdh::Query::open(pid, host)?;
                Some(move || query.collect())
            })
        }

        fn spawn<F: FnMut() -> Option<Collection>>(
            busy: &'static AtomicBool,
            period: Duration,
            open: impl FnOnce() -> Option<F> + Send + 'static,
        ) -> Option<Self> {
            if busy.swap(true, Ordering::Acquire) {
                return None;
            }
            let slot = Slot(busy);
            let (stop, cancelled) = mpsc::channel();
            let (send, updates) = mpsc::sync_channel(1);
            thread::Builder::new()
                .spawn(move || {
                    let _slot = slot;
                    let Some(mut collect) = open() else { return };
                    let mut previous = None;
                    let mut activity = EngineActivity {
                        samples: 0,
                        active: 0,
                    };
                    while matches!(cancelled.try_recv(), Err(mpsc::TryRecvError::Empty)) {
                        if let Some(active) = interval(&mut previous, collect()) {
                            activity.samples += 1;
                            activity.active += usize::from(active);
                            // The next snapshot also includes skipped updates.
                            let _ = send.try_send(activity);
                        }
                        if !matches!(
                            cancelled.recv_timeout(period),
                            Err(RecvTimeoutError::Timeout)
                        ) {
                            break;
                        }
                    }
                })
                .ok()?;
            Some(Self {
                _stop: stop,
                updates,
            })
        }
    }

    // PDH computes utilization from two collections. Prime again after a
    // failed collection, and never count a stale or backwards provider clock.
    fn interval(previous: &mut Option<i64>, reading: Option<Collection>) -> Option<bool> {
        let before = previous.take();
        let collection = reading.filter(|c| c.at > 0)?;
        *previous = Some(collection.at);
        if collection.at <= before? {
            return None;
        }
        collection.active
    }

    /// Keep a valid zero distinct from a missing/invalid sample. Parallel
    /// engines for the same codec contribute at most one vote per interval.
    pub(super) fn include(active: &mut Option<bool>, name: &str, pid: u32, host: bool, value: f64) {
        // Instance format: pid_N_luid_..._phys_..._eng_..._engtype_KIND.
        // Match entire fields. Neither a PID prefix nor another engine
        // (including 3D work done by the very same process) qualifies.
        let kind = if host { "VideoEncode" } else { "VideoDecode" };
        if let Some((id, rest)) = name
            .strip_prefix("pid_")
            .and_then(|s| s.split_once("_luid_"))
            && id.bytes().all(|b| b.is_ascii_digit())
            && id.parse::<u32>().ok() == Some(pid)
            && let Some((_, engine)) = rest.split_once("_engtype_")
            && engine.eq_ignore_ascii_case(kind)
            && (0.0..=100.0).contains(&value)
        {
            *active = Some(active.unwrap_or(false) || value > 0.0);
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        const ENCODE: &str = "pid_123_luid_0x00000000_0x00001111_phys_0_eng_0_engtype_VideoEncode";
        const DECODE: &str = "pid_123_luid_0x00000000_0x00001111_phys_0_eng_1_engtype_VideoDecode";

        #[test]
        fn exact_child_and_local_role_only() {
            let mut active = None;
            include(&mut active, ENCODE, 12, true, 5.0);
            include(&mut active, "pid_123_engtype_VideoEncode", 123, true, 5.0);
            include(&mut active, &ENCODE.replace("123", "+123"), 123, true, 5.0);
            include(&mut active, ENCODE, 123, false, 5.0);
            include(&mut active, DECODE, 123, true, 5.0);
            include(&mut active, &format!("{DECODE}Extra"), 123, false, 5.0);
            include(
                &mut active,
                &DECODE.replace("VideoDecode", "3D"),
                123,
                false,
                5.0,
            );
            assert_eq!(active, None);
            include(&mut active, DECODE, 123, false, 0.1);
            assert_eq!(active, Some(true));
        }

        #[test]
        fn invalid_missing_idle_and_positive_remain_distinct() {
            let mut active = None;
            for value in [f64::NAN, f64::INFINITY, -0.5, 101.0] {
                include(&mut active, ENCODE, 123, true, value);
            }
            assert_eq!(active, None);
            include(&mut active, ENCODE, 123, true, 0.0);
            assert_eq!(active, Some(false));
            include(
                &mut active,
                &ENCODE.replace("eng_0", "eng_1"),
                123,
                true,
                100.0,
            );
            include(&mut active, ENCODE, 123, true, 0.0);
            assert_eq!(active, Some(true));
        }

        #[test]
        fn first_collection_primes_and_failed_or_stale_clocks_do_not_count() {
            let mut previous = None;
            let mut observe = |sample: Option<(i64, Option<bool>)>| {
                interval(
                    &mut previous,
                    sample.map(|(at, active)| Collection { at, active }),
                )
            };
            assert_eq!(observe(Some((10, Some(true)))), None);
            assert_eq!(observe(Some((11, Some(false)))), Some(false));
            assert_eq!(observe(Some((11, Some(true)))), None);
            assert_eq!(observe(Some((9, Some(true)))), None);
            assert_eq!(observe(Some((0, Some(true)))), None);
            assert_eq!(observe(Some((12, Some(true)))), None);
            assert_eq!(observe(None), None);
            assert_eq!(observe(Some((13, Some(true)))), None);
            assert_eq!(observe(Some((14, None))), None);
            assert_eq!(observe(Some((15, Some(true)))), Some(true));
        }

        #[test]
        fn provider_failure_stall_and_repeated_cleanup_are_bounded() {
            static BUSY: AtomicBool = AtomicBool::new(false);
            const LIMIT: Duration = Duration::from_secs(2);
            let unsupported =
                || Monitor::spawn(&BUSY, LIMIT, || None::<fn() -> Option<Collection>>);
            let failed = unsupported().unwrap();
            assert_eq!(
                failed.updates.recv_timeout(LIMIT),
                Err(RecvTimeoutError::Disconnected)
            );

            let (request, scripted) = mpsc::channel();
            let (entered, calls) = mpsc::channel();
            let monitor = Monitor::spawn(&BUSY, Duration::ZERO, move || {
                Some(move || {
                    entered.send(()).unwrap();
                    scripted.recv_timeout(LIMIT).ok()
                })
            })
            .unwrap();
            calls.recv_timeout(LIMIT).unwrap();
            let step = |at, active| {
                request
                    .send(Collection {
                        at,
                        active: Some(active),
                    })
                    .unwrap();
                // Reaching the next collection proves the worker made
                // progress even with an unread snapshot in its only slot.
                calls.recv_timeout(LIMIT).unwrap();
            };
            step(1, true);
            assert_eq!(monitor.snapshot(), None);
            step(2, false);
            step(3, true);
            assert_eq!(
                monitor.snapshot(),
                Some(EngineActivity {
                    samples: 1,
                    active: 0
                })
            );
            step(4, true);
            assert_eq!(
                monitor.snapshot(),
                Some(EngineActivity {
                    samples: 3,
                    active: 2
                })
            );
            assert_eq!(monitor.snapshot(), None);

            drop(monitor._stop);
            assert!(unsupported().is_none());
            drop(request);
            assert_eq!(
                monitor.updates.recv_timeout(LIMIT),
                Err(RecvTimeoutError::Disconnected)
            );
            assert!(!BUSY.load(Ordering::Acquire));
        }
    }
}

#[cfg(windows)]
mod pdh {
    use super::sampling::{self, Collection};
    use std::{mem::MaybeUninit, ptr, slice};
    use windows_sys::Win32::System::Performance::{
        PDH_CSTATUS_NEW_DATA, PDH_CSTATUS_VALID_DATA, PDH_FMT_COUNTERVALUE_ITEM_W as Item,
        PDH_FMT_DOUBLE, PdhAddEnglishCounterW, PdhCloseQuery, PdhCollectQueryDataWithTime,
        PdhGetFormattedCounterArrayW, PdhOpenQueryW,
    };

    // The wildcard is required because engine instances appear dynamically.
    // Ignore oversized arrays. Only aggregate counts go to the supervisor.
    const MAX_BYTES: usize = 1024 * 1024;
    // PDH may leave the C struct padding uninitialized. Never interpret
    // the whole output as integers, even though we need 8-byte alignment.
    type Word = MaybeUninit<u64>;
    const _: () = assert!(align_of::<Item>() <= align_of::<Word>());

    pub(super) struct Query {
        handle: isize,
        counter: isize,
        buffer: Vec<Word>,
        pid: u32,
        host: bool,
    }

    impl Query {
        pub(super) fn open(pid: u32, host: bool) -> Option<Self> {
            let mut handle = 0;
            // SAFETY: null selects local real-time data. PDH writes one handle
            // synchronously. Query owns it on success, including add failure.
            if unsafe { PdhOpenQueryW(ptr::null(), 0, &mut handle) } != 0 {
                return None;
            }
            let mut query = Self {
                handle,
                counter: 0,
                buffer: Vec::new(),
                pid,
                host,
            };
            let path = windows_sys::w!(r"\GPU Engine(*)\Utilization Percentage");
            // SAFETY: static, NUL-terminated UTF-16 path, live query and
            // writable counter slot. PDH ties the counter to its query.
            if unsafe { PdhAddEnglishCounterW(handle, path, 0, &mut query.counter) } != 0 {
                return None;
            }
            let words = MAX_BYTES / size_of::<Word>();
            query.buffer.try_reserve_exact(words).ok()?;
            query.buffer.resize(words, Word::new(0));
            Some(query)
        }

        pub(super) fn collect(&mut self) -> Option<Collection> {
            let mut at = 0;
            // SAFETY: same worker owns the live query, timestamp is a writable
            // LARGE_INTEGER and the synchronous call retains no pointer.
            if unsafe { PdhCollectQueryDataWithTime(self.handle, &mut at) } != 0 {
                return None;
            }
            let mut bytes = MAX_BYTES as u32;
            let mut count = 0;
            let base = self.buffer.as_mut_ptr();
            // SAFETY: counter belongs to this query. The live, uniquely
            // borrowed array has MAX_BYTES at Item alignment. PDH fills both
            // the item table and the UTF-16 names into it before returning.
            let status = unsafe {
                PdhGetFormattedCounterArrayW(
                    self.counter,
                    PDH_FMT_DOUBLE,
                    &mut bytes,
                    &mut count,
                    base.cast(),
                )
            };
            let active = if status == 0 {
                // SAFETY: successful PDH_FMT_DOUBLE array, exclusively
                // owned by this worker and zero-filled before each call.
                unsafe {
                    inspect(
                        &self.buffer,
                        bytes as usize,
                        count as usize,
                        self.pid,
                        self.host,
                    )
                }
            } else {
                None
            };
            self.buffer.fill(Word::new(0));
            Some(Collection { at, active })
        }
    }

    /// # Safety
    /// The buffer must contain initialized PDH items with double values
    /// for valid statuses and an initialized UTF-16 tail. Size, count and
    /// name addresses are checked here before accessing any entries.
    unsafe fn inspect(
        buffer: &[Word],
        used: usize,
        count: usize,
        pid: u32,
        host: bool,
    ) -> Option<bool> {
        if used > size_of_val(buffer) || count > used / size_of::<Item>() {
            return None;
        }
        let mut active = None;
        let base = buffer.as_ptr();
        // SAFETY: PDH succeeded and the aligned table fits. PDH writes
        // the name pointer and status of each item. Only valid items
        // have a value. No writes or reallocations during inspection.
        let items = unsafe { slice::from_raw_parts(base.cast::<Item>(), count) };
        let names = size_of_val(items);
        for item in items {
            if !matches!(
                item.FmtValue.CStatus,
                PDH_CSTATUS_VALID_DATA | PDH_CSTATUS_NEW_DATA
            ) {
                continue;
            }
            let Some(offset) = item.szName.addr().checked_sub(base.addr()) else {
                continue;
            };
            if !(names..used).contains(&offset) || !offset.is_multiple_of(2) {
                continue;
            }
            // SAFETY: reconstruct the aligned name pointer from the
            // allocation. The zero-filled tail only holds PDH UTF-16
            // names. Bound each scan by the returned size and 128 units.
            let units = unsafe {
                slice::from_raw_parts(
                    base.cast::<u16>().add(offset / 2),
                    ((used - offset) / 2).min(128),
                )
            };
            let Some(end) = units.iter().position(|&unit| unit == 0) else {
                continue;
            };
            if let Ok(name) = String::from_utf16(&units[..end]) {
                // SAFETY: successful, valid PDH_FMT_DOUBLE item.
                let value = unsafe { item.FmtValue.Anonymous.doubleValue };
                sampling::include(&mut active, &name, pid, host, value);
            }
        }

        active
    }

    #[test]
    fn bounded_windows_array_requires_complete_valid_named_items() {
        let mut buffer = [Word::new(0); 32];
        let bytes = size_of_val(&buffer);
        let name = "pid_123_luid_0x00000000_0x00001111_phys_0_eng_0_engtype_VideoEncode";
        let used = size_of::<Item>() + (name.len() + 1) * 2;
        assert!(used <= bytes && name.is_ascii());
        let make = |buffer: &mut [Word; 32], status, displacement| {
            let item = buffer.as_mut_ptr().cast::<Item>();
            // SAFETY: zero-filled, aligned array has room for the item and
            // NUL-terminated ASCII-as-UTF16 name. A deliberately misaligned
            // name pointer in the last case is stored but never dereferenced.
            unsafe {
                let start = item.add(1).cast::<u16>();
                for (i, unit) in name.encode_utf16().enumerate() {
                    start.add(i).write(unit);
                }
                (*item).szName = start.wrapping_byte_add(displacement);
                (*item).FmtValue.CStatus = status;
                (*item).FmtValue.Anonymous.doubleValue = 0.125;
            }
        };
        // SAFETY: make writes the only item and fully initializes
        // the name in this otherwise zero-filled array.
        unsafe {
            make(&mut buffer, PDH_CSTATUS_NEW_DATA, 0);
            assert_eq!(inspect(&buffer, used, 1, 123, true), Some(true));
            assert_eq!(inspect(&buffer, used - 2, 1, 123, true), None);
            assert_eq!(inspect(&buffer, bytes + 1, 1, 123, true), None);
            assert_eq!(inspect(&buffer, used, usize::MAX, 123, true), None);
            make(&mut buffer, u32::MAX, 0);
            assert_eq!(inspect(&buffer, used, 1, 123, true), None);
            make(&mut buffer, PDH_CSTATUS_VALID_DATA, 1);
            assert_eq!(inspect(&buffer, used, 1, 123, true), None);
        }
    }

    impl Drop for Query {
        fn drop(&mut self) {
            // SAFETY: only constructed for a successful open. No concurrent
            // users. Closing the query releases its counters exactly once.
            unsafe { PdhCloseQuery(self.handle) };
        }
    }
}
