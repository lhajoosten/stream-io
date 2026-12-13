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

Run the local check from the repository root in an x64 Developer Command
Prompt initialized with MSVC 14.44 and SDK 10.0.26100.0. Use Rust 1.100.1
and a fresh output directory.

```bat
cargo +1.100.1 run --locked --manifest-path prototypes/windows-video/decode/Cargo.toml --bin stream-io-inbox-h264-check -- "%TEMP%\stream-io inbox h264"
```

The checker builds the probe, records `imports.txt`, and rejects direct
D3D and DXGI imports. It gives the probe 15 seconds and requires the exact
success receipt with empty stderr. Missing synchronous inbox classes report
`UNAVAILABLE` and return a nonzero exit code. The check uses only installed
codecs.

This is local software codec feasibility. It does not use a physical desktop,
a GPU, any existing fixture pins, UI, streaming, presentation, or owner data;
it does not establish protocol order, frame timing, hardware readiness, or
latency.
