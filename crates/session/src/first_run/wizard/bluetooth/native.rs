use super::*;
use std::{
    marker::PhantomData,
    rc::Rc,
    sync::{
        Arc,
        mpsc::{Receiver, sync_channel},
    },
};
use windows::{
    Devices::Bluetooth::Advertisement::{
        BluetoothLEAdvertisement as Payload, BluetoothLEAdvertisementBytePattern as Pattern,
        BluetoothLEAdvertisementDataSection as Section,
        BluetoothLEAdvertisementDataTypes as DataTypes, BluetoothLEAdvertisementFilter as Filter,
        BluetoothLEAdvertisementPublisher as Publisher,
        BluetoothLEAdvertisementPublisherStatus as Publishing,
        BluetoothLEAdvertisementPublisherStatusChangedEventArgs as Changed,
        BluetoothLEAdvertisementReceivedEventArgs as Event,
        BluetoothLEAdvertisementWatcher as Watcher,
        BluetoothLEAdvertisementWatcherStatus as Watching,
        BluetoothLEAdvertisementWatcherStoppedEventArgs as Stopped, BluetoothLEScanningMode,
    },
    Devices::Bluetooth::BluetoothError,
    Foundation::TypedEventHandler,
    Storage::Streams::{DataReader, DataWriter, IBuffer},
    Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize, RoUninitialize},
    core::{Error, Result as WinResult},
};
use windows_sys::Win32::Foundation::E_ACCESSDENIED;

const ADVERTISE: &str = "The gaming PC could not start advertising over Bluetooth LE. Check that the adapter supports advertising or choose LAN on both PCs.";
const ADVERTISE_LOST: &str =
    "The gaming PC stopped advertising. Check Bluetooth on this PC and show a new code.";
const SCAN_SETUP: &str = "Windows could not prepare the Bluetooth LE scanner on this laptop. Check the Bluetooth driver or use LAN on both PCs.";
const SCAN_START: &str = "This laptop could not start scanning. Check Bluetooth LE in Windows Settings or use LAN on both PCs.";
const SCAN_LOST: &str =
    "Bluetooth scanning stopped early. Check Bluetooth on this laptop and try a new code.";
const DENIED: &str = "Windows denied Bluetooth access. Check this app’s permissions on this PC or use LAN on both PCs.";
const CLEANUP: &str = "Windows could not confirm Bluetooth discovery stopped. Close Stream I/O on both PCs before trying a new code.";

