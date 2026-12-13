# Isolated same-window geometry fixture

This local test compares two owned, adjacent child rectangles under one Win32 parent. One child is Wry 0.58.2 `build_as_child` with a literal local control card. The other is a stock native solid-fill child HWND. The fixture recomputes and measures both bounds on initial layout, resize, and restore. It also checks minimize and that all three owned handles are gone after close. The existing separate reference window remains the fallback.

The local build stages the fixture in a disposable checkout at Wry commit `77a538dbd176c31ea3f354ff0c80d1b698862106` and uses its checked-in Cargo lock. It does not change the laptop app or access its assets, capabilities, or user profile. The WebView is in-private with a disposable profile, local literal HTML, no bridge, and no permitted external navigation. The C++ proof runner verifies the AMD64 build digest and uses the existing interactive desktop and kill-on-close Job checks. It accepts a bounded receipt only after the child and owned browser processes exit naturally and removes only its disposable profile. It reports **NOT RUN** when the active desktop or Evergreen runtime is unavailable or existing browser overrides make the run ambiguous. Runtime mismatches and timeouts fail rather than becoming skips.

The runner allows one launch with a 60-second watchdog through child exit. It reports total child time and checks the receipt after Job drain. Only the measured Wry `build_as_child` duration can extend the original 20-second budget. The two-second window predicate deadlines still apply.

A passing run establishes window ownership, geometry, and cleanup, not focus/interaction, pixel visibility, actual scanout, video, GPU path, platform egress, or a production renderer choice. No screenshots, pixel capture, real input injection or user device access.

Failed launches may report the last completed fixed child phase and the next expected phase, not a diagnosis of the cause. The runner reads the bounded journal in its own scratch directory only after all owned Job processes stop. If it cannot prove the Job drained, it withholds the journal. Diagnostic output never turns a timeout or mismatch into a skip or pass.

## Run in an isolated Windows VM

Build the C++ runner and set `REPO` and `PANE_BUILD` using the
[native pane instructions](../windows-video/native-pane-four/README.md#run-in-an-isolated-windows-vm).
Use a VM with the Evergreen WebView2 runtime and no `WEBVIEW2_*` overrides.
Prepare the pinned disposable Wry checkout and Rust toolchain using the
first four commands in the [combined fixture instructions](../windows-surface-clip-fixture/README.md#run-in-an-isolated-windows-vm).

```batch
copy "%REPO%\tests\fixtures\windows-pane\same_window.rs" "%WRY%\examples\stream_io_geometry.rs"
set "CARGO_TARGET_DIR=%PANE_BUILD%\wry-target"
cd /d "%WRY%"
cargo +1.100.1-x86_64-pc-windows-msvc fetch --locked --target x86_64-pc-windows-msvc
cargo +1.100.1-x86_64-pc-windows-msvc build --frozen --target x86_64-pc-windows-msvc --example stream_io_geometry
git diff --exit-code -- Cargo.lock Cargo.toml
set "GEOMETRY_EXE=%CARGO_TARGET_DIR%\x86_64-pc-windows-msvc\debug\examples\stream_io_geometry.exe"
certutil -hashfile "%GEOMETRY_EXE%" SHA256
set /p "PANE_SHA=Geometry fixture SHA-256: "
"%PANE_BUILD%\local-proof.exe" --isolated-vm geometry "%GEOMETRY_EXE%" "%PANE_SHA%" "%PANE_BUILD%\scratch"
```

The receipt includes geometry measured at initial layout, resize and restore,
as well as the minimize and owned handle teardown results.
