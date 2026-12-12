# Stream I/O laptop client demo

A repository-local React/TypeScript control-surface prototype. Select a demo
host, cancel the short simulated connect, or open the local scene. Use
**Connection actions** to reconnect to the same fictional host or return to
the picker before selecting and connecting to another; **Disconnect** remains
visible. The unavailable example remains selectable without enabling Connect. Device names, availability and the SVG scene are fixtures:
there is no discovery, real pairing, video playback, telemetry, network back
end or deployment. The Windows shell is a separate check.

See the [laptop client style guide](STYLE_GUIDE.md) for components, states,
colors, spacing, responsive behavior, and conventions for new controls.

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
4. On both devices choose **15 seconds** (default) or explicitly opt into
   **Up to 65 minutes** for this session. Choose **Share desktop** on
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
programs. The default demo, connection app and private preview have no trial
controls.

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

To verify the setup UI without devices, use the pinned Node and npm versions.
Run `npm ci --ignore-scripts --no-audit --no-fund`, `npm run test:unit`,
`npm run build:setup` and `npm run test:setup` with Playwright Chromium
installed. The last command serves only the setup bundle at
`127.0.0.1:4191` with a mocked bridge. With the locked Rust dependencies
available, run `cargo test --frozen --features setup-window --bin stream-io-setup-window`
in `src-tauri`. The headless tests exercise command selection, cancellation,
worker teardown and reporting. Windows also checks the assets and IPC
boundary. Neither suite establishes device or playback behavior.

## Rehearse everyday play

**Everyday play** and **Host center** in the demo header open a separate
local simulation. Both Windows roles run in this one page. No device,
network, audio, remote input, certificate, display or native session API is
involved in rehearsal. Return to **Offline demo** from either idle role.
The default launch always shows the original demo picker.

1. Choose **Everyday play** → **Pair a PC**. Pick fictional labels on the
   laptop and gaming PC. Compare each complete example fingerprint and the
   sample endpoint. **Confirm PC** leaves the laptop waiting. Choose
   **Switch to gaming PC** to compare and confirm the laptop.
   **Cancel setup** on either side keeps confirmed names and progress. After a reload, choose
   **Everyday play** → **Resume setup**. The two comparisons share a two-minute
   window. Try **Simulate mismatch** or **Expire confirmation** under
   **Simulation controls**. Either clears the attempt.
2. **Test your setup** opens a time-limited generated scene. The LAN stages
   remain unverified. **Return home** goes to the saved PC with availability
   **Not checked**. Only **Connect** begins a simulated 750 ms attempt.
   The laptop waits for approval. **Cancel** works during the check and while waiting.
3. Choose **Review on gaming PC**. Check the requesting laptop, then
   **Decline** or select one fictional display. Audio and input start
   off for each request. **Approve sharing** applies only to this session.
   **View on laptop** opens the local scene. Try fullscreen, playback settings,
   diagnostics and a simulated interruption. After cleanup, open **Last session**
   directly. For a loss or timeout, **Check PC** offers one cancellable check
   of the pairing. Use **Connect** and get fresh PC approval to play again.
   The in-memory summary clears on **Clear**, a new test or play session,
   reload or exit from the rehearsal.
4. Use **Stop sharing** to end the session while keeping the pair.
   In the host center, try **Delay cleanup confirmation** and
   **Remove selected display**. The normal simulated close takes 750 ms.
   Unconfirmed cleanup blocks the next connection until **Retry cleanup**
   succeeds or the rehearsal is exited. Display loss requires a fresh
   selection. There is no live desktop or thumbnail.
5. On the laptop, **Forget this PC** ends an active session before removing
   its association and quality choice. On the host, **Revoke laptop access**
   blocks the practice pairing immediately. Both require confirmation.
   **Change PC address** on the laptop also requires fresh pairing.
   Use **Preferences** in each idle role to review or reset local choices.

### Play across the laptop window

The local scene fills the available window at 16∶9. Black bars keep the
entire picture visible on other screens. Controls float over the scene in
both windowed and fullscreen play. They fade after five seconds of
inactivity. **Simulated play** stays visible.

Move the pointer, tap the picture or press Tab to reveal the controls.
When the bars are hidden, the first tap only reveals them. Tap again
to use a control or place the practice ring.
From the idle picture, Shift+Tab goes straight to **Disconnect**.
Keyboard focus and an open menu keep the controls visible. Press Esc to
leave practice or close a menu first, then to leave fullscreen or hide
the controls. **Simulate host stop** ends sharing from the gaming PC.
**Disconnect** ends the session from the laptop and leaves the game open.