fn failure(error: Error, fallback: &'static str) -> &'static str {
    if error.code().0 == E_ACCESSDENIED {
        DENIED
    } else {
        fallback
    }
}

// Windows exposes the cause in a separate event that can trail Status().
// Wait only on a terminal failure, never for a successful scan or invitation.
fn aborted(errors: &Receiver<BluetoothError>, fallback: &'static str) -> &'static str {
    match errors.recv_timeout(POLL) {
        Ok(BluetoothError::DisabledByUser) => {
            "Bluetooth is off on this PC. Turn it on in Windows Settings or choose LAN on both PCs."
        }
        Ok(BluetoothError::DisabledByPolicy) => {
            "Windows policy blocks Bluetooth on this PC. Choose LAN on both PCs or contact your administrator."
        }
        Ok(BluetoothError::ConsentRequired) => DENIED,
        Ok(BluetoothError::RadioNotAvailable) => {
            "The Bluetooth radio is unavailable on this PC. Check the adapter and Bluetooth settings or use LAN on both PCs."
        }
        Ok(BluetoothError::NotSupported | BluetoothError::TransportNotSupported) => {
            "This PC does not support the requested Bluetooth LE operation. Use LAN on both PCs."
        }
        Ok(BluetoothError::ResourceInUse) => {
            "Bluetooth is busy on this PC. Close other Bluetooth discovery apps and try a new code."
        }
        _ => fallback,
    }
}

// !Send and !Sync. The scoped pairing worker owns this guard and drops
// its WinRT objects first. Callbacks own no pointers into the worker.
struct Apartment(PhantomData<Rc<()>>);

impl Apartment {
    fn enter() -> WinResult<Self> {
        // SAFETY: initialize only the calling thread. A successful call,
        // including S_FALSE, is balanced by exactly one same-thread drop.
        unsafe { RoInitialize(RO_INIT_MULTITHREADED) }?;
        Ok(Self(PhantomData))
    }
}

impl Drop for Apartment {
    fn drop(&mut self) {
        // SAFETY: this guard can only be constructed by enter, above.
        unsafe { RoUninitialize() };
    }
}

fn buffer(bytes: &[u8]) -> WinResult<IBuffer> {
    let writer = DataWriter::new()?;
    writer.WriteBytes(bytes)?;
    writer.DetachBuffer()
}

// Stop requests may complete asynchronously. Don't proceed to code pairing
// until the local WinRT object confirms that it has stopped.
fn await_stop(mut stopped: impl FnMut() -> WinResult<bool>) -> Step<()> {
    let end = Instant::now() + Duration::from_millis(500);
    while !stopped().map_err(|_| CLEANUP)? {
        if Instant::now() >= end {
            return Err(CLEANUP);
        }
        thread::sleep(POLL);
    }
    Ok(())
}

fn payload(lan: Lan) -> WinResult<Payload> {
    let section = Section::Create(DataTypes::ServiceData128BitUuids()?, &buffer(&packet(lan))?)?;
    let advertisement = Payload::new()?;
    advertisement.DataSections()?.Append(&section)?;
    Ok(advertisement)
}

pub struct Advertisement {
    publisher: Publisher,
    token: Option<i64>,
    errors: Receiver<BluetoothError>,
    running: bool,
    _apartment: Apartment,
}

pub fn advertise(lan: Lan, end: Instant, cancel: &AtomicBool) -> Step<Advertisement> {
    active(end, cancel)?;
    let apartment = Apartment::enter().map_err(|e| failure(e, ADVERTISE))?;
    let publisher = payload(lan)
        .and_then(|ad| Publisher::Create(&ad))
        .map_err(|e| failure(e, ADVERTISE))?;
    let (sender, errors) = sync_channel(1);
    let handler = TypedEventHandler::<Publisher, Changed>::new(move |_, args| {
        let _ = std::panic::catch_unwind(|| {
            if let Ok(error) = args.ok().and_then(Changed::Error)
                && error != BluetoothError::Success
            {
                let _ = sender.try_send(error);
            }
        });
        Ok(())
    });
    let token = publisher
        .StatusChanged(&handler)
        .map_err(|e| failure(e, ADVERTISE))?;
    let advertisement = Advertisement {
        publisher,
        token: Some(token),
        errors,
        running: true,
        _apartment: apartment,
    };
    active(end, cancel)?;
    advertisement
        .publisher
        .Start()
        .map_err(|e| failure(e, ADVERTISE))?;
    await_start(end, cancel, ADVERTISE, || {
        match advertisement.publisher.Status() {
            Ok(Publishing::Started) => Ok(true),
            Ok(Publishing::Waiting | Publishing::Created) => Ok(false),
            Ok(_) => Err(aborted(&advertisement.errors, ADVERTISE)),
            Err(e) => Err(failure(e, ADVERTISE)),
        }
    })?;
    Ok(advertisement)
}

impl Advertisement {
    pub fn check(&self) -> Step<()> {
        match self.publisher.Status() {
            Ok(Publishing::Started) => Ok(()),
            Ok(_) => Err(aborted(&self.errors, ADVERTISE_LOST)),
            Err(e) => Err(failure(e, ADVERTISE_LOST)),
        }
    }

    pub fn stop(mut self) -> Step<()> {
        self.publisher.Stop().map_err(|_| CLEANUP)?;
        await_stop(|| Ok(self.publisher.Status()? == Publishing::Stopped))?;
        self.running = false;
        self.detach()
    }

    fn detach(&mut self) -> Step<()> {
        if let Some(token) = self.token.take() {
            self.publisher
                .RemoveStatusChanged(token)
                .map_err(|_| CLEANUP)?;
        }
        Ok(())
    }
}

impl Drop for Advertisement {
    fn drop(&mut self) {
        if self.running {
            let _ = self.publisher.Stop();
        }
        let _ = self.detach();
    }
}

fn read(ad: &Payload, kind: u8, ticks: i64, start: SystemTime) -> WinResult<Option<Hint>> {
    let sections = ad.GetSectionsByType(kind)?;
    if sections.Size()? != 1 {
        return Ok(None);
    }
    let data = sections.GetAt(0)?.Data()?;
    if data.Length()? != SIZE as u32 {
        return Ok(None);
    }
    let mut bytes = [0; SIZE];
    DataReader::FromBuffer(&data)?.ReadBytes(&mut bytes)?;
    Ok(hint(&bytes, ticks, start, SystemTime::now()))
}

fn filter(kind: u8) -> WinResult<Filter> {
    let filter = Filter::new()?;
    filter
        .BytePatterns()?
        .Append(&Pattern::Create(kind, 0, &buffer(&UUID)?)?)?;
    Ok(filter)
}

struct Subscription {
    watcher: Watcher,
    tokens: Option<(i64, i64)>,
    errors: Receiver<BluetoothError>,
    scan: Arc<Mutex<Scan>>,
}

impl Subscription {
    fn new(lan: Lan, end: Instant) -> WinResult<Self> {
        let kind = DataTypes::ServiceData128BitUuids()?;
        let watcher = Watcher::Create(&filter(kind)?)?;
        watcher.SetScanningMode(BluetoothLEScanningMode::Passive)?;
        let scan = Arc::new(Mutex::new(Scan::new(lan)));
        let pending = Arc::clone(&scan);
        let start = SystemTime::now();
        let handler = TypedEventHandler::<Watcher, Event>::new(move |_, args| {
            // No WinRT calls under the lock and no exception or Rust panic
            // crosses the callback ABI. A poisoned scan fails closed.
            let _ = std::panic::catch_unwind(|| {
                if Instant::now() >= end || !pending.lock().is_ok_and(|mut s| s.begin()) {
                    return;
                }
                let next = args.ok().and_then(|event| {
                    read(
                        &event.Advertisement()?,
                        kind,
                        event.Timestamp()?.UniversalTime,
                        start,
                    )
                });
                if let Ok(mut scan) = pending.lock() {
                    scan.complete(next.map_err(|e| failure(e, READ_FAILED)));
                }
            });
            Ok(())
        });
        let (sender, errors) = sync_channel(1);
        let stopped = TypedEventHandler::<Watcher, Stopped>::new(move |_, args| {
            let _ = std::panic::catch_unwind(|| {
                if let Ok(error) = args.ok().and_then(Stopped::Error) {
                    let _ = sender.try_send(error);
                }
            });
            Ok(())
        });
        let received = watcher.Received(&handler)?;
        let stopped = watcher.Stopped(&stopped).inspect_err(|_| {
            let _ = watcher.RemoveReceived(received);
        })?;
        Ok(Self {
            watcher,
            tokens: Some((received, stopped)),
            errors,
            scan,
        })
    }

    fn stop(&mut self) -> Step<()> {
        if let Some((received, stopped)) = self.tokens.take() {
            if let Ok(mut scan) = self.scan.lock() {
                scan.result = Err(READ_FAILED);
            }
            // Attempt every operation even when one fails.
            let stop = self.watcher.Stop();
            let remove = self.watcher.RemoveReceived(received);
            let detach = self.watcher.RemoveStopped(stopped);
            stop.and(remove).and(detach).map_err(|_| CLEANUP)?;
        }
        Ok(())
    }
}

impl Drop for Subscription {
    fn drop(&mut self) {
        let _ = self.stop();
    }
}

pub fn find(lan: Lan, end: Instant, cancel: &AtomicBool) -> Step<Ipv4Addr> {
    active(end, cancel)?;
    let _apartment = Apartment::enter().map_err(|e| failure(e, SCAN_SETUP))?;
    let mut subscription = Subscription::new(lan, end).map_err(|e| failure(e, SCAN_SETUP))?;
    active(end, cancel)?;
    subscription
        .watcher
        .Start()
        .map_err(|e| failure(e, SCAN_START))?;
    await_start(end, cancel, SCAN_START, || {
        match subscription.watcher.Status() {
            Ok(Watching::Started) => Ok(true),
            Ok(Watching::Created) => Ok(false),
            Ok(_) => Err(aborted(&subscription.errors, SCAN_START)),
            Err(e) => Err(failure(e, SCAN_START)),
        }
    })?;
    let result = collect(&subscription.scan, end, cancel, || {
        match subscription.watcher.Status() {
            Ok(Watching::Started) => Ok(()),
            Ok(_) => Err(aborted(&subscription.errors, SCAN_LOST)),
            Err(e) => Err(failure(e, SCAN_LOST)),
        }
    });
    let stopped = subscription.stop();
    if cancel.load(Ordering::Acquire) {
        return Err(EXPIRED);
    }
    // Preserve the original failure if Windows already aborted the scan.
    let candidate = result?;
    stopped?;
    await_stop(|| Ok(subscription.watcher.Status()? == Watching::Stopped))?;
    after_stop(candidate, SystemTime::now(), cancel)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn winrt_filter_and_payload_round_trip_without_starting_a_radio() -> WinResult<()> {
        let _apartment = Apartment::enter()?;
        let kind = DataTypes::ServiceData128BitUuids()?;
        assert_eq!(kind, 0x21);
        let patterns = filter(kind)?.BytePatterns()?;
        assert_eq!(patterns.Size()?, 1);
        let pattern = patterns.GetAt(0)?;
        assert_eq!((pattern.DataType()?, pattern.Offset()?), (kind, 0));
        let data = pattern.Data()?;
        assert_eq!(data.Length()?, UUID.len() as u32);
        let mut bytes = [0; UUID.len()];
        DataReader::FromBuffer(&data)?.ReadBytes(&mut bytes)?;
        assert_eq!(bytes, UUID);

        payload_round_trip(kind)?;
        Ok(())
    }

    fn payload_round_trip(kind: u8) -> WinResult<()> {
        let host = Lan::new(Ipv4Addr::new(192, 168, 1, 21), 24, 1).unwrap();
        let ad = payload(host)?;
        let start = SystemTime::now();
        let ticks = 116_444_736_000_000_000
            + (start.duration_since(UNIX_EPOCH).unwrap().as_nanos() / 100) as i64;
        assert_eq!(read(&ad, kind, ticks, start)?, Some((host.ip, start)));
        ad.DataSections()?
            .Append(&Section::Create(kind, &buffer(&packet(host))?)?)?;
        assert_eq!(read(&ad, kind, ticks, start)?, None);
        Ok(())
    }

    #[test]
    fn abort_reports_only_the_cause_windows_supplied() {
        let denied = Error::from_hresult(windows::core::HRESULT(E_ACCESSDENIED));
        assert_eq!(failure(denied, SCAN_SETUP), DENIED);
        let (sender, errors) = sync_channel(1);
        sender.try_send(BluetoothError::DisabledByPolicy).unwrap();
        assert!(aborted(&errors, SCAN_START).contains("policy"));
        sender.try_send(BluetoothError::DisabledByUser).unwrap();
        assert!(aborted(&errors, ADVERTISE).contains("off"));
        sender.try_send(BluetoothError::OtherError).unwrap();
        assert_eq!(aborted(&errors, SCAN_START), SCAN_START);
        drop(sender);
        assert_eq!(aborted(&errors, ADVERTISE), ADVERTISE);
    }

    #[test]
    fn asynchronous_stop_requires_confirmation() {
        let mut states = [false, true].into_iter();
        assert_eq!(await_stop(|| Ok(states.next().unwrap())), Ok(()));
        assert_eq!(states.len(), 0);
        assert_eq!(await_stop(|| Err(Error::empty())), Err(CLEANUP));
    }
}
