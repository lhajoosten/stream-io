# Headless Media Foundation H.264 smoke

`video-encode.exe` submits six 1920 × 1080 frames from the
[synthetic pattern](../pattern/README.md) and
[shared D3D11 conversion](../conversion/README.md) to a hardware H.264
Media Foundation transform (MFT) on one selected adapter. It uses no display
or capture API. The run exercises the Media Foundation alternative in the
[Windows feasibility plan](../../../docs/research/001-windows-video-feasibility.md).
Engine attribution needs a separate trace. The intended RTX host's direct
NVENC experiment and the intended client's hardware decode remain separate gates.

## Build

In an x64 MSVC Developer Command Prompt at the repository root, use a Windows
10 or later SDK. Record `cl /Bv`, `%WindowsSDKVersion%`, the source identity and
the executable SHA-256. Run on x64 Windows 10 version 1703 or later with Media
Foundation and the selected GPU's driver.

```bat
set "video_src=%CD%\prototypes\windows-video"
set "encode_build=%TEMP%\stream-io-video-encode"
if not exist "%encode_build%" mkdir "%encode_build%"
pushd "%encode_build%"
cl /nologo /std:c++17 /utf-8 /EHsc /O2 /MT /W4 /WX /DUNICODE /D_UNICODE /D_WIN32_WINNT=0x0A00 /Fevideo-encode.exe "%video_src%\encode\main.cpp" "%video_src%\conversion\synthetic_nv12.cpp" "%video_src%\pattern\pattern.cpp" d3d11.lib dxgi.lib dxguid.lib mfplat.lib mfuuid.lib ole32.lib
popd
```

The retained x64 MinGW GCC 13-posix compiler from T021-A01 can cross-build
the console executable. Run in Bash at the repository root.

```sh
toolchain=/tmp/stream-io-T021-A01.alzMhCz0/toolchain/usr
video_src=prototypes/windows-video
encode_build=$(mktemp -d)
"$toolchain/bin/x86_64-w64-mingw32-g++-posix" -B"$toolchain/bin/" \
  -std=c++17 -O2 -Wall -Wextra -Wpedantic -Werror -DUNICODE -D_UNICODE -D_WIN32_WINNT=0x0A00 \
  -static "$video_src/encode/main.cpp" "$video_src/conversion/synthetic_nv12.cpp" \
  "$video_src/pattern/pattern.cpp" -o "$encode_build/video-encode.exe" \
  -Wl,--no-insert-timestamp -ld3d11 -ldxgi -ldxguid -lmfplat -lmfuuid -lole32
sha256sum "$encode_build/video-encode.exe"
```

