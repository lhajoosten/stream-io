# Four-frame native pane fixture

This is a standalone native-only test for #79, not the laptop UI and not Wry
composition. It uses the same fixed Microsoft inbox software H.264 round trip
as [the headless probe](../inbox-h264/README.md). That build retains its
existing no-input CLI and receipt and does not compile the private pane ABI.

In the separate fixture, a dedicated MTA worker invokes the one-shot private
C ABI. It copies four luma planes and four actual decoded timestamps into
Rust-owned buffers only after all frame checks and Media Foundation/COM
owners have been released. No allocation, callback, path, media file or
opaque object crosses the ABI. Wrong capacities, null and overlapping or
misaligned pointers, and repeat calls are rejected before creating any
windows. The STA thread also checks the four exact PTS and counter signatures
before building the native DIBs. Paint-state negative checks reject skipped
and failed paints and do not count a repaint twice. A diagnostics-build
counter also requires two successful GDI acknowledgements on the same owned
child HWND for the first logical frame while the unique ledger remains one.
The standalone proof build enables this check with
`--cfg native_pane_diagnostics` and requires its receipt. Unflagged standalone
builds retain their original four-paint behavior, and the private app does not
compile the extra counter.

The visible fixture has an owned Win32 parent and one native child HWND. The
child paints four distinct decoded CPU buffers in PTS order through
`WM_PAINT` and checks successful software blits. The timestamps schedule the four paints. The local C++ runner checks the
interactive desktop, verifies the AMD64 build digest, and confines the fixture
to a kill-on-close Job. A successful receipt requires four unique acknowledged
paints, the extra same-frame GDI acknowledgement, both windows destroyed,
natural exit, an empty Job, and removal of disposable scratch. Only
fixed-size, metadata-only phase markers enter scratch; neither pixels nor
media files leave the process. Missing interactive or codec prerequisites
report explicitly, and timeouts do not pass.

No WebView, React, Tauri, existing geometry fixture, device, capture, input
injection, LAN, screenshot, artifact upload, package, or driver is used.
Success means four unique logical frames acknowledged by the owned child,
with one verified repeat acknowledgement, not monitor scanout, hardware decode, low latency, resize/restart acceptance, or a
complete playback milestone. This verifies provenance of a unique marker, not a
five-second cadence sample, diagnostics health signal, or sustained rate.

## Run in an isolated Windows VM

Use an interactive x64 Windows VM with the synchronous Microsoft inbox H.264
codec. Start an x64 Visual Studio 2022 developer command prompt configured for
MSVC 14.44 and Windows SDK 10.0.26100.0, with an x64 MSVC Rust toolchain.
From the repository root, build the shared proof runner and the standalone pane.

```batch
set "REPO=%CD%"
set "PANE_BUILD=%REPO%\.swarm\windows-pane-build"
mkdir "%PANE_BUILD%"
mkdir "%PANE_BUILD%\scratch"
cd /d "%PANE_BUILD%"
cl /nologo /std:c++17 /utf-8 /EHsc /O2 /MD /W4 /WX /DUNICODE /D_UNICODE /D_WIN32_WINNT=0x0A00 "%REPO%\tests\fixtures\windows-pane\local-proof.cpp" /link /out:local-proof.exe user32.lib advapi32.lib bcrypt.lib ole32.lib wtsapi32.lib
cl /nologo /std:c++17 /utf-8 /EHsc /O2 /MD /W4 /WX /DUNICODE /D_UNICODE /D_WIN32_WINNT=0x0A00 /DSTREAM_IO_TEST_PANE_ABI /c "%REPO%\prototypes\windows-video\inbox-h264\main.cpp" "%REPO%\prototypes\windows-video\pattern\pattern.cpp"
lib /nologo /OUT:verified_clip.lib main.obj pattern.obj
rustc --edition=2024 --target x86_64-pc-windows-msvc --cfg native_pane_diagnostics -C opt-level=2 -L native=. -l static=verified_clip -C link-arg=mfplat.lib -C link-arg=mf.lib -C link-arg=mfuuid.lib "%REPO%\prototypes\windows-video\native-pane-four\main.rs" -o native-pane-four.exe
dumpbin /imports native-pane-four.exe
certutil -hashfile native-pane-four.exe SHA256
```

Confirm the imports contain no Direct3D, DXGI or WebView2 libraries. Copy the
64 hexadecimal characters printed by `certutil` when prompted below. Keep the
specified scratch directory empty between runs. The runner creates and removes
its own child directory inside it.

```batch
set /p "PANE_SHA=Native fixture SHA-256: "
local-proof.exe --isolated-vm native native-pane-four.exe "%PANE_SHA%" "%PANE_BUILD%\scratch"
```

A successful run reports four ordered paints, two acknowledgements for the
first frame and one unique first-frame ledger entry. The child watchdog is
20 seconds. An inaccessible active desktop exits with status 78 and reports
**NOT RUN**.
