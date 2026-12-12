use super::*;
use std::{marker::PhantomData, rc::Rc, sync::Arc};
use windows::{
    Devices::Bluetooth::Advertisement::{
        BluetoothLEAdvertisementBytePattern as Pattern,
        BluetoothLEAdvertisementDataSection as Section,
        BluetoothLEAdvertisementDataTypes as DataTypes,
        BluetoothLEAdvertisementPublisher as Publisher,
        BluetoothLEAdvertisementPublisherStatus as Publishing,
        BluetoothLEAdvertisementReceivedEventArgs as Event,
        BluetoothLEAdvertisementWatcher as Watcher,
        BluetoothLEAdvertisementWatcherStatus as Watching, BluetoothLEScanningMode,
    },
    Foundation::TypedEventHandler,
    Storage::Streams::{DataReader, DataWriter, IBuffer},
    Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize, RoUninitialize},
    core::Result as WinResult,
};

// !Send and !Sync. The scoped pairing worker owns this guard and drops
// its WinRT objects first. Callbacks own no pointers into the worker.
struct Apartment(PhantomData<Rc<()>>);

impl Apartment {
    fn enter() -> Step<Self> {
        // SAFETY: initialize only the calling thread. A successful call,
        // including S_FALSE, is balanced by exactly one same-thread drop.
        unsafe { RoInitialize(RO_INIT_MULTITHREADED) }.map_err(|_| UNAVAILABLE)?;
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
    while !stopped().map_err(|_| UNAVAILABLE)? {
        if Instant::now() >= end {
            return Err(UNAVAILABLE);
        }
        thread::sleep(POLL);
    }
    Ok(())
}

fn publisher(lan: Lan) -> WinResult<Publisher> {
    let section = Section::Create(DataTypes::ServiceData128BitUuids()?, &buffer(&packet(lan))?)?;
    let publisher = Publisher::new()?;
    publisher
        .Advertisement()?
        .DataSections()?
        .Append(&section)?;
    Ok(publisher)
}

pub struct Advertisement {
    publisher: Publisher,
    running: bool,
    _apartment: Apartment,
}

pub fn advertise(lan: Lan, end: Instant, cancel: &AtomicBool) -> Step<Advertisement> {
    active(end, cancel)?;
    let apartment = Apartment::enter()?;
    let advertisement = Advertisement {
        publisher: publisher(lan).map_err(|_| UNAVAILABLE)?,
        running: true,
        _apartment: apartment,
    };
    active(end, cancel)?;
    advertisement.publisher.Start().map_err(|_| UNAVAILABLE)?;
    // Windows may briefly queue a publisher while the adapter is busy.
    let setup = Instant::now() + Duration::from_secs(3);
    loop {
        active(end, cancel)?;
        match advertisement.publisher.Status() {
            Ok(Publishing::Started) => return Ok(advertisement),
            Ok(Publishing::Waiting | Publishing::Created) if Instant::now() < setup => {
                thread::sleep(POLL)
            }
            _ => return Err(UNAVAILABLE),
        }
    }
}

impl Advertisement {
    pub fn check(&self) -> Step<()> {
        match self.publisher.Status() {
            Ok(Publishing::Started) => Ok(()),
            _ => Err(UNAVAILABLE),
        }
    }

    pub fn stop(mut self) -> Step<()> {
        self.publisher.Stop().map_err(|_| UNAVAILABLE)?;
        await_stop(|| Ok(self.publisher.Status()? == Publishing::Stopped))?;
        self.running = false;
        Ok(())
    }
}

impl Drop for Advertisement {
    fn drop(&mut self) {
        if self.running {
            let _ = self.publisher.Stop();
        }
    }
}

fn read(event: &Event, kind: u8, lan: Lan, start: SystemTime) -> WinResult<Option<Hint>> {
    let sections = event.Advertisement()?.GetSectionsByType(kind)?;
    if sections.Size()? != 1 {
        return Ok(None);
    }
    let data = sections.GetAt(0)?.Data()?;
    if data.Length()? != SIZE as u32 {
        return Ok(None);
    }
    let mut bytes = [0; SIZE];
    DataReader::FromBuffer(&data)?.ReadBytes(&mut bytes)?;
    Ok(hint(
        lan,
        &bytes,
        event.Timestamp()?.UniversalTime,
        start,
        SystemTime::now(),
    ))
}

struct Subscription {
    watcher: Watcher,
    token: Option<i64>,
    scan: Arc<Mutex<Scan>>,
}

impl Subscription {
    fn new(lan: Lan, end: Instant) -> WinResult<Self> {
        let kind = DataTypes::ServiceData128BitUuids()?;
        let watcher = Watcher::new()?;
        watcher.SetScanningMode(BluetoothLEScanningMode::Passive)?;
        let filter = Pattern::Create(kind, 0, &buffer(&UUID)?)?;
        watcher
            .AdvertisementFilter()?
            .BytePatterns()?
            .Append(&filter)?;
        let scan = Arc::new(Mutex::new(Scan::new()));
        let pending = Arc::clone(&scan);
        let start = SystemTime::now();
        let handler = TypedEventHandler::<Watcher, Event>::new(move |_, args| {
            // No WinRT calls under the lock and no exception or Rust panic
            // crosses the callback ABI. A poisoned scan fails closed.
            let _ = std::panic::catch_unwind(|| {
                if Instant::now() >= end || !pending.lock().is_ok_and(|mut s| s.begin()) {
                    return;
                }
                let next = args.ok().and_then(|event| read(event, kind, lan, start));
                if let Ok(mut scan) = pending.lock() {
                    scan.complete(next.map_err(|_| UNAVAILABLE));
                }
            });
            Ok(())
        });
        let token = watcher.Received(&handler)?;
        Ok(Self {
            watcher,
            token: Some(token),
            scan,
        })
    }

    fn stop(&mut self) -> Step<()> {
        if let Some(token) = self.token.take() {
            if let Ok(mut scan) = self.scan.lock() {
                scan.result = Err(UNAVAILABLE);
            }
            // Attempt both operations even when one fails.
            let stop = self.watcher.Stop();
            let remove = self.watcher.RemoveReceived(token);
            stop.and(remove).map_err(|_| UNAVAILABLE)?;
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
    let _apartment = Apartment::enter()?;
    let mut subscription = Subscription::new(lan, end).map_err(|_| UNAVAILABLE)?;
    active(end, cancel)?;
    subscription.watcher.Start().map_err(|_| UNAVAILABLE)?;
    let ip = collect(&subscription.scan, end, cancel, || {
        matches!(subscription.watcher.Status(), Ok(Watching::Started))
    })?;
    subscription.stop()?;
    await_stop(|| Ok(subscription.watcher.Status()? == Watching::Stopped))?;
    if cancel.load(Ordering::Acquire) {
        return Err(EXPIRED);
    }
    Ok(ip)
}
