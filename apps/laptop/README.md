# Stream I/O Windows laptop client

The hardware kit opens the Stream I/O setup window for the installed role.
The standalone Windows shell tests the encrypted connection between an
approved gaming PC and laptop. The optional profile and security screens
use a separate browser build. See the [account guide](ACCOUNTS.md).

## What runs when you click Share?

On both PCs, [Tauri opens a Windows window](src-tauri/src/bin/setup_window.rs)
and WebView2 displays the React controls inside it. The executable contains
the HTML, JavaScript and CSS. No separate web server is required.

1. The [React bridge](src/setup/bridge.ts) sends a command name to Rust
   inside the same app.
2. The [controller](src-tauri/src/bin/setup_window/control.rs) checks which
   commands the window can run. The [desktop worker](src-tauri/src/bin/setup_window/desktop.rs)
   selects the installed helper and starts the session.
3. The [native session](../../crates/session/src/live.rs) handles communication
   between PCs. Video stays outside React. The controls poll Rust for status.

The [standalone connection window](src-tauri/src/main.rs) has its own static
instructions and native menus. Both windows use the [same file loader](src-tauri/src/embedded_page.rs).
Each can request only the files listed for that window.

## Test an approved Windows pair

The Windows [hardware test kit](../../docs/release/hardware-test-guide.md)
opens **Stream I/O** for the installed role. The app checks local pairing
status first. On an unpaired device choose **Pair devices** and follow
the Windows steps on both machines. Start on the gaming PC. Compare
the safety numbers before approving. **Review pairing** opens the local
pairing controls. After they close, the app checks status again.

**Paired here** means the local device has a valid pairing. Use
**Advanced** to reveal **Adapter** and choose the approved local index
(0–15, initially 0).
The index applies to this window only. Pairing and adapter changes
never start a stream. If the app cannot confirm an adapter change,
close and reopen it.

### View a desktop in the Windows hardware kit

Follow the [desktop sharing checks](../../crates/session/SHARE.md)
first, including the separate generated **Motion test**. Use **Back to
desktop** to leave the motion presets. Sharing is view-only on your
private LAN. No sound or remote control. Hide private content and
notifications before sharing. Stay present throughout.

1. On the gaming PC choose **Find displays**. This checks display metadata
   only. Choose the exact display to share, even if only one is listed.
   Supported NVIDIA sources are upright 8-bit SDR displays at 1920 × 1080
   or 2560 × 1440. The source size appears next to the display picker.
2. Match the resolution **and frame rate** under **Stream resolution**
   on both devices. The GDI player fits the stream to its window without
   changing Windows display settings. These are targets. Hardware and LAN
   capacity can limit actual frame rates. An unsupported profile or a
   mismatch requires a new attempt. There is no automatic fallback.

   | Stream resolution | Target | Gaming PC display |
   | --- | --- | --- |
   | **1080p** (default) | 60 fps at 8 Mbps | Either source size |
   | **1440p · Experimental** | 60 fps at 8 Mbps | 2560 × 1440 |
   | **2560 × 1440** (experimental) | 120 fps at 60 Mbps | 2560 × 1440 |
   | **2880 × 1600** (experimental) | 120 fps at 60 Mbps | 2560 × 1440, scaled with black bars at the sides |
   | **2880 × 1800** (experimental) | 120 fps at 60 Mbps | 2560 × 1440, scaled with black bars above and below |

   The larger streams preserve the full desktop and its proportions.
   Scaling adds no desktop detail. Both devices must support the selected
   H.264 profile. Try the short session first.
3. Match **Bitrate** on both devices. **Profile default** uses the target
   in the table. The experimental **120 Mbps** and **240 Mbps** options
   override that target for any desktop profile, even if you switch
   resolution or frame rate before starting. Actual bitrate can vary.
   Use a LAN with headroom above the selected rate. Returning home
   resets the choice to **Profile default**.
4. On both devices choose the same duration: **1 minute** (default),
   **5 minutes**, **15 minutes**, or **60 minutes**. Choose **Share desktop** on
   the PC and verify the separate approval prompt. After approval, choose
   **Watch desktop** on the laptop and approve within 60 seconds.
5. On the PC verify the exact display and paired laptop in the capture
   prompt within 30 seconds. Decline any mismatch. Keep the Stop control
   visible. The laptop viewer opens separately.
6. **Stop** requests cancellation. Closing the app also requests Stop.
   Check both devices and verify that capture, playback and listening
   have ended before another attempt. Compare exchanged pictures and
   skipped source ticks. Local elapsed time includes approval. Distinct
   laptop GDI paints cannot establish physical presentation or sustained
   frame rate. **Back to home** rechecks pairing and clears the display
   choice. Every new attempt requires fresh approvals.

