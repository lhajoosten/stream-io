# Headless Media Foundation H.264 encoder

The `video-encode.exe --adapter` smoke submits six 1920 × 1080 frames from the
[synthetic pattern](../pattern/README.md) and
[shared D3D11 conversion](../conversion/README.md) to a hardware H.264
Media Foundation transform (MFT) on one selected adapter. It uses no display
or capture API. The run exercises the Media Foundation alternative in the
[Windows feasibility plan](../../../docs/research/001-windows-video-feasibility.md).
Engine attribution needs a separate trace. The intended RTX host's direct
NVENC experiment and the intended client's hardware decode remain separate gates.

The separate [sustained mode](#sustained-synthetic-mode) exercises a fixed,
paced workload without retaining a fixture. Target execution requires separate
approval. Neither a successful build nor this procedure qualifies a GPU.

The [local display experiment](LOCAL-DISPLAY.md) has a separate executable,
entry point and explicit owner decision. This synthetic executable cannot
request Desktop Duplication. The local display executable has no media
output. The [supervised display trial](SHARE-DISPLAY.md) uses a third
executable and a fresh approval for one paired laptop.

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

## Smoke and probe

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

## Live synthetic encoder pipe

The opt-in `video-encode.exe --live-synthetic <index> --preset <name>` child
produces a live synthetic trial for the authenticated LAN experiment. The
supervisor must obtain fresh authorization for this trial, launch the trusted
binary with a private synchronous byte pipe for stdout, keep stderr separate
and enforce an outer process deadline for native calls and shutdown. The
encoder has no network access of its own. It reads no input file or display
and never starts from pairing. Target execution requires separate approval.

Select exactly one of `Balanced` (8,000,000 bps), `Low Latency` (5,000,000 bps)
or `High Quality` (12,000,000 bps). These are requested average bitrates.
All three use the sustained path's synthetic pattern, progressive 1920 × 1080
at 60/1, low-latency request and four input slots. The trial starts at tick
zero even if the first input credit is late, then skips obsolete ticks until
the 15-second deadline. It carries warmup and drain pictures. The 20-second
event-loop timeout still applies. Successful completion means a nonempty,
fully matched drain and transform shutdown. Evaluate cadence and delivery
separately.

Each picture starts with this 32-byte header. All integers are unsigned
and big endian.

| Offset | Bytes | Value |
| --- | --- | --- |
| 0 | 4 | ASCII `SIO1` |
| 4 | 4 | Source tick 0–899 in strictly increasing order, gaps allowed |
| 8 | 4 | Requested bitrate in bps for the whole trial |
| 12 | 8 | Absolute host QPC microseconds just before input creation |
| 20 | 8 | Absolute host QPC microseconds upon output validation, before pipe I/O |
| 28 | 4 | Annex B access unit size in bytes, 1–1,048,576 |

The indicated payload follows immediately. The host checks PTS against
`floor(tick × 10000000 / 60)`, Main profile markers, SPS then PPS before
each IDR, an initial IDR and I/P slice type codes. These are framing checks.
The receiver must validate the stream including SPS dimensions before decode.
Host QPC values alone cannot measure one-way delay across devices.

The encoder retains a single payload for writing. It requires a pipe and
enables nonblocking writes before any adapter work. It rejects message pipes
where type attributes can be queried. A write-only pipe can lack attribute
access, so the supervisor must provide a byte pipe. The child redirects CRT
diagnostics to `NUL` and uses binary `WriteFile` on a private handle. A
disconnected reader or a record taking one second to write aborts the trial.
A stalled reader may cost source ticks. After 1–900 complete records expect
ASCII `END1`, the actual picture count as a four-byte big-endian integer,
EOF and exit 0. Reject truncation, extra bytes, failures and timeouts.
`--output` is unavailable in this mode.

## Sustained synthetic mode

[Issue #143](https://github.com/lhajoosten/stream-io/issues/143) is a host-only
experiment. The proposed protocol below must be approved **before** target
execution. It uses no desktop capture, display, file input/output or network.
It tests this MFT path separately from direct NVENC and the integrated LAN
acceptance run.

### Fixed workload and limits

- Require x64 Windows 10 version 1803 or later for the high-resolution timer.
  Use the intended RTX 4080 and the same executable, adapter and settings for
  both runs. The shared BGRX color bars, changing counter and white rectangle
  advancing 16 pixels per tick wrap at 1920 × 1080. Convert on that device to
  progressive NV12, limited range BT.709. Request H.264 Main, 60/1, low
  latency and maximum keyframe spacing of 60 pictures. The baseline requests
  8 Mb/s average. The [preset comparison](#compare-preset-requests) varies
  only that bitrate request.
- Keep the same Annex B validation as the smoke. Require SPS then PPS before
  each IDR in its sample. The first submitted picture must be an IDR. Allow
  earlier IDRs and fail on 60 consecutive non-IDR pictures. Media type and
  attribute requests can be ignored or superseded during negotiation. The
  harness checks observed markers, sizes and PTS. It cannot certify pixel
  content, effective profile, rate control or a specific encoder implementation.
- Use one QPC epoch after starting the stream. Warm up on ticks 0–299 for
  5 seconds and measure ticks 300–899 over **[5, 15) seconds**. Frame ID is
  the pattern tick. PTS is nominal, in 100 ns units, as in the smoke. Wait
  for a NeedInput credit and a free slot, submit only the latest due tick,
  and count skipped IDs without catching up. Bound saved credits at 64 and
  submitted inputs without validated output at four. Exceeding the credit
  limit fails. A full input queue delays submission and may cost ticks.
- Each submission wraps a fresh NV12 texture. Hold the application's sample
  reference until its matching output or transform shutdown. Never overwrite
  a submitted texture. Account for the in-flight and credit high-water marks
  separately from opaque driver buffering. Discard validated compressed bytes
  immediately, with an 8 MiB limit per sample. There is no `--output` option.
- Record QPC offsets after successful `ProcessInput` and after output sample
  validation. Both include host overhead. Count only measured IDs observed
  inside the measurement window, in one-second bins. Require **at least 588 of
  600** scheduled IDs at each stage (at most 2% missed). Require **no gap over
  100 ms** at either stage, including the start and end boundaries. Preserve
  every input and output line so skipped IDs and timing can be reconstructed.
  `measured_skipped` counts unsent ticks. A late submission or validated output
  outside the window also misses the corresponding cadence count.
- At the first loop iteration at or after 15 seconds, close input and issue EOS
  and drain. Record all valid pre-EOS outputs, measured pre-EOS outputs and
  drain outputs separately. Require one ordered, matching output per accepted
  input including warm-up and drain. Duplicate, reordered or unmatched outputs
  fail. Drain cannot improve measured counts. Require DrainComplete before
  20 seconds from the epoch, successful stream end and transform shutdown.
  An aborted run's summary is partial. Apply an outer timeout to cover
  startup, blocking driver calls, logging and teardown.

### Approved operator procedure

1. Record the approved configuration, source SHA, x64 compiler and SDK
   versions, executable SHA-256, Windows build, UTC start, power settings and
   driver package/version. Use `--list-adapters` and compare PCI IDs and LUID
   with the actual RTX device. Run `--probe` on that index first. Record the
   selected CLSID and activation, binding and negotiation results separately.
   `dxgi_driver_version` is the raw user-mode version queried during sustained
   execution. Use it only when `dxgi_driver_hr` reports success. Confirm driver
   inventory independently.
2. For the baseline, use a 30-second timeout and `--sustained <index>`.
   After explicit approval and the inventory check above, run this example
   with Python 3 and PowerShell, replacing index 0 as needed.

   ```powershell
   python -c "import subprocess,sys; sys.exit(subprocess.run(sys.argv[1:], timeout=30).returncode)" $encodeExe --sustained 0
   $LASTEXITCODE
   ```

   Keep stdout, stderr, exit code and timeout status. Check the per-frame
   log against the bins, total counts, maximum gaps and high-water marks.
   Require exit 0 and `status=sustained engine=unverified` for the software
   check. Preserve failed, incomplete and unsupported runs with the same
   evidence and first failing stage.
3. Separately authorize the restricted trace and controls in the
   [feasibility plan](../../../docs/research/001-windows-video-feasibility.md).
   Correlate PID, QPC epoch and frequency, adapter LUID and codec-engine
   execution throughout the measured window. Compare idle and synthetic
   conversion-only controls. Reject software fallback. Missing attribution,
   controls or target identity leaves hardware use unverified. Hardware MFT
   registration, successful initialization and GPU-backed input alone are
   insufficient evidence.
4. Confirm the process exited and resources were reclaimed. Start a fresh
   process with the same workload and repeat. Have an independent operator
   rebuild, confirm target and driver identity, and repeat both runs. Keep
   approved logs or redacted equivalents and the trace disposition for each
   attempt. Do not publish raw system-wide traces.

### Compare preset requests

After separate approval for [#199](https://github.com/lhajoosten/stream-io/issues/199),
repeat the operator procedure above for each
[client preset](../../../apps/laptop/src/preferences/README.md). Keep the
same build, adapter, driver, power settings and workload throughout.
In step 2 use the following PowerShell loop, replacing index 0 as needed.
Retain the individual logs and exit codes, including failures.

```powershell
foreach ($preset in 'Balanced', 'Low Latency', 'High Quality') {
    python -c "import subprocess,sys; sys.exit(subprocess.run(sys.argv[1:], timeout=30).returncode)" $encodeExe --sustained 0 --preset $preset
    "$preset exit=$LASTEXITCODE"
}
```

| Exact preset name | `requested_bitrate_bps` |
| --- | ---: |
| Balanced | 8,000,000 |
| Low Latency | 5,000,000 |
| High Quality | 12,000,000 |

Only `--sustained` accepts `--preset`. Omitting the option selects Balanced.
Supplying the option with a missing or unknown name exits 2 before adapter
selection. All three request the same low-latency setting. No preset saves
a video file or changes the client's preferences.

Compare successful runs using `requested_preset`, `requested_bitrate_bps`,
`measured_payload_bps`, the cadence counts and gaps. To check
`measured_payload_bytes`, sum `bytes` for validated `phase=pre_eos` outputs
with frame IDs 300–899 and `elapsed_qpc` in [5, 15) seconds using
`qpc_frequency`. This includes in-sample Annex B headers and excludes late
warm-up pictures, late pre-EOS pictures and drain. Multiply the sum by eight
and divide by the full ten seconds, rounding down to whole bits per second
even when ticks are missed. Runs aborted before EOS have no rate summary.

For [#157](https://github.com/lhajoosten/stream-io/issues/157), compare
**observed encoder turnaround** alongside those results for Balanced, Low
Latency and High Quality. Use separate rows for each run. Keep the requested
and measured bitrates, frame size (`width` × `height`), skipped ticks,
turnaround coverage and timing together. Compare only successful repeats
under the same conditions. Retain partial summaries for diagnosis.

- `turnaround_eligible` counts accepted IDs 300–899, even when
  `ProcessInput` returns late. Skipped IDs have no accepted input and remain
  in `measured_skipped`. Warm-up IDs never qualify.
- Match each input's frame ID and PTS to its validated output, including
  late pre-EOS and drain outputs. Subtract the input's `elapsed_qpc` from
  the output's `elapsed_qpc`. Both readings use the same stream epoch.
  `turnaround_count` counts valid pairs. Pending inputs or pairs with
  regressing clock readings contribute to `turnaround_missing` instead.
  Count plus missing equals eligible. A valid same-tick pair contributes zero.
- Sort the valid differences in ascending order. `turnaround_p50_qpc` and
  `turnaround_p95_qpc` use one-based nearest ranks ⌈0.50 × count⌉ and
  ⌈0.95 × count⌉. `turnaround_max_qpc` is the largest difference. All three
  fields are absent with zero valid pairs. The reporting resolution is one
  QPC tick. Convert each run's values to milliseconds by multiplying by 1000
  and dividing by its `turnaround_frequency_hz` (the run's `qpc_frequency`).

These conditional times start after successful input submission and end
after compressed sample validation. They include buffering, polling,
host scheduling and validation overhead. They exclude input preparation
and the `ProcessInput` call itself. They cannot establish GPU execution time.
The existing cadence and drain gates apply independently. A preset
recommendation requires comparable hardware results.

The MFT can supersede a request during negotiation or an output format
change. A measured compressed payload rate describes this synthetic stream
only. Network overhead, visual quality and end-to-end latency need separate
measurements.

### Portable policy tests

From the repository root, exercise preset parsing, payload rates, turnaround
coverage and percentiles, pacing, credits, saturation, ID matching, phase
boundaries, drain, timeout, cadence, IDRs and failed input using a simulated
QPC clock. The same test exercises live record bytes, absolute timestamp
conversion, slice prefixes, delayed start, short writes, disconnects and
timeouts with a mock pipe. Run the [portable checks](../../../CONTRIBUTING.md#verify-the-change)
for the full suite or use the following commands for just the encoder policy.
Neither loads Windows APIs.

```sh
video=prototypes/windows-video
build=$(mktemp -d)
g++ -std=c++17 -O2 -Wall -Wextra -Wpedantic -Werror \
  "$video/encode/test_encode_policy.cpp" "$video/pattern/pattern.cpp" \
  -o "$build/encode-policy-test"
"$build/encode-policy-test"
```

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
- In the six-frame smoke, after begin and start messages, the harness polls the async event queue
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
- The smoke uses one RGB upload texture and six distinct default NV12 output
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
