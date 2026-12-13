# Synthetic H.264 decode and opt-in native presentation

`video-decode --adapter <index>` replays exactly the six samples in the T043 synthetic fixture. It checks the SHA-256 of both the index and compressed stream before starting Media Foundation. The binary consumes the index bytes followed immediately by the stream bytes on standard input, with EOF immediately after the stream. It accepts a pipe or redirected file. T043's [encoder](../encode/README.md) generated the fixture from the same application's color bars and changing counter. Use its original `native-a.csv` and `native-a.h264` or regenerate both and compare their hashes.

| Input | Bytes | SHA-256 |
| --- | ---: | --- |
| `native-a.csv` | 413 | `ea7f0d9f9b29b91513cb598a28c99d4c5d9e1fb3153b974b1ad3696507071fb7` |
| `native-a.h264` | 5,370 | `5d648b6075b94f19717057837872aec4463b6956118fb851603d80ca50d11122` |

## Pinned Windows builds

Use Rust 1.100.1 in an x64 Developer Command Prompt initialized with
`vcvarsall.bat x64 10.0.26100.0 -vcvars_ver=14.44`. From the repository
root, build the default executable into a new directory.

```bat
set "STREAM_IO_SYNTHETIC_KIT="
cargo +1.100.1 run --locked --manifest-path prototypes/windows-video/decode/Cargo.toml --bin stream-io-decoder-build -- "%TEMP%\stream-io decoder"
```

The builder writes `video-decode.exe` and `headers.txt` under that directory.
It requires the pinned host and target toolchain, uses fixed compiler and
linker arguments, and clears inherited `CL`, `_CL_`, `LINK` and `_LINK_`.
For the profile and private-kit builds below, use the same Cargo command
with a new output directory and the requested profile or kit setting.

### Local profile guards

In the same command prompt, build all six variants into distinct folders.
Choose a fresh value for `out` before each run.

```bat
set "manifest=prototypes/windows-video/decode/Cargo.toml"
set "out=%TEMP%\stream-io profiles"
set "STREAM_IO_SYNTHETIC_KIT="
cargo +1.100.1 run --locked --manifest-path "%manifest%" --bin stream-io-decoder-build -- "%out%\decode" || exit /b 1
for %P in (decode-1440 decode-1440-120 decode-1600-120 decode-1800-120) do cargo +1.100.1 run --locked --manifest-path "%manifest%" --bin stream-io-decoder-build -- "%out%\%P" %P || exit /b 1
set "STREAM_IO_SYNTHETIC_KIT=1"
cargo +1.100.1 run --locked --manifest-path "%manifest%" --bin stream-io-decoder-build -- "%out%\kit" || exit /b 1
set "STREAM_IO_SYNTHETIC_KIT="
cargo +1.100.1 run --locked --manifest-path "%manifest%" --bin stream-io-decoder-checks -- profiles "%out%"
```

The profile checks use malformed input to exercise early rejection and
profile-specific command availability. The
[inbox software probe](../inbox-h264/README.md) has its own local check.

## Build and run

From the repository root in Bash, set `toolchain` to the retained MinGW GCC 13-posix toolchain's `usr` directory and set `build` and `fixture` to the output and fixture directories. The build targets x64 Windows and uses Windows system DLLs.