The retained MinGW headers lack the adapter-specific enumeration declarations.
The harness matches the documented ABI and obtains the `MFTEnum2` export from
the system's already loaded `mfplat.dll`. The selection fails if this export is
unavailable. [Windows SDK declarations](https://github.com/microsoft/win32metadata/blob/main/generation/WinSDK/RecompiledIdlHeaders/um/mfapi.h)

## Run

In PowerShell, set `$encodeExe` to the built artifact. Select the current
`software=0` index matching the intended PCI IDs and boot-local LUID. The
example uses index 0. Compare the adapter line on each invocation and list
again after reboot or a topology change. Record Windows build, driver version,
output and exit codes alongside the executable hash.

```powershell
$encodeExe = Join-Path $env:TEMP 'stream-io-video-encode\video-encode.exe'
Get-FileHash -Algorithm SHA256 $encodeExe
& $encodeExe --list-adapters
$LASTEXITCODE
& $encodeExe --probe 0
$LASTEXITCODE
& $encodeExe --adapter 0
$LASTEXITCODE
& $encodeExe --adapter 4294967295
$LASTEXITCODE
& $encodeExe --adapter 0 --output (Join-Path $env:TEMP 'synthetic-encode.h264')
$LASTEXITCODE
```

`--probe` enumerates hardware candidates, activates the first reported match,
and checks D3D11 binding and media type acceptance. It stops before streaming.
`--adapter` runs the whole smoke. `--output` optionally saves the checked
Annex B bytes after drain and transform shutdown. Supply a new local file path
in the Windows ANSI code page. Existing files are preserved. The executable
reports sample offsets and lengths so the bytes can be checked separately.
Exit 0 completes the requested mode, 1 reports an operational failure,
2 indicates invalid arguments, 3 indicates unsupported selection or capability,
and 4 reports a validation mismatch. Selecting a listed software index or an
absent index fails before the transform is opened. Re-run the encode command
in a fresh process to check repeated initialization and teardown.

## Adapter and async contract

- `MFTEnum2` uses the video encoder category, the hardware flag alone,
  the selected DXGI `LUID` as an attribute blob, and NV12/video and H.264/video
  type filters. Each activation's CLSID is logged. The path requires hardware
  registration, async and D3D11-aware attributes. It unlocks the async MFT,
  enables multithread protection on the verified adapter's D3D11 context,
  and binds that device through the DXGI device manager before setting types.
  [MFT enumeration](https://learn.microsoft.com/en-us/windows/win32/api/mfapi/nf-mfapi-mftenum2) ·
  [Adapter LUID](https://learn.microsoft.com/en-us/windows/win32/medfound/mft-enum-adapter-luid) ·
  [Hardware MFT attributes](https://learn.microsoft.com/en-us/windows/win32/medfound/hardware-mfts) ·
  [DXGI device manager](https://learn.microsoft.com/en-us/windows/win32/api/mfapi/nf-mfapi-mfcreatedxgidevicemanager)
- The probe sets progressive H.264 Main output at 1920 × 1080, nominal 60/1
  and a requested average bitrate of 8 Mb/s, then sets matching NV12 input
  with limited range and BT.709 color attributes. The Intel driver observed
  during this smoke reported an initial output type change on its first output
  event. The harness accepts at most one such change before frame 0, and only
  for a returned H.264 Main type with the same size, rate and interlace mode.
  It waits for the next output event after applying the type. The requested
  bitrate is a negotiation input. Rate control, color signaling and effective
  level depend on the driver and require bitstream-level checks.
  [H.264 type requirements](https://learn.microsoft.com/en-us/windows/win32/medfound/h-264-video-encoder) ·
  [Output change contract](https://learn.microsoft.com/en-us/windows/win32/api/mftransform/nf-mftransform-imftransform-processoutput)
- After begin and start messages, the harness polls the async event queue
  without blocking. It calls `ProcessInput` on each usable
  `METransformNeedInput` for the expected stream and `ProcessOutput` on each
  `METransformHaveOutput`. End-of-stream and drain follow the sixth input.
  The harness continues consuming events until `METransformDrainComplete`,
  then sends end-streaming and shuts down the activated object. A ten-second
  event-loop deadline bounds the wait. Apply an outer process timeout in
  unattended tests to cover native API calls outside that wait.
  [Async MFT protocol](https://learn.microsoft.com/en-us/windows/win32/medfound/asynchronous-mfts) ·
  [Nonblocking event retrieval](https://learn.microsoft.com/en-us/windows/win32/api/mfobjects/nf-mfobjects-imfmediaeventgenerator-getevent) ·
  [Activation teardown](https://learn.microsoft.com/en-us/windows/win32/api/mfobjects/nf-mfobjects-imfactivate-shutdownobject)
- The input uses one RGB upload texture and six distinct default NV12 output
  textures. Each input sample wraps an NV12 subresource using
  `MFCreateDXGISurfaceBuffer` and is retained through MFT shutdown. The
  application performs no NV12 readback or software encoder selection.
  It checks each output PTS against the corresponding submitted frame ID,
  using `floor(ID × 10000000 / 60)` and duration equal to the difference
  between adjacent timestamps. These are nominal timestamps. Each sample
  must carry an Annex B picture marker, with SPS followed by PPS before
  any IDR and an IDR for frame 0. Total retained output is limited to 8 MiB.
  This smoke checks sample sequence, framing and selected NAL markers.
  H.264 payload decode, pixel verification and timing measurements require
  separate experiments. [DXGI surface buffers](https://learn.microsoft.com/en-us/windows/win32/api/mfapi/nf-mfapi-mfcreatedxgisurfacebuffer) ·
  [H.264 sample framing](https://learn.microsoft.com/en-us/windows/win32/medfound/video-subtype-guids#encoded-video-types)