### Test generated motion

The same setup window also supports direct launches for the
[pinned laptop replay](../../prototypes/lan-video-contract/setup-test/README.md#optional-laptop-setup-window)
or the [live synthetic test](../../crates/session/LIVE-TEST.md#optional-setup-window)
on a gaming PC or laptop. Only the native launch selects the mode and trusted
programs. Run generated motion from the setup window or its dedicated console launcher.

For live motion, choose the same preset on both devices, review the checks,
then explicitly start and approve on the gaming PC first. The laptop can
save a preset for this pair only on success. **Saved** rechecks that preset
on a fresh attempt. There is no automatic fallback. **Stop test** requests
cancellation. Wait for cleanup on both devices. The player runs separately
from the controls.

On the laptop, **Review test** offers **GDI (reference)** by default. Choose
**D3D11 (experimental)** to try GPU presentation for generated motion.
Choosing a player never starts a test. **Start live test** or **Start
retry** confirms permission and completion of the checks. In the installed
hardware app, that button approves one local motion test. Each device requires its own Start action. If you are unsure
which preset was saved, choose a named preset instead. Direct launches
and the private test kit still require the separate native approval.
A retry keeps the reviewed player.
Saving a preset never saves the player. If D3D11 is unavailable or the
device is lost, check the laptop adapter and driver. After cleanup, choose
**Back to presets** for a new GDI test with fresh approval on both devices.

The laptop counts at most one GDI paint or accepted DXGI submission per
verified picture. The full test rate includes waits from the opening to
the final probe. The active rate uses the number of intervals between
successes (count minus one) divided by the time from the first to the last
success. It is unavailable without two successes separated in time.
**Submission gap p95** or **Paint gap p95** gives the 95th percentile of
the intervals between consecutive successes, including time lost to
misses. These markers cannot confirm what reached the display.

On a completed D3D11 test, **D3D11 misses** breaks down verified pictures
without an accepted submission by reason. Zero means no misses were
recorded. **Unavailable** means the breakdown is missing. Expired deadlines
and wake limits account for subsets of the slot readiness misses.
**Slot wait p95** includes immediate polls. **DXGI observations** reports
how many accepted video submissions matched frame statistics. **Refresh
gap p95** uses only valid gaps within continuous statistics, measured in
refresh periods. It stays unavailable without a valid gap. Redraws do
not count. The gaming PC cannot report the laptop’s presentation method,
counts or active rate.

On each device, the local codec process can show **GPU video encode**
(gaming PC) or **GPU video decode** (laptop) activity. The result counts
valid sampling intervals with nonzero activity on the corresponding engine.
Zero active samples can miss short work. Missing counters or no valid
intervals show **Unavailable**. Samples cannot establish per-picture
acceleration, exact adapter use or physical display timing.

On both devices, **Connection** shows timings from completed picture
exchanges. **Picture exchange latency** runs from the gaming PC sending
a picture to reading its
acknowledgement. It includes decoder handoff and any wait to read an
overlapping reply. **Decoder handoff** spans receipt of the full picture
to the start of the laptop reply, including authorization and decoder
pipe waits. Compare **Send gap** and **Arrival gap** for picture spacing
on each side. **Arrival jitter** measures the absolute change in spacing
for each picture pair, which can include app delays. A single picture
cannot establish spacing or jitter.

**Local TCP RTT snapshot** is the local TCP stack’s round-trip estimate
at completion. **Local TCP bytes retransmitted** counts bytes resent
by this device on
the test connection when its TCP stack provides the counter. Zero and
**Unavailable** are distinct. These bytes cannot establish a packet loss
percentage. All results stay local.

After an interruption, check both results. A timeout or interrupted
connection or transfer may offer **Review retry** for one more test with
the same pair and preset. On the laptop, **Review saved choice** can use
that attempt to try this pair’s saved preset instead. A changed pairing
or a changed **Saved** value on a same-choice retry blocks the start.
Confirm cleanup and permission again before **Start retry**. Each attempt
uses fresh authentication. A retry never saves a preset. **Cancel retry**
and **Back to presets** discard the retry and return to the picker.

**Access revoked** reports the local device’s policy. A lost connection
alone cannot tell you whether the other owner stopped or withdrew permission.
Stop, an unverified pairing or unconfirmed cleanup prevents retry. If cleanup
is unconfirmed, close the window and verify both devices before any new test.

To verify the setup UI without devices, use the pinned Node and pnpm versions.
Run `pnpm install --frozen-lockfile --ignore-scripts`, `pnpm run test:unit`,
`pnpm run build:setup` and `pnpm run test:setup` with Playwright Chromium
installed. The last command serves only the setup bundle at
`127.0.0.1:4191` with a mocked bridge. With the locked Rust dependencies
available, run `cargo test --frozen --features setup-window --bin stream-io-setup-window`
in `src-tauri`. The headless tests exercise command selection, cancellation,
worker teardown and reporting. Windows also checks the assets and IPC
boundary. Hardware and playback checks use the separate Windows procedures above.

## Run and test locally

Use the Node and pnpm versions pinned in `.nvmrc` and `package.json`.
From this directory run these checks.

```sh
pnpm install --frozen-lockfile --ignore-scripts
pnpm run lint
pnpm run fmt:check
pnpm run test:unit
pnpm run build
pnpm exec playwright install --only-shell chromium
pnpm run test:setup
```

`pnpm run build` generates `dist-native/` for the connection shell and
`dist-setup/` for the setup window. The Playwright setup suite uses a
mocked native bridge with the built setup assets. To use a local Chromium
build, set `PLAYWRIGHT_CHROMIUM_EXECUTABLE` to its absolute path.

## Windows shell checks

Build the native page from this directory with `pnpm run build:native`.
Use an x64 Visual Studio developer prompt with MSVC 14.44,
SDK 10.0.26100.0 and the Rust version pinned in
`src-tauri/rust-toolchain.toml`.

```bat
cd src-tauri
cargo test --locked --release --target x86_64-pc-windows-msvc
cargo build --locked --release --target x86_64-pc-windows-msvc
```

The default `stream-io-laptop-shell.exe` opens the actual no-media
connection controls. On approved Windows devices, follow the
[connection and revocation guide](../../crates/session/WINDOWS-LAB.md).
The [local Windows shell proof](tests/windows-shell/README.md) covers the
native build, mock checks and owned WebView2 startup in a disposable Windows VM.

## Split-layout experiment

A separate test binary compares the pinned Tauri 2.13 split-window API
with the existing standalone Wry geometry fixture. It uses
`Window::add_child` behind the explicit `hosted-layout-probe` Cargo feature;
Tauri calls that API unstable, so the default laptop shell neither enables it
nor builds the probe. No choice of production composition API is made here.

The probe creates a bounded initial split once in startup setup, never in a
synchronous command or window/menu event. The embedded native connection page uses the same exact-origin navigation, no-download and no-new-window rules,
config and CSP. A fixed Win32 black rectangle has no paint callback or media
data. The local Windows runner verifies Tauri-reported WebView bounds, obtains the
sibling rectangle from Win32 in parent coordinates, sees the bundled controls
by owned Window UI Automation, and checks regular exit and Job cleanup. This
is geometry only: it scripts an owned resize, minimize, and restore in
startup setup, perturbs the children after restore, and reapplies and
remeasures both exact separated rectangles. It is not a test of a production
window-event handler, playback, new permissions, or an end-user feature.
Executables are not published.

The same probe also exposes two fixed native test intents. After
owned accessibility verification, the Job runner resolves the two menu
command IDs from exact item labels and sends a bounded command sequence
only to its own window. A native-only receipt proves start, busy rejection,
stop, idle stop, fresh restart, and final stop. The probe owns no decoder,
media, timer, WebView IPC, or production command. Test menu geometry and
intent delivery do not imply actual video playback.

## Fixed-media experiment

A second explicit feature, `hosted-media-probe`, builds a disposable binary
using the existing fixed decoder ABI and native painter. It does not ship,
accept media or paths, register a WebView command, or change the default
shell. An exact owned native menu starts one worker; the GUI timer joins
only after the worker finishes, owns the verified pixels and presenter,
and admits only exact monotonic paint permits. Both stops and close fence
callbacks and destroy the owned pane before a new session can start.

The runner requires a real first GDI paint, deterministic cancellation at
the first test-only gate, and a fresh complete four-frame timed restart
with the same verified native decoded source (not a second decode).
During the restart, the runner requests an owned resize after its first
paint, verifies the measured native pane and Tauri-reported controls
bounds, observes a one-paint minimized pause, restores the exact resized
parent, and reapplies both child rectangles after deliberate perturbation.
The same native session continues at the next ordered paint, without
opening another worker, pane, or WebView. A final start closes while active.

A separate synthetic worker is held in-process before the one verified
decode. Stop fences its exact attempt; a Play sent while that worker
remains pending proves restart is denied and releases the worker. On
completion the worker is joined and its payload-free stale result is
discarded before a fresh start. This is not a test of interrupting the
Windows decoder. A separate setup-failure case attaches a real native pane
and fails before arming any paint permits; it requires no frame presented,
pane retirement, and a fresh explicit start afterward.

Receipts are fixed metadata read only after the Job drains. This is
offline software fixture evidence, not scanout, measured cadence,
general window-event robustness, production renderer selection, LAN, or
real hardware qualification.

## Private normal-app fixed preview build

`private-fixed-preview` is an explicit Windows feature for the normal
`stream-io-laptop-shell` entry point, not the hosted fault-test executable.
It opts into the pinned Tauri split-window API and links the same pinned
local software decoder ABI as the fixture. Use a separate target directory
for this private build and keep its executable out of installer packages.

Use the Node and pnpm versions pinned in `apps/laptop` and run `pnpm run build:native`
there to rebuild the embedded assets. Fetch the locked dependencies from
`src-tauri/` for `x86_64-pc-windows-msvc`. Open an x64 MSVC 14.44 developer
prompt with Windows SDK 10.0.26100.0 and Rust 1.100.1. From the repository root,
build the fixed software clip library and link the private preview.

```bat
set "src=%CD%\prototypes\windows-video"
set "out=%TEMP%\stream-io-preview-%RANDOM%"
set "TAURI_CONFIG="
mkdir "%out%" || exit /b 1
pushd "%out%" || exit /b 1
cl /nologo /std:c++17 /utf-8 /EHsc /O2 /MD /W4 /WX /DUNICODE /D_UNICODE /D_WIN32_WINNT=0x0A00 /DSTREAM_IO_TEST_PANE_ABI /c "%src%\inbox-h264\main.cpp" "%src%\pattern\pattern.cpp" || exit /b 1
lib /nologo /OUT:verified_clip.lib main.obj pattern.obj || exit /b 1
popd
cargo +1.100.1 rustc --frozen --release --target x86_64-pc-windows-msvc --target-dir "%out%\target" --manifest-path apps/laptop/src-tauri/Cargo.toml --no-default-features --features private-fixed-preview --bin stream-io-laptop-shell -- -L "native=%out%" -l static=verified_clip -C link-arg=mfplat.lib -C link-arg=mf.lib -C link-arg=mfuuid.lib
```

On an approved disposable Windows desktop, launch the resulting
`stream-io-laptop-shell.exe` manually. For automated geometry, fixed-media,
private preview and status checks, follow the
[local Windows shell proof](tests/windows-shell/README.md).

When selected at build time, the native **Fixed offline preview** menu has
two no-argument Play/Stop actions alongside the static native page.
Play starts only from the native menu. The window title shows the fixture status. The WebView receives no preview
events, commands, paths, or buffers and acquires no capabilities; WebView
preview status is deliberately not implemented. The four verified native
test frames play in fixed slow motion, not at a claimed streaming rate.
After a stop during initial decode, reopening may be required: a stale
process-once decoder result is discarded rather than delivered to a new
session. No owner-device or renderer qualification is implied.

### Read the private fixture diagnostics

Open **Connection → Diagnostics** in the native menu. It works offline,
even before Play. The read-only rows describe the private synthetic clip
only. Play and Stop still work without opening Diagnostics.

- A unique software marker means the native painter succeeded and the
  preview accepted its ordered frame. The first marker starts an interval.
  Cadence is the number of intervals divided by elapsed time from the first
  to the last marker, using the real monotonic clock. Repaints do not count.
- A missing or stale sample shows **Unknown**. Completion retains a final
  summary with sample age measured at completion. Pause, Stop, failure
  and a new Play clear the old measurements. The app adds no sampling
  thread, listener, log file or WebView bridge.
- Health stays **Unknown** for this short, four-frame fixture. Network and
  capture-to-presentation latency fields are **Unavailable**. A software
  marker cannot confirm physical display output.

The deterministic continuous-source health test is separate. Run
`cargo test --frozen --lib --test fixture_health_timeline` in `src-tauri/`
on the pinned Windows build environment after building the assets.
The local private-preview proof checks the actual decoder and menu,
including all four markers, Stop, restart and close with playback active.

## One-way WebView status proof

`hosted-status-proof` builds a separate disposable native binary and
static audit page. It is not the normal app or the private preview feature.
It reuses the already locked Tauri/WebView2 binding, exact local main
origin and policy, and unchanged CSP. It accepts no commands and does not
evaluate scripts, change web-message settings, or add capabilities.
Before publishing either of two fixed status JSON values, it rechecks the
owned main and native top-level WebView2 source; a hidden owned decoy must
be rejected. The status UI only displays schema-checked, ordered text.
The owned Windows AX check requires the audit heading, a static listener
readiness marker, and both received states. Failures report only a fixed
presence mask, not arbitrary AX content. Normal Job teardown is required.
No default behavior, binary distribution, or product status integration
is implied by the local proof.
