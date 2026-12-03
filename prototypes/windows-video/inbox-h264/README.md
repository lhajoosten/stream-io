# Inbox H.264 software feasibility

`pattern-mf-software-four` generates four 320 × 192 progressive PatternFrame
draws at ticks 0, 1, 7 and 8. The 30 FPS input has neutral chroma and fixed
luma values from the original pattern. Each frame has a distinct 100 ns
presentation timestamp. The probe takes no arguments or input files and does
not save its compressed bytes or decoded frames.

It requires Microsoft's exact inbox H.264 encoder and decoder classes in the
Media Foundation synchronous-software enumeration. It accepts no hardware
activation URL or asynchronous transform and uses no Direct3D/DXGI device or
manager. Each input is a fresh system-memory sample. Output is copied only
from memory buffers that do not expose a DXGI surface; CPU 2D buffers are
normalized using the documented contiguous copy. Four ordered timestamps
must survive encoding and decoding, and each decoded counter must match
seven intended black/white interior luma values.

See Microsoft's [synchronous MFT registration](https://learn.microsoft.com/en-us/windows/win32/api/mfapi/ne-mfapi-_mft_enum_flag),
[inbox encoder](https://learn.microsoft.com/en-us/windows/win32/medfound/h-264-video-encoder),
[inbox decoder](https://learn.microsoft.com/en-us/windows/win32/medfound/h-264-video-decoder),
and [manager-based hardware decode contract](https://learn.microsoft.com/en-us/windows/win32/medfound/supporting-direct3d-11-video-decoding-in-media-foundation).
The DirectShow DXVA CodecAPI property is not used as evidence in Media Foundation.

Hosted Windows builds with x64 MSVC 14.44 and SDK 10.0.26100.0, checks
direct imports for D3D/DXGI, bounds the owned child to 15 seconds, and accepts
only the exact success receipt. Missing synchronous inbox classes report
`UNAVAILABLE` (nonzero), not a green run. Negotiation, content, and timeout
failures remain failures. No codec is installed or downloaded.

This is local software codec feasibility. It does not use a physical desktop,
a GPU, any existing fixture pins, UI, streaming, presentation, or owner data;
it does not establish protocol order, frame timing, hardware readiness, or
latency.