```bash
src=prototypes/windows-video
"$toolchain/bin/x86_64-w64-mingw32-g++-posix" -B"$toolchain/bin/" \
  -std=c++17 -O2 -Wall -Wextra -Wpedantic -Werror -DUNICODE -D_UNICODE -D_WIN32_WINNT=0x0A00 \
  -static "$src/decode/main.cpp" "$src/conversion/synthetic_nv12.cpp" \
  "$src/pattern/pattern.cpp" "$src/fixture_index.cpp" \
  -o "$build/video-decode.exe" -Wl,--no-insert-timestamp \
  -ld3d11 -ldxgi -ldxguid -lmfplat -lmfuuid -lwmcodecdspuuid -lole32 -lbcrypt -luser32 -lgdi32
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

The CPU-only stride, crop and identity vectors, malformed-input cases and [local player smoke test](#local-windows-player-smoke-test) exercise the fixed 1080p reference behavior.

### Optional final-frame preview

On an approved Windows target only, add `--show-final-ms 1000` to the native `stream-io-decoder-target` adapter/fixture command. This is a separate opt-in from the decode-only modes. It checks the complete pinned input and sends it via a temporary disk file to the decoder with a 20-second direct-child watchdog. The decoder accepts only disk stdin for this preview; invalid input, invalid duration, or expired preparation checks fail before opening a window. The single window receives only the owned final BGRA frame after all 60 frame identities and pixels validate, replay finishes, and the decoder and DXGI owners are released.

The requested 100–5000 ms duration limits the window loop. Direct Win32 calls are synchronous and can overrun local time checks, so use the operator helper when a child watchdog is needed. The watchdog does not time the helper's own input-file reads. This is a fixed synthetic final-frame correctness reference, not continuous playback or timing evidence. Hosted CI keeps this final-frame preview closed and skips successful native decode.

## Opt-in continuous reference for [#142](https://github.com/lhajoosten/stream-io/issues/142)

**Requires separate approval for laptop execution and display.** The command
opens a borderless 1920 × 1080 window at the top left of the primary display.
The earlier six-frame, headless and single-frame preview commands retain
their own behavior. No capture, host, network or WebView is involved.

The fixed workload repeats the pinned `synthetic-60` pair ten times in one
Media Foundation stream. Each second starts with SPS/PPS and an IDR followed
by 59 P pictures. The color bars and changing counter repeat. This is limited
motion, with no B pictures or host encoder input. Global frame IDs 1–600
use PTS `floor((id - 1) * 10,000,000 / 60)` and duration to the next tick.
There is a single EOS and drain after the last submission. Frames must arrive
in order with unique PTS, matching selected-device NV12 surfaces and valid
pixels. Each output passes through the native CPU BGRA reference above.
One thread owns the decoder and window, holding one converted frame. The
mapping and sample are released before synchronous painting.

### Fixed diagnostic limits

The 10-second input schedule starts after stream start, with no warm-up
exclusion. Input pacing waits for each absolute PTS on the steady clock.
Late work runs immediately without skipping reference frames. A pending
depth of 60 after pulling available output stops further submission.
All input, verification, conversion, logging and GDI costs during playback
affect the results. Times in the transcript are elapsed 100 ns units.

| Counter | Definition and limit |
| --- | --- |
| `late_inputs` | `ProcessInput` returns at or after the next tick. Allow zero. |
| `distinct_gdi_blits` | Require 600 unique verified IDs with a successful synchronous `StretchDIBits` paint and `GdiFlush`. Repaints add no IDs. Require output and blits before EOS. |
| `missed_blit_deadlines` | A successful marker falls more than 100 ms after its nominal PTS. Allow zero. |
| `cadence_outliers` | Adjacent marker interval differs from the corresponding nominal PTS interval by more than 8 ms. Allow at most 5% of 599 intervals. |
| `stalls`, `max_gap_100ns` | Gaps over 100 ms from start to first marker or between markers. Include the unfinished tail on abort. Allow zero stalls. |
| `pending`, `peak_pending` | Accepted inputs minus verified outputs, including decoder buffering. This does not measure a driver or display queue. |
| `drops`, `unsubmitted` | Accepted inputs without a successful marker at exit, and scheduled inputs never accepted, respectively. Allow zero of either. |

### Approved-target procedure

First complete the [native target check](../../../docs/research/004-native-decoder-target-check.md)
including the exact pins, reviewed build, selected adapter and early-output
check. Record the limits above before the run. With the same PowerShell
variables and a primary display of at least 1920 × 1080, run from the root.
Use a new private log file for each run.

```powershell
& $runner --decoder $decoder --adapter-index $adapter --fixture-dir $fixture --show-continuous60 > "$env:TEMP\continuous-01.log" 2>&1
"decoder runner exit=$LASTEXITCODE"
```

The helper rechecks pins, probes, then runs `video-decode --show-continuous60 <index>`
with one verified pair as disk stdin. It waits up to 15 seconds for the
probe and 40 seconds for the direct playback child. Native checks bound
preparation to 12 seconds and playback including drain to 20 seconds between
calls. A blocking call can overrun these checks. Exit 124 indicates a
watchdog timeout and may leave no summary.

Preserve the complete transcript. Check the per-ID `continuous_input`
and `continuous_output` records, `first_verified_pre_eos` before
`begin_eos_drain`, the drain and end markers, and `continuous_summary`
with separate pre-EOS and drain totals. Require exit 0 and
`status=continuous_reference_complete frames=600`. A limit miss after
complete replay returns exit 4 with `stage=continuous-diagnostic-limits`.
Escape, closing or minimizing the window interrupts playback. In a separate
approved run, interrupt mid-stream and check nonzero exit, partial counts,
flush/end cleanup results, and that both window and process disappear.
Restart with a fresh log and require a full replay from ID 1. Preserve
failures and stop on unexpected device, timeout or teardown errors.

Record revision, binary and fixture hashes, commands, Windows build, CPU,
adapter index/LUID, driver, primary display mode and scaling, observed
interruptions and cleanup. Repeat independently. GDI completion is a software
marker. Visibility, physical scanout, dedicated decode-engine use, host output
compatibility and sustained game performance remain unverified. Corroborate
hardware use with [device-specific evidence](../../../docs/research/001-windows-video-feasibility.md#native-experiment)
and separately qualify the integrated path against the [LAN spec](../../../docs/spec/001-playable-lan.md).

### Portable checks

From the repository root, exercise deterministic timing, queue saturation,
restart and phase accounting, CPU conversion across an IDR boundary and
the helper's argument, pin and watchdog behavior without device access.
Run the [portable checks](../../../CONTRIBUTING.md#verify-the-change), then
run the bridge and helper tests.

```bash
src=prototypes/windows-video/decode
build=$(mktemp -d)
g++ -std=c++17 -O2 -Wall -Wextra -Wpedantic -Werror "$src/test_presentation_bridge.cpp" -o "$build/bridge"
"$build/bridge"
cargo +1.100.1 test --locked --manifest-path "$src/Cargo.toml" --target-dir "$build/target"
```

These tests replace the native timing and presentation events with supplied
values. Real decoder, window, device-loss and teardown behavior still require
the approved Windows runs.

## Opt-in window check for [#202](https://github.com/lhajoosten/stream-io/issues/202)

`--show-window60 <index>` uses the same pinned disk input, 600 scheduled
pictures, verification, pending limit, single BGRA buffer and GDI counters
as the continuous reference. It opens a resizable local window on the first
verified frame. There is no host, network, global shortcut or input forwarding.
The fixed measurement and received setup commands remain separate.

In the resizable player, the windowed menu offers **Fullscreen (F11)**
and **Exit (Esc)**. In borderless fullscreen the entire monitor becomes
the picture area. Two local buttons appear over the top of the picture
on entry and hide after two idle seconds. They never reserve space.

- Move the pointer or press **Tab** to reveal the controls. Hovering,
  pressing a button or keeping keyboard focus on it holds them open.
  A click that first reveals a hidden button does nothing else. To activate
  it, press and release on the same visible button.
- **Tab** cycles through **Windowed (F11)**, **Exit (Esc)** and the
  picture. **Shift+Tab** reverses direction. **Enter** or **Space**
  activates the visibly focused button. With no selection these keys
  bring focus to **Windowed**. Click the picture to clear button focus.
- With the player focused, **F11** toggles modes and **Esc** cancels
  playback even when the buttons are hidden. The controls send no input
  to the host. The fullscreen buttons are drawn with GDI and have no
  separate Windows accessibility objects.

### Approved Windows procedure

Obtain approval for the laptop, decoder and display first. Complete the
[native target check](../../../docs/research/004-native-decoder-target-check.md)
on the same revision. Keep its PowerShell variables and record the same
build, hardware, driver and fixture details plus resolution, scaling and
work area. From the repository root, use a fresh private log for each run.

```powershell
$log = Join-Path $env:TEMP ("player-" + [guid]::NewGuid() + ".log")
& $runner --decoder $decoder --adapter-index $adapter --fixture-dir $fixture --show-window60 > $log 2>&1
"decoder runner exit=$LASTEXITCODE log=$log"
```

1. Observe the changing counter and all color bars. Resize briefly to wide
   and tall shapes. The full 1920 × 1080 source fits the client below the
   menu, rounded to the nearest pixel. Expect black side or top and bottom
   borders differing by at most one pixel. Record any clipping or stretching.
2. With the pointer clear of the buttons, enter **Fullscreen (F11)** and
   wait two seconds. Check that the buttons disappear and the picture
   fills a 16:9 monitor edge to edge. On other shapes expect centered
   borders. Move the pointer, then hover over **Windowed (F11)** for
   longer than two seconds. Check that the controls stay up and the
   counter and scene keep their size and position. Click to restore.
   Repeat across fresh runs with **F11** in both directions and with
   **Tab**, **Shift+Tab** and **Enter**. Try releasing a press outside
   its button. Compare the observed bounds to `player_mode` records.
   If separately approved, repeat across a display change. Expect the
   nearest monitor in fullscreen and restored window bounds clamped to
   its current work area. Work areas smaller than 400 × 240 cannot
   support the windowed check.
3. Allow a complete run. Require exit 0, early output, clean drain,
   `distinct_gdi_blits=600`, zero drops and `status=window_check_complete frames=600`.
   Inspect `window_timing` separately. An `outside_limits` run can complete
   this geometry check. Only a fresh verified ID with a synchronous paint
   across the full client and a successful GDI flush earns a marker.
   Resize, exposure and control repaints add no samples. A GDI marker
   establishes neither physical visibility nor scanout.
4. In separate runs during playback, click **Exit (Esc)**, activate it
   via **Shift+Tab** and **Space** from the fullscreen picture, press
   **Esc** with controls hidden, close the window and minimize it.
   Each interrupts replay with nonzero exit and no completion marker.
   Expect `player-cancelled` or
   `player-minimized`, partial `continuous_summary` and stream cleanup
   for an active stream. Check the process and window disappear. Restart
   and check frame IDs start at 1. Save failures and stop on unexpected
   device, timeout or teardown errors.

The same 15-second probe and 40-second playback child watchdogs apply.
The native 12-second preparation and 20-second playback budgets are
checked between calls. A Windows modal resize, move or menu loop can
suspend playback until it returns. A watchdog kill may leave no summary.
Minimizing ends this check without a resume path.

The portable suite exercises geometry, display changes, reveal and idle
timing, hover, keyboard focus, hidden press rejection, paint eligibility
and duplicate IDs. The [local Windows player check](#local-windows-player-smoke-test)
exercises the HWND separately. Follow
[#142](https://github.com/lhajoosten/stream-io/issues/142) for the remaining
owner checks on integrated playback, multiple monitors, DPI changes,
minimization and resume, pointer alignment and game continuity.

## Received setup test for [#190](https://github.com/lhajoosten/stream-io/issues/190)

On an approved Windows laptop, follow the
[setup supervisor procedure](../../lan-video-contract/setup-test/README.md).
The supervisor runs `video-decode --show-received60 <index>` for the
default fixed popup or `video-decode --show-received-window60 <index>`
for the opt-in resizable player. Both modes use the Rust laptop process
as the sole writer and the decoder as the sole reader of a binary byte
pipe. The supervisor must drain decoder diagnostics and enforce its
child watchdog. The decoder owns no network connection or credentials.
A standalone pipe can reproduce the fixed input, so decoder output alone
cannot attest to a paired session or network delivery.

The pipe starts with ASCII `SIOVID01` and the two exact synthetic-60 files
above, CSV first. Both SHA-256 pins and canonical metadata must pass before
adapter selection. The decoder then reads 600 records in order, one at a
time. Each starts with ASCII `AU01`, a 32-bit frame ID, 64-bit global PTS
in 100 ns units and 32-bit payload length, all unsigned and big-endian.
IDs and timestamps follow the continuous profile. The 1–4096 payload
bytes must exactly match the pinned range at slot `(id - 1) % 60`.
Only those **received** bytes enter the Media Foundation input buffer.
The decoder requires ASCII `SIOEND01` and immediate EOF before drain.
A truncated record, changed byte, extra data or missing close fails the
run. No local replay fills a gap.

The first byte has a 60-second allowance for owner approval. After it,
the receiver checks a five-second inactivity limit and a 30-second
absolute budget, including startup. The existing preparation and playback
limits also apply. The window pumps messages while waiting for pipe input
and staging readback. Escape, close or minimize interrupts the run.
Synchronous native calls can overrun local checks. An interrupted writer
can leave bounded pipe and decoder work in flight. Once a failure is
detected, the decoder aborts without draining remaining pictures.

The received player shares the [window check](#opt-in-window-check-for-202)
fit, local menu, fullscreen overlay, F11, Esc and cleanup behavior.
Repeat the same control and interruption trials with the approved setup
supervisor and check the received markers below. The received decoder
never uses the disk input path. The first verified picture opens the window. Only full,
synchronous paints for new frame IDs count. Repaints on resize or
fullscreen changes add no markers. A modal move, resize or menu loop
can delay reads and trigger a timeout. No deadline is extended.

Require both children to exit successfully. Decoder success means all 600
ordered, validated GDI markers including pre-EOS output, clean input
termination, `continuous_summary` and a matching final status. Expect
`status=received_complete frames=600` for the fixed popup. The received
player must first report `player_mode=windowed` and finish with
`status=received_window_complete frames=600`, even if currently fullscreen.
The local disk check's `status=window_check_complete` is never valid here.
`received_timing=within_limits` or `received_timing=outside_limits` reports
the continuous diagnostic limits separately. A slow complete setup test
can exit zero. The timing starts locally after decoder preparation and
includes waits for records. It cannot establish physical latency, display
scanout or gameplay readiness. Use the separate continuous reference
procedure for its strict timing gate.

The [portable checks](../../../CONTRIBUTING.md#verify-the-change) exercise short reads, wire validation,
deadlines and EOF using synthetic records. Run the local decoder checker’s
`received EXECUTABLE` command to check rejection of disk input and malformed
or stalled pipes before device selection.
Successful native playback and interruption still require the approved
target run.

## Live display player for one approved share

The [supervised display trial](../encode/SHARE-DISPLAY.md) launches
`video-decode.exe --live-display <adapter>` on the paired laptop. Only this
explicit launch selects display content. It defaults to Balanced (8 Mb/s), allows
45 seconds for initial data during host confirmation, then applies the same
30-second playback and five-second pipe inactivity budgets. It checks H.264
prefixes, frame identities, DXGI surfaces and output order. Desktop content
has no known synthetic bars or digit values to compare. The window identifies
a shared display and labels decoder counts separately from GDI paints.
The other modes keep their fixture and synthetic content checks.

The separately approved `--live-display-session <adapter>` mode allows up to
65 minutes. At 60 fps it accepts ticks 0 through 233999, starts the 3,915-second
transfer and close budget at the first byte and keeps the five-second idle
timeout. Its title identifies the longer session. Wire data cannot change
the local mode, display deadline or tick limit.

The standard helper receives **1920 × 1080** by default. Both PCs can
explicitly select **experimental 2560 × 1440** for a matching physical
source. The supervisor uses the separately pinned `video-decode-1440.exe`
with the same display arguments, durations, GDI path and requested
60 Hz at 8 Mb/s. It accepts only the two display commands. The first
access unit must have a progressive H.264 Main level 5.1 SPS with
160 × 90 macroblocks and no crop. Subsequent SPS headers must match.
The decoder requires a 2560 × 1440 NV12 target and surface on the selected
device. A mismatched stream or unsupported decoder fails the attempt.
To try 1080p, explicitly choose it on both PCs and approve a fresh session.
Hardware compatibility, latency and sustained frame rate remain unverified.

Build the experimental helper in a **separate new** directory using
the [pinned Windows build](#pinned-windows-builds) with `decode-1440` after
the output directory. This passes
`/DSTREAM_IO_DESKTOP_1440=1` to every translation unit and rejects the
synthetic-only kit setting.

Three additional **experimental 120 fps** helpers default to 60 Mb/s for
view-only GDI playback from a 2560 × 1440 host desktop. Both PCs must
select the same profile. The host fits the full source into the encoded
picture with black padding where needed. Neither PC changes display mode.

| Build target | Visible pixels | Coded pixels | Main level |
| --- | --- | --- | --- |
| `decode-1440-120` | 2560 × 1440 | 2560 × 1440 | 5.2 |
| `decode-1600-120` | 2880 × 1600 | 2880 × 1600 | 6.0 |
| `decode-1800-120` | 2880 × 1800 | 2880 × 1808 | 6.0 |

For a 2880 × 1800 build, pass `decode-1800-120` after a new output
directory. This builds `video-decode-1800-120.exe` with
`/DSTREAM_IO_DESKTOP_120=1800`.
Each helper accepts only the two display commands. The 15-second trial
allows ticks 0 through 1799 and the 65-minute session allows 0 through
467999. The byte limit stays at 1 MiB per access unit. Checks include
progressive SPS dimensions, level, square pixels and timing when supplied.
Only the 1800-line profile requires the bottom eight coded rows cropped
at 120 fps. Unsupported profiles and mismatches fail without fallback.

For any of these five display profiles, select **Profile default**,
**120 Mbps** or **240 Mbps** on both PCs before the trial or session.
The default requests 8 Mbps at 60 fps and 60 Mbps at 120 fps. For an
override, the supervisor appends exactly `--mbps 120` or `--mbps 240`
after the adapter index. The decoder compares the requested bitrate on
every SIO1 record with the local selection. Mismatches fail the share.
Both overrides require H.264 Main level 5.1 at 1080p60. The other four
profiles retain their original levels. A higher bitrate can increase
network and decoder load. Access units above 1 MiB still fail the run.

For 120 fps profiles the bar shows requested fps and bitrate. Diagnostics shows the integer
refresh setting reported by Windows for the monitor containing most of
the player window, or unknown if unavailable. Reopen Diagnostics to
refresh the reading. This setting and the GDI paint count cannot establish
the actual displayed frame rate. Verify hardware support and throughput
on the target pair before relying on any profile.

In either live display mode use the [local controls](#local-controls-and-windows-checks-still-required)
to switch between **Fit** and **1:1**. Sizing affects only the laptop viewer.

For the synthetic-only first-run kit, set `STREAM_IO_SYNTHETIC_KIT=1`
in the decoder builder’s environment. This adds a fixed compile-time
definition that excludes both display commands. Other nonempty values
are rejected. Leave the variable unset for the full decoder. Record the distinct
executable hash and use the build appropriate to the approved flow.

## Live synthetic player for the authenticated trial

`video-decode.exe --live-synthetic <adapter>` is a separate child mode for
`stream-io-live-test`. The laptop supervisor must authenticate and authorize
this trial before launching it. The child trusts its parent to own both pipes.
It cannot establish peer identity, authorize a session or infer revocation
from EOF. Do not expose it directly to the network. The pinned fixture and
received-pipe checks above retain their existing formats and stop on minimize
where applicable. This mode has no file argument, capture, audio or remote input.

### Optional D3D11 presentation

The default `--live-synthetic` child keeps the reference GDI presenter.
The laptop supervisor's explicit `--d3d11` option selects
`--live-synthetic-d3d11 <adapter>` for this same authenticated generated
workload. Display sharing, pinned replays and network data cannot select it.
The title identifies D3D11 and the controls label DXGI accepts separately.
No automatic fallback or reconnect occurs.

Both paths check the output timestamp, texture shape, decoder binding,
selected COM device and array slice. The D3D11 option copies **101 even
2 × 2 NV12 blocks** from the actual output slice into one reused 202 × 2
staging texture. The 80 bar points check Y, U and V. Another 21 points
check segment luma across all three changing digits. Each read maps three
rows including driver pitch padding, 606 active bytes total. The CPU
pattern provides expected values only. Validation still incurs 101 region
copies and synchronization per verified picture. No decoded full frame is
mapped or converted on the CPU in this mode.

For each eligible tick the presenter copies the visible 1920 × 1080 area
once into an owned GPU texture. The decoder releases the MFT sample before
the player submits the picture. The selected device's video processor
converts limited-range BT.709 NV12 for the fitted picture. On a 1440 × 900
client this centers a 1440 × 810 image between 45-pixel black borders.
The local controls use GDI on the swap-chain surface. A two-buffer flip
chain limits frame latency to one. Only a new picture can wait for
swap-chain readiness. Poll first. For a busy slot, wait on the DXGI
frame latency object and window messages. Anchor the 60 Hz schedule at
the first decoded picture and allow through the end of the current
tick's period. Cap this at one period from local decoder output, picture
expiry and the playback deadline. Validation consumes part of that budget.
Late pictures can still take an immediately available slot. Message wakes
let the player process Disconnect without restarting the budget. A wake
limit bounds work under sustained messages.
Redraws poll immediately. `Present` remains
nonblocking. A busy return ends that attempt and the previous submission
keeps its original expiry.
Incidental repaints cannot display a dropped frame. The next accepted
picture or stale clear refreshes the controls. A busy blank repaint can
retry on the window timer. No application presentation queue is retained.

Stderr separates `distinct_dxgi_accepts` and `pre_eos_dxgi_accepts` from
`dxgi_accepted_all`, which also includes redraws and notices. It reports
verified, hidden, superseded and skipped pictures, pending decode peak,
copies, blits, busy and occlusion status, resizes and errors. A positive
marker requires an explicit new-tick Present returning S_OK. A minimized
or hidden HWND, expired picture, busy return or reported occlusion earns
zero. Flip presentation cannot detect all physical occlusion or establish
whether a monitor displayed a given picture.

### Pipe contract

Give the child the sole synchronous byte-pipe read end on stdin. All integers
are big endian. Each `SIO1` record contains the following fields in order.

| Field | Constraints |
| --- | --- |
| Source tick, u32 | First 0, strictly increasing through at most 899. Gaps are preserved. |
| Requested bps, u32 | Constant per trial. Low Latency 5,000,000, Balanced 8,000,000 or High Quality 12,000,000. |
| Source and encode times, two u64 | Host QPC microseconds, each monotonic, encode at or after generation. |
| Length, u32 and bytes | 1 through 1,048,576 bytes of Annex B H.264, one picture per unit. |

Finish with `END1`, the actual u32 record count (1–900), then **close stdin**.
An ordinary EOF, wrong count, trailing byte or pipe failure prevents the
drain. On cancellation close the pipe and supervise child shutdown. Drain
stdout concurrently, keep stderr separate and drain or discard it. Enforce an
external hard timeout and reap the child even if a driver, Win32 modal loop
or synchronous output write blocks. The child checks a 30-second monotonic
budget and a five-second pipe idle timeout after first data while pumping
messages between reads and nonblocking staging-map attempts.

The first unit passes validation before DXGI selection. Every unit passes
bounded framing and H.264 prefix checks before MFT submission. Require SPS
and PPS before the first IDR, progressive Main, 1920 × 1088 cropped to
1920 × 1080, square pixels and 60 Hz when specified, and raster-order I/P
slices. Optional VUI fields can be absent. The prefix checks do not implement
a full H.264 decoder. The inbox MFT receives a low-latency request and the
same D3D11 surface and device checks used by the fixture path. Each output
must match the next source tick's `floor(tick * 10000000 / 60)` timestamp
and the three changing counter digits. Before conversion or display, the
decoder checks ten fixed points per color bar, one at row 32 and three
each at rows 160, 704 and 1008. These avoid the counter and moving box.
A luma or chroma error above 12 codes at any point fails the trial.
These samples check the synthetic pattern without authenticating the media.

The reader holds one compressed unit at a time. At most 16 inputs may await
output. Reaching that limit blocks further submission by failing the trial.
Verify reference pictures even when a newer submission is more than six
source ticks ahead. In that case skip the obsolete picture's presentation
copy and submission. A single owned BGRA frame backs the reference HWND. A picture also becomes
ineligible for presentation 500 ms after decoder output on the laptop clock.
This limit prevents a delayed staging read or a native move loop from
reviving old video. It neither measures source latency nor declares a
connection timeout.

The local stdout pipe uses LF-terminated ASCII. Emit one line per verified
tick in source order. Only `--live-synthetic-d3d11` uses `GPU` and emits
one aggregate `STATS` line after all ticks. Other live modes use `FRAME`
and omit `STATS`. End either sequence with one `DONE` line. The network
format is unchanged.

```text
FRAME <tick> <decoded_qpc_us> <present_qpc_us_or_zero>
GPU <tick> <decoded_qpc_us> <present_qpc_us_or_zero> <reason>
STATS <wait_p95_us> <expired> <wake_limit> <observed> <intervals> <refresh_p95>
DONE <actual_au_count>
```

The first time samples laptop QPC after MFT output. A positive second time
samples QPC after the explicit full-client GDI blit and flush or DXGI
acceptance. Otherwise it is zero. A `GPU` line uses `accepted` exactly when
the marker is positive. A zero marker requires one of `readiness`, `busy`,
`occluded`, `hidden`, `superseded` or `other`. See the
[miss categories](../../../docs/measurement/d3d11-player.md#compare-the-results).
Redraws and overlays never earn extra records.

The six unsigned decimal `STATS` values describe distinct video pictures.

- `wait_p95_us` covers slot attempts, including immediate polls at zero.
  `expired` and `wake_limit` count readiness misses that ran out of time
  or hit the message wake limit. They are already in the miss total.
- `observed` counts accepted video presents whose `GetLastPresentCount`
  matches the `PresentCount` in `GetFrameStatistics`, once per picture.
  Redraws earn no credit. `intervals` counts valid gaps between matches
  with strictly increasing `PresentRefreshCount`. Never bridge disjoint
  statistics. `refresh_p95` measures these gaps in refresh periods, with
  zero reserved for no intervals. If statistics are unavailable, all
  three fields are zero. `SyncQPCTime` cannot date a picture's scanout.

Never subtract a host timestamp from a laptop timestamp without calibration.
These markers do not establish scanout, observed display FPS, hardware
performance or end-to-end latency. Require matching records, `DONE` and
exit 0. Success also requires exact EOF, every output verified, at least
one distinct submission before drain and successful player closure.
Invalid media or a pixel mismatch exits 4 and local disconnect exits 5.
The D3D11 option uses exit 6 for an unavailable path and 7 for device loss.
Treat all nonzero exits and missing or incomplete reports as interrupted
or failed. Select the GDI reference explicitly on a fresh authorized trial
to compare results.

### Local Windows player smoke test

Build a separate test executable with the decoder's live playback, DPI
setup and interruption code. The test substitutes synthetic BGRA frames
for MFT output. The Rust checker allows 15 seconds per case and checks
the production `FRAME` and `GPU` receipts. Record the revision,
executable hash, Windows build, processor and graphics driver. Run on a
dedicated Windows test desktop from the repository root in an x64
MSVC 14.44 command prompt with SDK 10.0.26100.0 and Rust 1.100.1.

```bat
set "src=prototypes\windows-video\decode"
set "out=%TEMP%\stream-io-player-%RANDOM%"
mkdir "%out%" || exit /b 1
cl /nologo /std:c++17 /utf-8 /EHsc /O2 /MT /W4 /WX /DUNICODE /D_UNICODE /D_WIN32_WINNT=0x0A00 /Fo"%out%\\" /Fe"%out%\test-player-window.exe" "%src%\test_player_window.cpp" "%src%\..\pattern\pattern.cpp" /link /MACHINE:X64 user32.lib gdi32.lib d3d11.lib dxgi.lib dxguid.lib || exit /b 1
cargo +1.100.1 run --locked --manifest-path "%src%\Cargo.toml" --target-dir "%out%\decoder-tools" --bin stream-io-decoder-checks -- player "%out%\test-player-window.exe"
```

To repeat the two shared-display cases at 1440p, compile the same test
with `/DSTREAM_IO_DESKTOP_1440=1` and append `--desktop-1440` to the
checker command. Both runs use generated pixels and a private bitmap.

The test opens only its own player window. It checks the synthetic,
shared display and longer session titles with generated pixels. It resizes the window, sends synthetic
DPI and display notifications directly to it, toggles fullscreen, minimizes
and restores it. It checks that hidden and late frames earn zero paint
credit. During a stall it dispatches only real window timer messages and
checks the blank repaint, diagnostics reset, keyboard controls and recovery.
Separate children exercise Escape, Disconnect, WM_CLOSE and unexpected
pipe EOF. Each case checks HWND destruction and class removal.

The `gpu-*` cases substitute a deterministic presenter in this same
player and keep the CPU picture vector empty. They check zero credit on
busy, late and hidden frames, retaining the previous expiry across a
drop, uncredited redraws, controls, timer clearing, fresh recovery, loss,
teardown before HWND destruction and a fresh child after loss. This
tests window behavior without invoking a graphics driver. Portable
`test_presentation_bridge.cpp` simulates both NV12 surface heights,
padded rows, odd counter coordinates, threshold errors and corruption
at every probe in the readback atlas.

The `bars` case sends generated frames through the player and runs the same
GDI drawing routines on a private bitmap. It samples eight stationary bar
interiors below the moving rectangle, including after the border refresh
and before replacement. It checks black letterboxing, verifies changes in
the counter and rectangle, and repeats the bar check with controls visible.
At 1440 × 900 it also checks the 1440 × 810 fitted picture on ticks 779,
780, 781 and 899. A strip with small alternating color differences must
retain source colors when shrunk, even with a bitwise stretch mode
initially selected on the test bitmap.
At 2880 × 1800 it switches from Fit to 1:1 and back, checking adjacent
decoded pixels and all four borders on the private bitmap. The layout
cases also exercise pointer, keyboard and F8 sizing across restore.
The test reads internal paint state without capturing any screen content.
It leaves the desktop configuration unchanged. The authenticated supervisor,
GPU decode, physical monitor transitions, observed picture and game
continuity still require the approved hardware procedure below.

### Local controls and Windows checks still required

The live window uses a local overlay in both modes. Move the pointer or press
Tab to reveal it. Tab and Shift+Tab select controls. Enter and Space activate
a painted selection. F11 toggles fullscreen even with hidden controls.
Choose **Fit / 1:1 (F8)** or press **F8** while the player has focus to
change the picture size. The first line shows the current view.
Escape, Disconnect or closing the window ends this trial. The bar shows
the checked H.264 Main picture format and dimensions separately from the
requested preset and bitrate. This synthetic trial has no audio or remote
input channel. There is no local grant action or game pointer mapping.
Diagnostics shows received units, verified pictures, GDI paints or DXGI
accepts, hidden, skipped and superseded outputs, source skips, current and peak pending pictures and
compressed payload size. These are snapshots of counters before the
in-progress paint is credited. For shared displays, **Captures** counts
distinct acquisition timestamps received. **Refreshes** counts additional
encoded pictures from those captures. Both contribute to received, decoded
and painted picture counts as each stage completes. Choose Back to return to the profile.
Idle controls hide after two seconds unless hovered, pressed, focused or
showing Diagnostics. A first click on hidden controls only reveals them.

Both live GDI and DXGI use the physical client area. Neither changes
Windows resolution or scaling, the source or the stream. At 200% Windows
scaling a 2880 × 1800 fullscreen client still uses 2880 × 1800 pixels.

- **Fit** starts each session with the largest centered picture that
  preserves the encoded aspect ratio. On a 2880 × 1800 client, 16:9
  streams fit at 2880 × 1620 with 90 black pixels above and below.
  A 2880 × 1600 stream leaves 100 pixels above and below. A 2880 × 1800
  stream fills this client. Any padding inside the stream stays visible.
- **1:1** centers the decoded picture. At 2880 × 1800, a 1920 × 1080
  stream leaves 480 pixels on each side and 360 above and below.
  A 2560 × 1440 stream leaves 160 on each side and 180 above and below.
  When either client dimension is too small, the bar says **Fit until
  there is room for 1:1**. Enlarge the window or enter fullscreen to
  return to 1:1 automatically when the picture fits.

In the GDI reference, ordinary updates clear only those borders. A single
`StretchDIBits` replaces the picture. Each paint selects `COLORONCOLOR`
so shrinking discards source pixels without bitwise color mixing. If
selection fails, the paint fails. The waiting and interruption paths
still clear the entire client.
Controls overlay it without changing the fit. The live window follows the
suggested windowed rectangle during a DPI change. Fullscreen follows the
current monitor and preserves the previous window size and DPI. Leaving
fullscreen scales that size to the current DPI and clamps the rectangle to
the nearest remaining work area. Button drawing and pointer hit testing
use the same scale, based on monitor DPI and the Windows message font,
bounded by the work area. The controls use system colors.

Minimizing this **live** mode keeps decoding while the trial lasts. Restore
checks placement and requires a picture decoded after restore. A superseded
or expired picture also clears on the next message pump or paint. A
window-owned 100 ms timer checks for expiration during native move and
menu loops that dispatch timer messages. While waiting, the player
withholds the previous profile and counters and keeps local controls
available. A blank repaint can arm controls but earns no video credit.
Blocked native calls can still delay updates or trigger the supervisor's
deadline.

On detected interruption the player clears the picture and controls, requests
a final status repaint and checks window closure before decoder flush.
The status can be brief. Local Disconnect requests **Disconnecting…** and
returns exit 5 on confirmed window cleanup. Other interruptions do not
count as local disconnect. The supervisor owns cause reporting, confirmed
session cleanup and any fresh authorized connection. A broken pipe alone
cannot distinguish a host stop, permission change or lost connection.
No automatic reconnect occurs.

The [portable checks](../../../CONTRIBUTING.md#verify-the-change) run the mocked short reader, H.264 prefix,
sequence, saturation, hidden-paint accounting, geometry and navigation tests.
Portable tests also simulate losing a 150% display during fullscreen,
returning to 100%, repeated transitions, larger text, a stalled pipe and
late output crossing minimize and restore. `test_desktop_profile.cpp`
runs for all five profiles and checks command syntax, bitrate selection,
midstream changes, cross-profile rejection, SPS level, crop and timing,
slice bounds, display framing, pitched NV12 conversion,
monitor mode labels and physical sizing.
For Windows checks follow the [physical handoff](../../../docs/operations/physical-test-handoff.md)
and use the approved synthetic supervisor only. Check both aspect ratios,
small windows, forced colors, enlarged text, per-monitor v2 DPI changes,
display removal, fullscreen transitions, minimize and restore. Check F8 and F11
with the bar hidden and Tab, Shift+Tab, Enter and Space with the bar shown.
During a short pause verify that the picture and counts disappear, the
bar can still be opened and a new picture resumes playback. Verify no
hidden credit, no stale picture on restore, prompt cleanup on interruption,
local Escape and Disconnect in separate runs, and a new trial only after
confirmed child exit. Confirm paths and timings separately on target
hardware. Neither cross-compilation nor the
portable tests verify Windows behavior or meet physical acceptance gates.

For a physical comparison on the approved laptop, use the same paired
1080p60 generated motion, preset, adapter, monitor, power settings, client
size and trial duration for [GDI and D3D11](../../../docs/measurement/d3d11-player.md)
on the same build. Record build, driver, hardware, process CPU, distinct
markers, inter-marker times, missed frames, stalls and queue bounds. Mark
unobserved queue depth and hardware attribution unknown.
Repeat resize, fullscreen, minimize, loss, local and host stop, revocation
and fresh-session restart. Separate these software markers from physical
latency qualification.

For the flicker retest, start with Low Latency and the generated pattern
only. Let the controls hide. Watch the lower interior of each stripe
below the moving rectangle. Only the rectangle and counter should move.
Stop if the stripes flicker. Record the build, window mode and whether
the waiting screen appeared. A gap of more than six source ticks relative
to the visible picture or 500 ms since decode can deliberately clear it.
Decoded sample checks allow small codec errors. Neither those checks nor
paint totals establish stability on the physical display.
