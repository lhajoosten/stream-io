use crate::trial::{
    self, Choice, Console, Error, Finished, Mode, Output, Packet, Prompt, QUEUE_FRAMES, Result,
};
use std::io::{self, BufRead, Read};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use stream_io_audio_clock::{SAMPLE_RATE, SAMPLES};
use windows::Win32::Devices::FunctionDiscovery::PKEY_Device_FriendlyName;
use windows::Win32::Media::Audio::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Console::{CTRL_BREAK_EVENT, CTRL_C_EVENT, SetConsoleCtrlHandler};
use windows::core::{BOOL, BSTR};

impl From<windows::core::Error> for Error {
    fn from(error: windows::core::Error) -> Self {
        match error.code() {
            AUDCLNT_E_DEVICE_INVALIDATED | AUDCLNT_E_RESOURCES_INVALIDATED => Error::OutputLost,
            _ => Error::Device,
        }
    }
}

static CANCEL: AtomicBool = AtomicBool::new(false);

// Windows invokes this on a system thread. A process-lifetime atomic is the
// only shared state. No allocation, COM, locks, user data or unwinding.
unsafe extern "system" fn cancel(event: u32) -> BOOL {
    let handled = matches!(event, CTRL_C_EVENT | CTRL_BREAK_EVENT);
    if handled {
        CANCEL.store(true, Ordering::Relaxed);
    }
    handled.into()
}

pub fn run(mode: Mode) -> Result {
    struct Apartment;
    impl Drop for Apartment {
        fn drop(&mut self) {
            // SAFETY: balances exactly one successful initialization on this
            // thread. All interface owners below have already been dropped.
            unsafe { CoUninitialize() };
        }
    }

    // SAFETY: first COM use on the main thread, reserved pointer is null.
    unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()? };
    let _apartment = Apartment;
    trial::run(&mut LocalConsole, mode)
}

struct LocalConsole;

impl Console for LocalConsole {
    type Device = IMMDevice;

    fn enumerate(&mut self) -> Result<Vec<(String, IMMDevice)>> {
        // SAFETY: initialized apartment, system enumerator class, no aggregation.
        // The returned interfaces never leave this thread.
        let endpoints = unsafe {
            let enumerator: IMMDeviceEnumerator =
                CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_INPROC_SERVER)?;
            enumerator.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE)?
        };
        // SAFETY: live collection in the same apartment.
        let count = unsafe { endpoints.GetCount()? };
        if !(1..=64).contains(&count) {
            return Err(Error::Device);
        }

        let mut devices = Vec::new();
        for index in 0..count {
            // SAFETY: index is within the snapshot, property key is static and
            // the owned PROPVARIANT and BSTR release their storage via Drop.
            let (device, name) = unsafe {
                let device = endpoints.Item(index)?;
                let properties = device.OpenPropertyStore(STGM_READ)?;
                let value = properties.GetValue(&PKEY_Device_FriendlyName)?;
                (device, BSTR::try_from(&value)?)
            };
            let name = String::from_utf16(&name).map_err(|_| Error::Device)?;
            println!("{}  {}", index + 1, name.escape_debug());
            devices.push((name, device));
        }
        Ok(devices)
    }

    fn read(&mut self, prompt: Prompt) -> Result<String> {
        match prompt {
            Prompt::Reselect { lost } => {
                if lost {
                    println!("Output lost. Stream closed.");
                } else {
                    println!("Stream drained and closed.");
                }
                println!("Enter reselect for a fresh list and one more trial, or q to finish.");
            }
            Prompt::Select { required_gain } => {
                println!("Confirm a unique output above. Use a safe listening level.");
                println!("Playback begins with 100 ms of silence. Press Ctrl+C to stop.");
                match required_gain {
                    None => println!(
                        "Enter N mute, N level 1 through N level 5 (brief audible tone), or q to exit."
                    ),
                    Some(0) => println!(
                        "Enter N mute for another silent trial on this list, or q to exit."
                    ),
                    Some(gain) => println!(
                        "Enter N level {gain} to approve a new audible tone on this list, or q to exit."
                    ),
                }
            }
        }
        let mut line = String::new();
        io::stdin()
            .lock()
            .take(64)
            .read_line(&mut line)
            .map_err(|_| Error::InvalidChoice)?;
        if !line.ends_with('\n') {
            return Err(Error::InvalidChoice);
        }
        Ok(line)
    }

    fn check_cancelled(&self) -> Result {
        if CANCEL.load(Ordering::Relaxed) {
            Err(Error::Cancelled)
        } else {
            Ok(())
        }
    }

    fn render(&mut self, device: IMMDevice, choice: Choice) -> Result<Finished> {
        // SAFETY: static, ABI-matched callback with no borrowed state. Remove
        // this same callback once the stream has been released, even on error.
        unsafe { SetConsoleCtrlHandler(Some(cancel), true)? };
        let start = Instant::now();
        let result = self
            .check_cancelled()
            .and_then(|()| Stream::open(&device))
            .map(|stream| {
                trial::play(
                    stream,
                    choice,
                    || self.check_cancelled().map(|()| start.elapsed()),
                    || std::thread::sleep(Duration::from_millis(3)),
                )
            });
        // SAFETY: registration above succeeded. Callback state remains valid
        // through process exit even if a notification is already in flight.
        let removed = unsafe { SetConsoleCtrlHandler(Some(cancel), false) };
        let finished = result?;
        removed?;
        self.check_cancelled()?;
        Ok(finished)
    }
}

