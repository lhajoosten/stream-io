# Synthetic Windows client presenter

This is a CPU reference, not the production client or its decoder. It consumes
one presenter-owned synthetic NV12 picture in the [decoder's packed
geometry](../decode/README.md): 1920×1088 coded, with a top-left 1920×1080
visible crop. Real decoder textures may be array slices or have padded row
pitch; this program does not map or read them. It checks every input byte
against the synthetic fixture before conversion or opening a window. No capture,
encoding, GPU decode, sockets, or file writes are part of the executable.

The CPU converter uses fixed-point limited-range BT.709 to full-range RGB,
clips to eight bits, and replicates each interleaved U/V pair across one
2×2 luma region (nearest-neighbor reference, not production quality). It uses
the coded height to find the start of UV and excludes all eight coded padding
rows from the output. A [top-down 32-bit DIB](https://learn.microsoft.com/en-us/windows/win32/gdi/device-independent-bitmaps)
presents the BGRA result in an application-owned 960×540 client window;
GDI ignores the fourth byte for BI_RGB. See
[Microsoft's NV12 and color-range reference](https://learn.microsoft.com/en-us/windows/win32/medfound/recommended-8-bit-yuv-formats-for-video-rendering).

## Build and check

From an x64 MSVC 14.44 / Windows SDK 10.0.26100.0 command prompt at the repo root,
with Rust 1.100.1 installed:

```bat
cl /nologo /std:c++17 /EHsc /O2 /MT /W4 /WX /DUNICODE /D_UNICODE /D_WIN32_WINNT=0x0A00 /Fevideo-present.exe prototypes\windows-video\present\main.cpp /link /MACHINE:X64 user32.lib gdi32.lib
cargo +1.100.1 run --locked --manifest-path prototypes/windows-video/present/Cargo.toml --target-dir "%TEMP%\stream-io-present-fixture-build" -- "%TEMP%\stream-io-owned-picture.nv12"
video-present.exe --check-fixture "%TEMP%\stream-io-owned-picture.nv12"
```

The generator requires a new filename.
The fixture is 3,133,440 bytes; the BGRA result is 8,294,400 bytes. Do not retain
the fixture or build outputs in the repository.

## Optional approved Windows preview

On an approved interactive Windows laptop, with the same exact fixture:

```bat
video-present.exe --show-fixture "%TEMP%\stream-io-owned-picture.nv12" 1500
```

Choose 100–5000 milliseconds. Escape or the close button can stop earlier.
The deadline bounds message-loop waiting, not the duration of synchronous
OS calls. Exit 2 means invalid CLI; exit 3 means the file is absent, invalid,
or not the exact synthetic fixture; exit 4 means there was no successful
owned-window software blit. A success is only a [GDI blit](https://learn.microsoft.com/en-us/windows/win32/api/wingdi/nf-wingdi-stretchdibits),
not visible scanout, DXGI flip/frame statistics, real-time cadence, native GPU
decode, the intended hardware, or LAN latency.

Hosted CI builds the executable and runs the pure color/layout tests and
headless CLI cases. It never issues a valid visible-mode invocation or opens
a window. This establishes a color/crop and software-window baseline; the
[separate Windows feasibility plan](../../../docs/research/001-windows-video-feasibility.md)
still requires native decode-to-presentation, video-engine attribution, and
the real laptop/desktop run.

The shared owned-window helper is also used by the decoder’s separately enabled synthetic final-frame preview. Its window receives only completed owned CPU pixels; neither entry point opens a window during hosted CI.
