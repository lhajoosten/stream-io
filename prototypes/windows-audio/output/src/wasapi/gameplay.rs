use super::{Error, Result, Stream, apartment, enumerate_render, loopback::Loopback};
use crate::game::{Audio, Devices, Mark};
use windows::Win32::Media::Audio::IMMDevice;
use windows_sys::Win32::System::Performance::{QueryPerformanceCounter, QueryPerformanceFrequency};

pub fn run_audio(audio: &Audio) -> Result<Vec<Mark>> {
    // All COM references, including the snapshot offered to the control
    // window by label only, are created and released on this worker.
    apartment(|| Ok(audio.run(Endpoints)))
}

struct Endpoints;

impl Devices for Endpoints {
    type Device = IMMDevice;
    type Source = Loopback;
    type Sink = Stream;

    fn enumerate(&self) -> Result<Vec<(String, IMMDevice)>> {
        enumerate_render()
    }

    fn capture(&self, device: &IMMDevice) -> Result<Loopback> {
        Loopback::open(device)
    }

    fn render(&self, device: &IMMDevice) -> Result<Stream> {
        Stream::open(device)
    }

    fn clock_us(&self) -> Result<u64> {
        let (mut counter, mut hz) = (0, 0);
        // SAFETY: two distinct live i64 output slots. Synchronous kernel32
        // writes with no pointer retention. Use the decoder's QPC origin.
        if unsafe {
            QueryPerformanceFrequency(&mut hz) == 0 || QueryPerformanceCounter(&mut counter) == 0
        } || hz <= 0
            || counter < 0
        {
            return Err(Error::Timing);
        }
        (counter as u128 * 1_000_000 / hz as u128)
            .try_into()
            .map_err(|_| Error::Timing)
    }
}