// Field drop order releases the service before its client, on the activating thread.
struct Stream {
    render: IAudioRenderClient,
    client: IAudioClient,
}

impl Stream {
    fn open(device: &IMMDevice) -> Result<Self> {
        const _: () = assert!(size_of::<Packet>() == SAMPLES * 4);
        let format = WAVEFORMATEX {
            wFormatTag: WAVE_FORMAT_PCM as u16,
            nChannels: 2,
            nSamplesPerSec: SAMPLE_RATE as u32,
            nAvgBytesPerSec: SAMPLE_RATE as u32 * 4,
            nBlockAlign: 4,
            wBitsPerSample: 16,
            cbSize: 0,
        };
        // SAFETY: only the chosen render interface from the retained snapshot.
        // No activation parameters. The fixed stereo PCM descriptor is live
        // for Initialize. Request 50 ms in 100 ns units, default periodicity.
        let client: IAudioClient = unsafe {
            if device.GetState()? != DEVICE_STATE_ACTIVE {
                return Err(Error::OutputLost);
            }
            device.Activate(CLSCTX_ALL, None)?
        };
        // SAFETY: fresh client, valid format above. Acquire a render service
        // only after successful shared initialization and capacity check.
        let render = unsafe {
            client.Initialize(
                AUDCLNT_SHAREMODE_SHARED,
                AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM
                    | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY
                    | AUDCLNT_STREAMFLAGS_NOPERSIST,
                i64::from(QUEUE_FRAMES) * 10_000_000 / SAMPLE_RATE as i64,
                0,
                &format,
                None,
            )?;
            if client.GetBufferSize()? < QUEUE_FRAMES {
                return Err(Error::Device);
            }
            client.GetService()?
        };
        Ok(Self { render, client })
    }
}

impl Output for Stream {
    fn write(&mut self, packet: &Packet) -> Result {
        // SAFETY: GetBuffer grants SAMPLES stereo frames (4 bytes each) for
        // exclusive use until ReleaseBuffer on this thread. Copy bytes from
        // the disjoint contiguous Rust array, with no alignment requirement
        // on the destination. No fallible work while holding this buffer.
        unsafe {
            let data = self.render.GetBuffer(SAMPLES as u32)?;
            if data.is_null() {
                self.render.ReleaseBuffer(0, 0)?;
                return Err(Error::Device);
            }
            std::ptr::copy_nonoverlapping(packet.as_ptr().cast::<u8>(), data, size_of::<Packet>());
            self.render.ReleaseBuffer(SAMPLES as u32, 0)?;
        }
        Ok(())
    }

    fn start(&mut self) -> Result {
        // SAFETY: sole owner, initialized and primed on this thread.
        unsafe { self.client.Start()? };
        Ok(())
    }

    fn pending(&mut self) -> Result<u32> {
        // SAFETY: initialized shared render client, no outstanding buffer.
        Ok(unsafe { self.client.GetCurrentPadding()? })
    }

    fn stop(&mut self) -> Result {
        // SAFETY: initialized client. Stop is also valid before Start.
        unsafe { self.client.Stop()? };
        Ok(())
    }

    fn reset(&mut self) -> Result {
        // SAFETY: stop attempted and no outstanding buffer. A still running
        // or invalidated client can reject Reset and is then released.
        unsafe { self.client.Reset()? };
        Ok(())
    }
}
