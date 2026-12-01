# Windows synthetic video pattern

`video-pattern.exe` renders the workload from the [Windows video feasibility
plan](../../../docs/research/001-windows-video-feasibility.md). The experiment
uses a borderless 1920 × 1080 client area with eight fixed color bars, a large
six-digit nominal tick counter, and a black-outlined white rectangle. The
rectangle's left edge advances 16 physical pixels per nominal tick and wraps
across the right edge. After a delayed update, the counter and rectangle both
advance to the latest tick's position. The process runs locally and draws its
own synthetic pixels. It has no desktop readback, file output, or network
access.

## Build

Use an x64 MSVC Developer Command Prompt at the repository root with a Windows
10 SDK version 10.0.19041.0 or later. Run on Windows 10 version 1803 or later
with an interactive desktop, per-monitor v2 DPI awareness and a high-resolution
waitable timer. Record `cl /Bv`, `%WindowsSDKVersion%`, the source revision and
the executable SHA-256. `/MT` links the MSVC C++ runtime into the executable.

```bat
set "pattern_src=%CD%\prototypes\windows-video\pattern"
set "pattern_build=%TEMP%\stream-io-video-pattern"
if not exist "%pattern_build%" mkdir "%pattern_build%"
pushd "%pattern_build%"
cl /nologo /std:c++17 /utf-8 /EHsc /O2 /MT /W4 /WX /DUNICODE /D_UNICODE /D_WIN32_WINNT=0x0A00 /Fevideo-pattern.exe "%pattern_src%\main.cpp" "%pattern_src%\display.cpp" "%pattern_src%\pattern.cpp" user32.lib gdi32.lib
popd
```

Run the portable scheduler and pixel checks from the repository root in Bash
with GCC or another C++17 compiler.

```sh
pattern_src=prototypes/windows-video/pattern
pattern_build=$(mktemp -d)
c++ -std=c++17 -O2 -Wall -Wextra -Wpedantic -Werror \
  "$pattern_src/pattern_test.cpp" "$pattern_src/pattern.cpp" -o "$pattern_build/pattern-test"
"$pattern_build/pattern-test"
```

For a PE cross-build with the transient compiler retained from T021-A01, use
the following from the repository root. Override the toolchain path if the same
compiler is staged elsewhere.

```sh
pattern_toolchain=/tmp/stream-io-T021-A01.alzMhCz0/toolchain/usr
pattern_src=prototypes/windows-video/pattern
pattern_build=$(mktemp -d)
"$pattern_toolchain/bin/x86_64-w64-mingw32-g++-posix" -B"$pattern_toolchain/bin/" \
  -std=c++17 -O2 -Wall -Wextra -Wpedantic -Werror -DUNICODE -D_UNICODE -D_WIN32_WINNT=0x0A00 \
  -static -municode "$pattern_src/main.cpp" "$pattern_src/display.cpp" "$pattern_src/pattern.cpp" \
  -o "$pattern_build/video-pattern.exe" -Wl,--no-insert-timestamp -luser32 -lgdi32
sha256sum "$pattern_build/video-pattern.exe"
```

## Run

From PowerShell on the local Windows console, set `$patternExe` to the artifact
from either build. Listing outputs queries active display paths without opening
a window. Smoke opens a 320 × 180 window in the primary work area for one
second. It uses the same draw and scheduler code without requiring the
experiment's display mode.

```powershell
$patternExe = Join-Path $env:TEMP 'stream-io-video-pattern\video-pattern.exe'
Get-FileHash -Algorithm SHA256 $patternExe
& $patternExe --list-outputs
$LASTEXITCODE
& $patternExe --smoke
$LASTEXITCODE
& $patternExe --fullscreen STREAM_IO_MISSING
$LASTEXITCODE
& $patternExe --fullscreen
$LASTEXITCODE
```

The commands after hashing should exit 0, 0, 1, and 2, respectively. The
invalid selector and missing argument never open a window. Exit 1 indicates an
output, clock, window, or draw failure. Exit 2 indicates incorrect usage.

For the experiment, identify the intended physical monitor on the local
console, then match the `output=` name from `--list-outputs` to that monitor
and to the DXGI output selected by the capture harness. The example selector
below is a placeholder for that exact, current display name. GDI names can
change with topology. The program refuses ambiguous or unavailable names and
requires both 1920 × 1080 desktop and active signal modes, unrotated
progressive output with reported refresh between 59.9 and 60.1 Hz, Dynamic
Refresh Rate off, and Advanced Color reported off. The UI thread uses
per-monitor v2 coordinates and checks fullscreen placement against the chosen
monitor. Before running, confirm HDR, Advanced Color and variable refresh are
off in Windows and the display's controls. Keep the output unoccluded and
the cursor outside it. The program makes no display mode changes.
[Microsoft display configuration](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-querydisplayconfig) · [Microsoft Advanced Color](https://learn.microsoft.com/en-us/windows/win32/direct3darticles/high-dynamic-range) · [Microsoft DPI contexts](https://learn.microsoft.com/en-us/windows/win32/hidpi/dpi-awareness-context)

```powershell
& $patternExe --fullscreen '\\.\DISPLAY2'
$LASTEXITCODE
```

A completed run exits 0 after 5 seconds of warm-up and 10 seconds of
measurement. Press Esc with the pattern window focused to cancel and exit 3.
Start the program fresh for each run. Record
the output listing, selected device, resolution, refresh, color mode, scaling,
Windows build, GPU and driver on the intended console, plus the summary, exit,
and visible-pattern observation.

## Timing and reuse

The first log lines identify the configuration, QPC frequency and raw
`pattern_start_qpc`. Tick `n` is due at `ceil(n * qpc_frequency / 60)` QPC
counts relative to that epoch. QPC controls updates and the end time. The
waitable timer sleeps until each upcoming deadline and wakes for window
messages. A late wake draws only the latest due tick and counts intervening
ticks as skipped. Completed fullscreen runs account for 300 warm-up and 600
measured ticks in total. Completed smoke runs account for 60 measured ticks.
The elapsed counts on the two phase lines are clipped to their phase
boundaries. The final elapsed count includes any lateness observing the end.
On cancellation or a draw error, the counts stop at the last processed
update.
[Microsoft QPC](https://learn.microsoft.com/en-us/windows/win32/sysinfo/acquiring-high-resolution-time-stamps) · [Microsoft waitable timers](https://learn.microsoft.com/en-us/windows/win32/api/synchapi/nf-synchapi-createwaitabletimerexw)

`ticks_drawn` counts scheduled updates whose GDI draw call and flush
succeeded. Window-system repaints reuse the current buffer and are excluded
from that count. These metrics describe software rendering. Display
presentation and capture cadence require their own observations.
[Microsoft StretchDIBits](https://learn.microsoft.com/en-us/windows/win32/api/wingdi/nf-wingdi-stretchdibits) · [Microsoft GdiFlush](https://learn.microsoft.com/en-us/windows/win32/api/wingdi/nf-wingdi-gdiflush)

`pattern.hpp` and `pattern.cpp` are portable. A capture harness can reuse
`windows_video::PatternSchedule` with its QPC epoch and
`windows_video::PatternFrame` with its renderer. The latter exposes packed
top-down BGRX32 pixels in owned memory, reused on each draw.
