# Combined Wry and native clip fixture

This fixture is not the laptop app. It places the existing local literal,
non-interactive Wry card beside an owned Win32 child that paints four
real decoded software H.264 frames. It does not expose a WebView bridge,
media paths, renderer commands, user input, or access to the private Tauri app.
The local proof uses pinned Wry source and its Cargo lock, MSVC 14.44,
Windows SDK 10.0.26100.0, and a confined temporary child.

The existing private ABI stages the fixed luma planes and observed 100 ns
timestamps on a worker MTA. Both transforms and that thread finish before
visible work begins; the STA only receives immutable verified pixels in memory.
Tests reject invalid ABI arguments, reordered timestamps, and invalid paint
progression before creating the window. After card load and initial measured
bounds, the pane acknowledges paint 0. Both children are resized and
remeasured before paint 333333. The ledger stays at two on minimize and
while both child bounds are deliberately perturbed and reapplied after
restore. Only then may 666666 and 1000000 advance the ledger to four.
Repeated paint messages do not advance it.

With the offline card still owned and visible, the fixture explicitly drops
the first playback ledger and destroys the child HWND. It creates a new
child and ledger, remeasures both panes, and independently acknowledges four
fresh native blits. The bounded immutable clip source is retained natively
between fixture sessions; the private process-once decoder ABI is not
re-entered. The restart consumes that source and teardown releases it.
Restart does not claim a new decode or expose a WebView control.
The restart also drives the laptop shell’s shared preview policy using
synthetic clock values and acknowledges permits only after real GDI paints.
This is deterministic policy-to-painter coverage, not measured playback.

The C++ proof runner checks the AMD64 build digest, the interactive input
desktop, and the installed Evergreen runtime before launching the fixture
in an owned Job. Only a fixed prefix journal and bounded receipt
may be read after the owned Job has stopped; no media or pixel data are
serialized. Natural exit, both child HWNDs and parent released, empty Job,
and removed disposable profile are required. Missing runner prerequisites
are labeled NOT RUN, not a successful combined check. A timeout is a
failure with bounded phase evidence when the Job drains, without retries.

The runner allows one launch with a 60-second watchdog through child exit.
It reports total child time and checks the receipt after Job drain. Only the
measured Wry `build_as_child` duration can extend the original 20-second
budget. The two-second window predicate deadlines still apply.

This tests native software GDI submission alongside the offline fixture
card, not physical scanout, measured cadence, actual application UI,
user-driven start/stop/restart, native GPU paths, LAN, or completion of #79.
The separate headless, native-only and geometry fixtures retain their own
contracts.

## Run in an isolated Windows VM

Build `local-proof.exe` and `verified_clip.lib` and set `REPO` and `PANE_BUILD`
as described in the [native pane instructions](../windows-video/native-pane-four/README.md#run-in-an-isolated-windows-vm).
Use a VM with the Evergreen WebView2 runtime and no `WEBVIEW2_*` overrides.
With the same x64 developer prompt, create a disposable Wry checkout using
the pinned Wry 0.58.2 commit and build the example against its Cargo lock.

```batch
set "WRY=%PANE_BUILD%\wry"
git clone https://github.com/tauri-apps/wry.git "%WRY%"
git -C "%WRY%" checkout --detach 77a538dbd176c31ea3f354ff0c80d1b698862106
rustup toolchain install 1.100.1-x86_64-pc-windows-msvc --profile minimal
mkdir "%WRY%\examples\stream_io_pane_clip"
copy "%REPO%\prototypes\windows-surface-clip-fixture\main.rs" "%WRY%\examples\stream_io_pane_clip\main.rs"
copy "%REPO%\tests\fixtures\windows-pane\same_window.rs" "%WRY%\examples\stream_io_pane_clip\same_window.rs"
copy "%REPO%\tests\fixtures\windows-pane\pane_support.rs" "%WRY%\examples\stream_io_pane_clip\pane_support.rs"
copy "%REPO%\apps\laptop\src-tauri\src\preview_lifecycle.rs" "%WRY%\examples\stream_io_pane_clip\preview.rs"
set "CARGO_TARGET_DIR=%PANE_BUILD%\wry-target"
cd /d "%WRY%"
cargo +1.100.1-x86_64-pc-windows-msvc fetch --locked --target x86_64-pc-windows-msvc
cargo +1.100.1-x86_64-pc-windows-msvc rustc --frozen --target x86_64-pc-windows-msvc --example stream_io_pane_clip -- -L "native=%PANE_BUILD%" -l static=verified_clip -C link-arg=mfplat.lib -C link-arg=mf.lib -C link-arg=mfuuid.lib
git diff --exit-code -- Cargo.lock Cargo.toml
set "CLIP_EXE=%CARGO_TARGET_DIR%\x86_64-pc-windows-msvc\debug\examples\stream_io_pane_clip.exe"
certutil -hashfile "%CLIP_EXE%" SHA256
set /p "PANE_SHA=Combined fixture SHA-256: "
"%PANE_BUILD%\local-proof.exe" --isolated-vm clip "%CLIP_EXE%" "%PANE_SHA%" "%PANE_BUILD%\scratch"
```

The receipt includes geometry measurements after initial layout, resize,
restore, and restart. It reports four ordered paints and four fresh
acknowledgements after stopping and restarting playback.
