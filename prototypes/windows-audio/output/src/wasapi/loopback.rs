//! Selected eRender device only. Same apartment throughout. No default
//! device, microphone enumeration, recording or system configuration.
use super::{Console, Error, Result, stereo_pcm};
use crate::paired::{Capture, MAX_PACKET, downmix};
use std::time::{Duration, Instant};
use stream_io_native_session::audio_trial::{CONTENT, Mono};
use windows::Win32::Media::Audio::*;
use windows::Win32::System::Com::CLSCTX_ALL;

pub(super) struct Loopback {
    input: IAudioCaptureClient,
    client: IAudioClient,
    buffer: Capture,
    blocks: usize,
    running: bool,
}

impl Loopback {
    pub(super) fn open(device: &IMMDevice) -> Result<Self> {
        let format = stereo_pcm();
        // SAFETY: selected active render endpoint from this thread's snapshot.
        // No activation parameters. The 48 kHz stereo i16 descriptor stays
        // live for Initialize. Request shared loopback, 50 ms, no persistence.
        let (client, input) = unsafe {
            if device.GetState()? != DEVICE_STATE_ACTIVE {
                return Err(Error::OutputLost);
            }
            let client: IAudioClient = device.Activate(CLSCTX_ALL, None)?;
            client
                .Initialize(
                    AUDCLNT_SHAREMODE_SHARED,
                    AUDCLNT_STREAMFLAGS_LOOPBACK
                        | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM
                        | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY
                        | AUDCLNT_STREAMFLAGS_NOPERSIST,
                    500_000,
                    0,
                    &format,
                    None,
                )
                .map_err(|_| Error::Capture)?;
            let input = client.GetService()?;
            (client, input)
        };
        Ok(Self {
            input,
            client,
            buffer: Capture::default(),
            blocks: 0,
            running: false,
        })
    }

    pub(super) fn block(&mut self) -> Result<Mono> {
        if self.blocks == 0 {
            // SAFETY: initialized but not yet started, exclusive caller.
            unsafe { self.client.Start()? };
            self.running = true;
        }
        let deadline = Instant::now() + Duration::from_millis(40);
        let mut first = self.blocks == 0;
        let pcm = self.buffer.block(|packet| {
            let result = read(&self.input, packet, deadline, first);
            first = false;
            result
        })?;
        self.blocks += 1;
        if self.blocks == CONTENT.len() {
            self.close()?;
        }
        Ok(pcm)
    }

    fn close(&mut self) -> Result {
        if self.running {
            self.running = false;
            // SAFETY: one started stream, no outstanding packet. Attempt both
            // operations on this thread, even after input loss.
            unsafe { self.client.Stop().and(self.client.Reset())? };
        }
        Ok(())
    }
}

impl Drop for Loopback {
    fn drop(&mut self) {
        let _ = self.close();
    }
}

fn read(
    input: &IAudioCaptureClient,
    packet: &mut Vec<i16>,
    deadline: Instant,
    first: bool,
) -> Result {
    loop {
        super::LocalConsole.check_cancelled()?;
        if Instant::now() >= deadline {
            return Err(Error::Capture);
        }
        // SAFETY: same thread and no outstanding GetBuffer.
        if unsafe { input.GetNextPacketSize()? } != 0 {
            break;
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    fetch(input, packet, first, None)
}

fn fetch(
    input: &IAudioCaptureClient,
    packet: &mut Vec<i16>,
    first: bool,
    qpc: Option<&mut u64>,
) -> Result {
    packet.reserve(MAX_PACKET);
    let mut data = std::ptr::null_mut();
    let mut count = 0;
    let mut flags = 0;
    // SAFETY: all out-pointers, including optional QPC, live for this call.
    // AUDCLNT_S_BUFFER_EMPTY returns count zero without granting a buffer.
    unsafe {
        input.GetBuffer(
            &mut data,
            &mut count,
            &mut flags,
            None,
            qpc.map(std::ptr::from_mut),
        )?
    };
    if count == 0 {
        return Err(Error::Capture);
    }
    let frames = count as usize;
    // Some devices signal a discontinuity at startup, before there is
    // any prior sample. A discontinuity after that first packet is fatal.
    if first {
        flags &= !(AUDCLNT_BUFFERFLAGS_DATA_DISCONTINUITY.0 as u32);
    }
    let silent = flags == AUDCLNT_BUFFERFLAGS_SILENT.0 as u32;
    let valid = frames <= MAX_PACKET && (silent || (flags == 0 && !data.is_null()));
    if valid {
        if silent {
            packet.resize(frames, 0);
        } else {
            // SAFETY: shared format fixes four initialized bytes per non-silent
            // stereo frame. The count is bounded. The immutable byte view does
            // not escape ReleaseBuffer. No alignment assumption or allocation.
            let bytes = unsafe { std::slice::from_raw_parts(data, frames * 4) };
            for frame in bytes.as_chunks::<4>().0 {
                packet.push(downmix(
                    i16::from_le_bytes([frame[0], frame[1]]),
                    i16::from_le_bytes([frame[2], frame[3]]),
                ));
            }
        }
    }
    // SAFETY: release this entire acquired packet exactly once on this thread,
    // including packets rejected for discontinuity or unsupported flags.
    unsafe { input.ReleaseBuffer(count)? };
    if !valid {
        return Err(Error::Capture);
    }
    Ok(())
}

// The gameplay worker polls one packet at a time without the paired
// fixture's duration and blocking wait. The same Drop guard owns cleanup.
impl crate::game::Capture for Loopback {
    fn start(&mut self) -> Result {
        // SAFETY: initialized, not started. Sole owner on this apartment.
        unsafe { self.client.Start()? };
        self.running = true;
        Ok(())
    }

    fn packet(&mut self, pcm: &mut Vec<i16>) -> Result<Option<u64>> {
        // SAFETY: started client on this thread with no outstanding packet.
        if unsafe { self.input.GetNextPacketSize()? } == 0 {
            return Ok(None);
        }
        let mut stamp = 0;
        fetch(&self.input, pcm, self.blocks == 0, Some(&mut stamp))?;
        self.blocks += 1;
        // IAudioCaptureClient::GetBuffer converts QPC to 100 ns units.
        // fetch rejects timestamp errors and midstream discontinuities.
        Ok(Some(stamp / 10))
    }

    fn close(&mut self) -> Result {
        Loopback::close(self)
    }
}
