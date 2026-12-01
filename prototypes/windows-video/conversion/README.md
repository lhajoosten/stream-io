# Headless D3D11 synthetic conversion

`video-conversion.exe` uses the portable [synthetic pattern](../pattern/README.md)
to exercise the conversion stage from the
[Windows video feasibility plan](../../../docs/research/001-windows-video-feasibility.md).
It generates two top-down BGRX32 frames at nominal ticks 0 and 80, uploads them
unchanged as `DXGI_FORMAT_B8G8R8X8_UNORM`, and uses D3D11 video processing on one
explicitly selected hardware adapter to produce an owned 1920 × 1080 NV12 texture.
The probe runs without a window or display capture.

## Build

In an x64 MSVC Developer Command Prompt at the repository root, use a Windows
10 or later SDK. Record `cl /Bv`, `%WindowsSDKVersion%`, the source identity and
the executable SHA-256. Run the executable on Windows 10 or later with a D3D11
video driver for the selected GPU.

```bat
set "conversion_src=%CD%\prototypes\windows-video\conversion"
set "pattern_src=%CD%\prototypes\windows-video\pattern"
set "conversion_build=%TEMP%\stream-io-video-conversion"
if not exist "%conversion_build%" mkdir "%conversion_build%"
pushd "%conversion_build%"
cl /nologo /std:c++17 /utf-8 /EHsc /O2 /MT /W4 /WX /DUNICODE /D_UNICODE /D_WIN32_WINNT=0x0A00 /Fevideo-conversion.exe "%conversion_src%\main.cpp" "%conversion_src%\synthetic_nv12.cpp" "%pattern_src%\pattern.cpp" d3d11.lib dxgi.lib dxguid.lib
popd
```

For the retained x64 MinGW GCC 13-posix cross-compiler from T021-A01, run these
commands in Bash at the repository root. Override the toolchain path if the same
compiler is staged elsewhere.

```sh
conversion_toolchain=/tmp/stream-io-T021-A01.alzMhCz0/toolchain/usr
conversion_src=prototypes/windows-video/conversion
pattern_src=prototypes/windows-video/pattern
conversion_build=$(mktemp -d)
"$conversion_toolchain/bin/x86_64-w64-mingw32-g++-posix" -B"$conversion_toolchain/bin/" \
  -std=c++17 -O2 -Wall -Wextra -Wpedantic -Werror -DUNICODE -D_UNICODE -D_WIN32_WINNT=0x0A00 \
  -static "$conversion_src/main.cpp" "$conversion_src/synthetic_nv12.cpp" "$pattern_src/pattern.cpp" \
  -o "$conversion_build/video-conversion.exe" -Wl,--no-insert-timestamp -ld3d11 -ldxgi -ldxguid
sha256sum "$conversion_build/video-conversion.exe"
```

Run the portable probe checks from the repository root with a C++17 compiler.

```sh
conversion_src=prototypes/windows-video/conversion
pattern_src=prototypes/windows-video/pattern
conversion_build=$(mktemp -d)
c++ -std=c++17 -O2 -Wall -Wextra -Wpedantic -Werror \
  "$conversion_src/probe_test.cpp" "$pattern_src/pattern.cpp" -o "$conversion_build/probe-test"
"$conversion_build/probe-test"
```

## Run

In PowerShell, set `$conversionExe` to the artifact from either build.
Use `--list-adapters` to identify a current `software=0` index by its PCI IDs and
boot-local LUID. The `0` below is an example. Use the index for the intended
device from the listing, and confirm the same IDs and LUID on each run.
Re-enumerate after a reboot or device topology change. Record Windows build,
GPU and driver version alongside the output, executable hash and exit codes.

```powershell
$conversionExe = Join-Path $env:TEMP 'stream-io-video-conversion\video-conversion.exe'
Get-FileHash -Algorithm SHA256 $conversionExe
& $conversionExe --list-adapters
$LASTEXITCODE
& $conversionExe --adapter 0
$LASTEXITCODE
& $conversionExe --adapter 4294967295
$LASTEXITCODE
& $conversionExe --adapter
$LASTEXITCODE
& $conversionExe --adapter 0
$LASTEXITCODE
```

For a supported device, the expected exit sequence is 0, 0, 3, 2, 0. When the
listing includes a software adapter, selecting its index should return 3 at
`software-adapter`. Exit 0 on a conversion run means both blits and all 18
Y/U/V triplets passed. Exit 1 reports an API, device-removal, readback timeout or
other operational failure. Exit 2 reports incorrect usage. Exit 3 reports
an unavailable adapter or unsupported capability. Exit 4 reports a sampled
pixel mismatch. Diagnostics include the stage, available HRESULT and device
removal reason when the device reports one.

## Conversion and validation

The probe creates a device with video support on the selected adapter and checks
its LUID. The progressive 1920 × 1080 video processor is configured with matching
source and output rectangles, a nominal rate of 60 Hz and automatic processing
disabled. It requires the separate D3D11 input/output format flags and the
exact format and color-space pair from the driver. Input color is
`RGB_FULL_G22_NONE_P709` and output color is `YCBCR_STUDIO_G22_LEFT_P709`.
Missing capabilities end the attempt. The selected path uses no software
adapter or CPU color conversion. [D3D11 input/output format query](https://learn.microsoft.com/en-us/windows/win32/api/d3d11/nf-d3d11-id3d11videoprocessorenumerator-checkvideoprocessorformat) · [D3D11 format and color-space pair query](https://learn.microsoft.com/en-us/windows/win32/api/d3d11_1/nf-d3d11_1-id3d11videoprocessorenumerator1-checkvideoprocessorformatconversion) · [DXGI color spaces](https://learn.microsoft.com/en-us/windows/win32/api/dxgicommon/ne-dxgicommon-dxgi_color_space_type)

Each `VideoProcessorBlt` writes to the same application-owned, single-sample
NV12 `D3D11_USAGE_DEFAULT` texture with render-target and video-encoder bind
flags and zero CPU access. The probe copies it to one staging texture after
each blit. A nonblocking map polls for at most two seconds per readback. The
staging map and COM objects release on exit, including if validation throws.
The probe has one input texture, one output texture, one staging texture and
one reusable CPU pattern buffer. [D3D11 output view requirements](https://learn.microsoft.com/en-us/windows/win32/api/d3d11/nf-d3d11-id3d11videodevice-createvideoprocessoroutputview) · [D3D11 nonblocking map](https://learn.microsoft.com/en-us/windows/win32/api/d3d11/ne-d3d11-d3d11_map_flag)

Validation reads Y and interleaved U/V from the mapped row pitch. It compares
eight bar interiors and a point that changes from red to white as the
rectangle passes. Expected values are rounded limited-range BT.709 codes for
the generated RGB colors. Each channel permits a deviation of two code
values for driver rounding. The observations cover the sampled interiors and
the update between those two frames. Chroma siting at edges, sustained
throughput, encoder registration, hardware encoding and decoding are separate
experiments. [DXGI NV12 memory layout](https://learn.microsoft.com/en-us/windows/win32/api/dxgiformat/ne-dxgiformat-dxgi_format) · [Microsoft BT.709 sample formulas](https://learn.microsoft.com/en-us/windows/win32/medfound/recommended-8-bit-yuv-formats-for-video-rendering)