**Session settings** holds the simulated output and quality options. With
host audio approved, use the speaker icon for local mute. On narrow screens
the volume slider moves to Session settings. **Simulate** opens the
interruption choices. No video, sound or input travels between devices.

Choose **Session settings** → **Preview reset** to review the same laptop
defaults as in **Preferences** → **General**. Press Esc or choose **Cancel**
to return without changes. **Restore defaults** switches to Ocean Depths,
mutes local playback at 70% volume and clears the saved preset immediately.
Play continues with the same output, quality request, pairing and host
permissions. If the current request differs from Balanced, the panel shows
both choices. Try Balanced in the next session before using **Save as working**.

### Mark a rough moment during play

Tab to **Mark a stutter** and press Enter or Space, or click it while
practicing. Focus and motion stay as they were. Mark again to replace the
previous reading. **Diagnostics** shows the marked session time and up to
five recent local animation samples. A mark before the first sample shows
unknown data. Video health and the cause of the stutter remain unknown.

Close Diagnostics with Escape to keep the mark, or choose **Return to now**
to clear it and resume current readings. Selecting a scripted example also
clears the mark. The reading stays in memory only until its oldest sample
(or an empty mark) reaches ten minutes or the session ends, whichever comes
first. No picture, sound, input or mark goes into the session summary.

### Practice input in the illustration

At the simulated gaming PC, check **Allow input** before **Approve sharing**.
Choose **View on laptop**, then **Start practice**. A ring appears in the
local picture. Each plain arrow press moves it one step. A primary click
places it in the picture. The black borders and player controls are outside
the practice area. Holding a key or dragging never starts continuous motion.

Press **Esc** in the picture or select **Stop practice**. Leaving the picture
with Tab, opening a menu, switching windows or ending the session clears the
ring. Starting again centers it. Reconnecting requires fresh approval.
Practice is unavailable in **Test your setup**. No input is recorded or sent
to a host, game or other window.

### Local data and boundaries

The optional browser bookmark `stream-io.rehearsal.v1` contains only preset
labels, a fictional endpoint letter, the step, a timestamp and a random rehearsal number. It is editable
tutorial progress. It has no authority over access, authentication, sessions
or devices. Expiry and comparison examples are scripted. Genuine checks
belong to [native enrollment](../../docs/spec/005-lan-device-enrollment.md).
Never use this flow with real identifiers. Reload drops every active action
and permission. A forget interrupted during cleanup must be finished before
pairing again.

The rehearsal keeps separate role themes, local laptop volume and mute, and
a quality request scoped to the current practice pair. Forgetting the PC
leaves volume, mute and themes untouched. With unavailable browser storage,
changes may last only in this page. If deletion fails, a previous rehearsal
bookmark may return after reload. For a disposable run, use a fresh browser
profile and discard that profile when finished.

## Choose a theme

Open the gradient swatch next to **Offline demo**. **Ocean Depths** is the
default dark theme. Try **Arctic Bloom** for a cool light theme, **Sunset
Drift** for warm dusk colors or **Mint Breeze** for a light green palette.
**System** follows changes to the OS color scheme, using Ocean Depths in dark
mode and Arctic Bloom in light mode.

Click an option or use the arrow keys to apply it immediately. Escape returns
to the theme button. The client remembers the theme locally when browser
storage is available. If storage is blocked, the choice lasts until reload.
The original demo’s host selection and sessions stay in memory only. The theme button pauses
during a pending connection so Cancel stays next to Home in the tab order.

The landscape behind **Standby** is decoration. Connecting opens the local
lighthouse scene and labels it **Synthetic scene**. No live media is shown.

## Try recovery offline

The usual **Connect to demo** opens the illustration after 650 ms. Choose
either simulation to explore a failure with the selected fictional device.

- **Simulate timeout** starts a separate two-second attempt. **Retry** tries
  the same host once. It times out again after two seconds, leaving only
  **Back to host picker** in the controls.
- During a preview, open **Connection actions** and choose **Simulate
  interruption**. The scene clears immediately. **Retry** restores the same
  host's illustration after 650 ms.

Both errors offer **Back to host picker** without requiring a retry. The
previous row stays selected and receives focus. **Cancel** stops any pending
attempt, including a retry. Nothing retries or switches hosts automatically.
All timings are local demo fixtures.

