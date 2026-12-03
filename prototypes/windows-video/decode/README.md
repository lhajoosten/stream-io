# Headless synthetic H.264 decode

`video-decode` replays exactly the six samples in the T043 synthetic fixture. It checks the SHA-256 of both the index and compressed stream before starting Media Foundation. The binary consumes the index bytes followed immediately by the stream bytes on standard input, with EOF immediately after the stream. It accepts a pipe or redirected file. T043's [encoder](../encode/README.md) generated the fixture from the same application's color bars and changing counter. Use its original `native-a.csv` and `native-a.h264` or regenerate both and compare their hashes.

| Input | Bytes | SHA-256 |
| --- | ---: | --- |
| `native-a.csv` | 413 | `ea7f0d9f9b29b91513cb598a28c99d4c5d9e1fb3153b974b1ad3696507071fb7` |
| `native-a.h264` | 5,370 | `5d648b6075b94f19717057837872aec4463b6956118fb851603d80ca50d11122` |

## Build and run

From the repository root in Bash, set `toolchain` to the retained MinGW GCC 13-posix toolchain's `usr` directory and set `build` and `fixture` to the output and fixture directories. The build targets x64 Windows and uses Windows system DLLs.

```bash
src=prototypes/windows-video
"$toolchain/bin/x86_64-w64-mingw32-g++-posix" -B"$toolchain/bin/" \
  -std=c++17 -O2 -Wall -Wextra -Wpedantic -Werror -DUNICODE -D_UNICODE -D_WIN32_WINNT=0x0A00 \
  -static "$src/decode/main.cpp" "$src/conversion/synthetic_nv12.cpp" \
  "$src/pattern/pattern.cpp" "$src/fixture_index.cpp" \
  -o "$build/video-decode.exe" -Wl,--no-insert-timestamp \
  -ld3d11 -ldxgi -ldxguid -lmfplat -lmfuuid -lwmcodecdspuuid -lole32 -lbcrypt
```

With local WSL Windows interop available, list the current adapters and select the intended hardware index for each run. The example uses index 0. Keep standard input binary and close it after the fixture. The timeout bounds the caller's wait.

```bash
"$build/video-decode.exe" --list-adapters
timeout 15s "$build/video-decode.exe" --probe 0
set -o pipefail
cat "$fixture/native-a.csv" "$fixture/native-a.h264" | timeout 15s "$build/video-decode.exe" --adapter 0
```

`--probe` checks the D3D11 decoder capability and negotiates the initial types. A successful decode concludes with `status=decoded frames=6`. Exit 2 identifies invalid CLI or standard input setup, 3 unsupported selection or decoder path, 4 a fixture or output mismatch, and 1 other errors. Adapter indices and LUIDs are local to the current Windows session.

## Decode and validation

The local Intel Arc B390 reported no adapter-scoped registered H.264 decoder MFT. The harness directly activates the Microsoft inbox H.264 MFT, requires synchronous D3D11-aware operation, and binds the DXGI manager to the D3D11 device created on the selected hardware adapter. It checks for a clear H.264 VLD/NOFGT NV12 configuration at the fixture's coded dimensions. It requires transform-allocated output and keeps the selected manager bound through negotiation, decode and teardown. It never uses the documented software retry with a null manager. [H.264 Video Decoder](https://learn.microsoft.com/en-us/windows/win32/medfound/h-264-video-decoder) [D3D11 decoder negotiation and allocation](https://learn.microsoft.com/en-us/windows/win32/medfound/supporting-direct3d-11-video-decoding-in-media-foundation)