## Run and test locally

Use Node and npm versions from `.nvmrc` and `package.json`, then from this
directory run:

```sh
npm ci
npm run dev
```

Open the loopback address printed by Vite. Verify the production build and
browser interaction with:

```sh
npm run build
npx playwright install chromium
npm test
```

When deliberately testing with a locally maintained Chromium build, set
`PLAYWRIGHT_CHROMIUM_EXECUTABLE` to its absolute executable path. CI uses the
Playwright-pinned browser. No screenshots or bundles are uploaded by CI.

Future native composition can replace the preview with a renderer surface.
This prototype does not move frames through the React UI, and establishes no
Windows, RTX, network latency or playback quality claim.

## Windows shell checks

From this directory, build the existing UI as above, then use an x64 Visual
Studio developer prompt with MSVC 14.44, SDK 10.0.26100.0 and the Rust version
pinned in `src-tauri/rust-toolchain.toml`:

```bat
cd src-tauri
cargo test --locked --release --target x86_64-pc-windows-msvc
cargo build --locked --release --target x86_64-pc-windows-msvc
```

The tests inspect the production assets and shell policy without creating a
window or starting WebView2. Windows CI links and inspects a GUI executable,
and can also run the [optional startup smoke](https://github.com/lhajoosten/stream-io/pull/69)
when hosted prerequisites are available; it publishes no installer or artifact.
The shell still contains only the offline
demo, with no native commands exposed to the UI and no renderer integration.

## Hosted split-layout experiment

A separate hosted-only binary compares the pinned Tauri 2.13 split-window API
with the existing standalone Wry geometry fixture. It uses
`Window::add_child` behind the explicit `hosted-layout-probe` Cargo feature;
Tauri calls that API unstable, so the default laptop shell neither enables it
nor builds the probe. No choice of production composition API is made here.

The probe creates a bounded initial split once in startup setup, never in a
synchronous command or window/menu event. The existing embedded demo page
keeps its same exact-origin navigation, no-download and no-new-window rules,
config and CSP. A fixed Win32 black rectangle has no paint callback or media
data. The hosted runner verifies Tauri-reported WebView bounds, obtains the
sibling rectangle from Win32 in parent coordinates, sees the bundled controls
by owned Window UI Automation, and checks regular exit and Job cleanup. This
is geometry only: it scripts an owned resize, minimize, and restore in
startup setup, perturbs the children after restore, and reapplies and
remeasures both exact separated rectangles. It is not a test of a production
window-event handler, playback, new permissions, or an end-user feature.
Executables are not published.

The same hosted probe also exposes two fixed native test intents. After
owned accessibility verification, the Job runner resolves the two menu
command IDs from exact item labels and sends a bounded command sequence
only to its own window. A native-only receipt proves start, busy rejection,
stop, idle stop, fresh restart, and final stop. The probe owns no decoder,
media, timer, WebView IPC, or production command. Test menu geometry and
intent delivery do not imply actual video playback.

## Hosted fixed-media experiment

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
local software decoder ABI as the fixture. The no-feature `cargo run` and
the bundled **Connect to demo** flow are unchanged. The
[Windows shell workflow](../../.github/workflows/laptop-client-windows-shell.yml)
compiles the private feature to its own target directory with the
Windows SDK/MSVC pins; nothing is distributed or added to installer packaging.

For a private local build, use the workflow's pinned Node/npm to rebuild
the embedded assets, then use an x64 MSVC 14.44 developer prompt with
Windows SDK 10.0.26100.0 and the pinned Rust toolchain from `src-tauri/`.
Follow the workflow's **Compile verified_clip.lib for fixed media and
private preview** step to build the library from the repository sources. From
`src-tauri/`, with that library present, use the workflow's **Build private
preview using the normal app entry point** command (substitute your own
private temporary library/target directories). Launch the resulting
`stream-io-laptop-shell.exe` manually when you are ready; never override
the default no-feature target with this experimental executable.

When selected at build time, the native **Fixed offline preview** menu has
two no-argument Play/Stop actions alongside the same embedded controls.
Play is always explicit; the ordinary demo never connects to a host. The
window title shows finite native status. The WebView receives no preview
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
The hosted private-preview smoke checks the actual decoder and menu,
including all four markers, Stop, restart and close with playback active.

## Hosted one-way WebView status proof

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
is implied by a hosted proof.