The pinned index supplies one sample per access unit at the original 100 ns PTS. The harness permits one early output format change, with the original stream IDs and matching NV12 dimensions and aperture. The fixture has 1920 × 1088 coded dimensions and a 1920 × 1080 visible area. The loop drains until the transform needs more input, and requires one output per submitted PTS. [ProcessOutput and format changes](https://learn.microsoft.com/en-us/windows/win32/api/mftransform/nf-mftransform-imftransform-processoutput)

Every returned sample must expose a valid NV12 subresource of a texture with `D3D11_BIND_DECODER` and the selected D3D11 device's COM identity. Each check holds the sample through a single-slice staging readback. UV offsets use the allocated height and mapped row pitch. It compares all three code values at eight interior BT.709 limited-range color bar points and luma at seven interior points in the final digit. The frame-specific digit distinguishes each tick. The check allows an absolute error of up to 12 in each 8-bit code to accommodate lossy compression at these interior points. [DXGI buffer index](https://learn.microsoft.com/en-us/windows/win32/api/mfobjects/nf-mfobjects-imfdxgibuffer-getsubresourceindex) [D3D11 decoder bind flag](https://learn.microsoft.com/en-us/windows/win32/api/d3d11/ne-d3d11-d3d11_bind_flag)

The run bounds submissions to six samples, holds one application output and staging texture at a time, and checks a ten-second decode and readback deadline between native calls. Started streams attempt flush and end-streaming on error. The manager and D3D11 device survive the MFT's release. Dedicated video-engine attribution, intended-client compatibility, and display presentation require separate measurements.

## Opt-in pre-EOS 60-picture experiment

`--adapter <index>` still accepts only the old pinned six-picture input and
does not require output before drain. `--pre-eos60 <index>` is a separate
experiment using the [offline generator](../fixture-gen/README.md). Generate
and verify the known synthetic pair privately. The experiment only accepts
these exact independently verified bytes:

| Input | Bytes | SHA-256 |
| --- | ---: | --- |
| `synthetic-60.csv` | 1,926 | `d3438b28895849976e046f82c4798d1d40931562b10a3bc22637061299d40419` |
| `synthetic-60.h264` | 21,243 | `b554078b735527a66890672ec2c45586e2554646051d1698ccd8945099d7864a` |

If regenerated bytes differ, stop. Do not repin the executable to bypass
the difference. On a separately approved Windows target with local WSL
interop, select the verified adapter index and use binary stdin:

```bash
set -o pipefail
cat "$fixture/synthetic-60.csv" "$fixture/synthetic-60.h264" |
  timeout 15s "$build/video-decode.exe" --pre-eos60 "$adapter_index"
```

The mode checks exact lengths, EOF, both hashes and canonical v1 metadata
in memory before selecting a device. The trusted bitstream has one initial
IDR followed by 59 P pictures, with no B pictures or reordering. Its input
timestamps are synthetic, not capture or latency measurements.

Success requires `first_verified_pre_eos` with expected PTS and a verified
NV12 surface before `begin_eos_drain`, plus `stream=drained` with all 60
unique expected timestamps and `status=decoded_pre_eos frames=60`. The
first output marker reports how many inputs had been submitted; 60 still
means pre-EOS, not output before the last submission. A complete drain with
zero early verified output fails with `stage=no-verified-output-before-eos`.
Missing or duplicate output fails separately. Record the ordered transcript,
binary and fixture hashes, device/driver and OS build. Do not claim pre-stdin
EOF, actual hardware engine use, GPU presentation, or real-time streaming
from this experiment alone. Hosted checks compile both modes and reject
malformed new-mode input; they never run a successful decode.

### Headless decoded frame handoff

The opt-in `video-decode --reference-bgra60 <index>` mode accepts exactly the same hash-pinned synthetic CSV and H.264 stdin as `--pre-eos60`. After the normal decoded-surface and pixel checks, it converts the validated mapped NV12 array slice to owned CPU BGRA, checks exact fixture frame ID and PTS in order, and reports only `reference_bgra_frames=60` on complete replay. No frame bytes are written or displayed. It keeps at most one BGRA frame and does not retain decoder pointers; the originating sample and mapping remain held synchronously until the copy completes or fails. Other modes do not allocate or convert BGRA.

Hosted Windows builds the decoder and exercises CPU-only stride, crop and identity vectors plus malformed input rejection before device selection. It does not run the valid native decode path. This is a fixed 1080p correctness reference, not a 1440p, performance, hardware, or presentation result.

### Optional final-frame preview

On an approved Windows target only, add `--show-final-ms 1000` to the native `run_target.py` adapter/fixture command. This is a separate opt-in from the decode-only modes. It checks the complete pinned input and sends it via a temporary disk file to the decoder with a 20-second direct-child watchdog. The decoder accepts only disk stdin for this preview; invalid input, invalid duration, or expired preparation checks fail before opening a window. The single window receives only the owned final BGRA frame after all 60 frame identities and pixels validate, replay finishes, and the decoder and DXGI owners are released.

The requested 100–5000 ms duration limits the window loop. Direct Win32 calls are synchronous and can overrun local time checks, so use the operator helper when a child watchdog is needed. The watchdog does not time the helper's own input-file reads. This is a fixed synthetic final-frame correctness reference, not continuous playback or timing evidence. Hosted CI only compiles and verifies invalid inputs and CPU-only contracts; it never opens the preview or runs successful native decode.
