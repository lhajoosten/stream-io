# Synthetic LAN setup test

Run this one-shot [#190](https://github.com/lhajoosten/stream-io/issues/190)
test **only on the owner-approved Windows pair**. The gaming PC sends 600
pictures over the pinned, mutually authenticated connection. The laptop
checks the received bytes, decodes them with Media Foundation and paints a
native window. Expect color bars and a changing counter repeating ten times
at a nominal 1080p60. The first second is the same as the last.

Use the Rust launcher on the laptop. Once the binaries and fixture are
ready, neither device needs Python to run this trial. Choose either the console launcher or the
[optional laptop setup window](#optional-laptop-setup-window). They share the
same Rust supervisor. Neither is accessible from the connection apps or offline demo.

The host reads a pre-encoded fixture. This test exercises no capture, live
encoder, audio, input, account service or default app mode. Native decode
and GDI paint markers cannot establish dedicated hardware acceleration,
physical scanout, playable latency or sustained frame rate.

## Before either run

1. Follow the [manual handoff](../../../docs/operations/physical-test-handoff.md).
   Confirm the same reviewed commit, intended machines, private LAN route,
   narrow temporary firewall scope and expiry, enrollment, local execution,
   display and result sharing with the owner. Stop on any uncertainty.
   Keep the profile, binaries and test inputs on trusted local drives.
   Avoid shared, mapped or synchronized folders, junctions and aliases.
2. Follow the [Windows enrollment guide](../native-session/WINDOWS-LAB.md)
   for the pinned tools, owner-only credentials and **local pairing approval
   on both devices**. Confirm that the pair and fingerprints still match.
   A pairing approval alone does not grant permission for this test.
   Close other session processes. Keep the approved port free.
3. Build and verify the [offline fixture](../../windows-video/fixture-gen/README.md#build-generate-and-verify).
   Put just the pinned `synthetic-60.csv` and `synthetic-60.h264` in a
   dedicated directory on each device. Check both pins on both machines
   using the [target check](../../../docs/research/004-native-decoder-target-check.md).
   Use the same reviewed source revision throughout. Stop on mismatch.
4. On the laptop, complete that separately approved target check, including
   the x64 decoder build, adapter selection, probe and early-output test.
   The default fixed popup requires a primary display at least 1920 × 1080.
   For `--windowed`, confirm an approved work area of at least 400 × 240
   and record the resolution and scaling locally. Keep the absolute
   `$decoder` path to `video-decode.exe` and the confirmed `$adapter` index.
   Do not guess an index or switch adapters if anything fails.
5. On **each device** use developer PowerShell at the repository root with
   the same x64 MSVC 14.44 and SDK 10.0.26100.0 environment. Set `$fixture`
   to that device's absolute fixture directory. Use ordinary drive-letter
   paths on fixed local disks for the programs and fixtures. The launcher
   rejects network paths, links and junctions. Build separately from the
   shell and all disposable tests. Never enable `loopback-fixture` here.

```powershell
git rev-parse HEAD
$env:RUSTUP_TOOLCHAIN = '1.100.1-x86_64-pc-windows-msvc'
Push-Location prototypes/lan-video-contract/native-session
cargo fetch --locked --target x86_64-pc-windows-msvc
if ($LASTEXITCODE -ne 0) { throw 'Fetch failed' }
cargo build --frozen --release --target-dir target --target x86_64-pc-windows-msvc --features setup-test --bin stream-io-setup-test --bin stream-io-setup-launcher
if ($LASTEXITCODE -ne 0) { throw 'Build failed' }
$setup = (Resolve-Path target/x86_64-pc-windows-msvc/release/stream-io-setup-test.exe).Path
$launcher = (Resolve-Path target/x86_64-pc-windows-msvc/release/stream-io-setup-launcher.exe).Path
Pop-Location
foreach ($program in $setup, $launcher) {
    Get-FileHash -LiteralPath $program -Algorithm SHA256
    (Get-AuthenticodeSignature -LiteralPath $program).Status
}
```

Record hashes and signing status for both programs locally, along with
the decoder checks on the laptop. Follow local execution policy. The
launcher checks paths and filenames. Verify the binaries independently
and keep them in trusted locations throughout the attempt.

## Optional laptop setup window

Use this separate build on the approved laptop with WebView2, Node.js
24.22.3 and npm 11.19.1. Follow **Before either run** first. In the same
developer PowerShell at the repository root, build the local controls and
review the additional executable. Keep the receiver, decoder and fixtures
in their approved locations.

```powershell
Push-Location prototypes/laptop-client-ui
npm ci --ignore-scripts --no-audit --no-fund
if ($LASTEXITCODE -ne 0) { throw 'Install failed' }
npm run build:setup
if ($LASTEXITCODE -ne 0) { throw 'UI build failed' }
Set-Location src-tauri
if ($env:TAURI_CONFIG) { throw "Use a clean developer PowerShell without TAURI_CONFIG" }
cargo fetch --locked --target x86_64-pc-windows-msvc
if ($LASTEXITCODE -ne 0) { throw 'Fetch failed' }
cargo build --frozen --release --target-dir target --target x86_64-pc-windows-msvc --features setup-window --bin stream-io-setup-window
if ($LASTEXITCODE -ne 0) { throw 'Window build failed' }
$window = (Resolve-Path target/x86_64-pc-windows-msvc/release/stream-io-setup-window.exe).Path
Pop-Location
Get-FileHash -LiteralPath $window -Algorithm SHA256
(Get-AuthenticodeSignature -LiteralPath $window).Status
```

Open this window **instead of** the laptop console commands below. Add
`--windowed` only for an approved resizable player check. Opening the
controls starts neither child and makes no connection.

```powershell
& $window --laptop $setup --decoder $decoder --fixture-dir $fixture --adapter-index $adapter
```

1. Check the laptop instructions. On the gaming PC start the host as in
   [One attempt](#one-attempt). During its approved listening window,
   confirm the checklist on the laptop, select **Start setup test** and
   approve the separate Windows prompt. Only native code reads the
   arguments. Each start rechecks them and reserves the laptop against
   other setup windows and normal connection workers. The receiver checks
   enrollment, local approval, peer authentication and fixture pins.
2. Watch for connection and transfer updates in the controls. Check visible
   playback separately in the native player. **Stop test** cancels the
   attempt. Closing the controls during a run requests cancellation and
   keeps the window open through cleanup. Wait for the end result, then
   close again. If Stop arrives before Start, the window refuses a late
   launch. Close it before preparing another approved test. Always check
   both PCs and stop any waiting host.
3. Choose **Back to home** or **Last session**. The optional report
   distinguishes playback completion from timing failure. Verified picture
   size refers to the fixed visible dimensions checked by the decoder,
   never to window size or physical refresh. See [Read the result](#read-the-result)
   for measurement boundaries. Check the host result separately.
4. **Clear result** or close the window to discard the local report.
   After an unconfirmed cleanup, observations are withheld and new tests
   remain blocked in that window. Verify cleanup manually. Any repeat
   requires separate authorization, a fresh host and fresh approval on
   each device.

The dedicated Tauri entry point serves only its bundled React controls.
The main view can request start, stop, status and clear with no arguments.
No video, paths, identifiers or raw diagnostics cross that bridge. No
reports are saved. The same watchdog, process cleanup and physical limits
as the console apply. Forced termination can bypass cleanup.

## One attempt

On the gaming PC start the host, confirm **Yes** only for this run and
wait for `listener open for 60 seconds`.

```powershell
& $setup host $fixture
"host exit=$LASTEXITCODE"
```

On the laptop, within that window, run **one** launcher command from the
repository root and confirm the separate laptop prompt. Watch for the bars
and changing counter, freezes or a blank window. The default opens a fixed
1920 × 1080 popup at the top left of the primary display.

```powershell
& $launcher --laptop $setup --decoder $decoder --fixture-dir $fixture --adapter-index $adapter
"laptop exit=$LASTEXITCODE"
```

For the [#211](https://github.com/lhajoosten/stream-io/issues/211) player
check, use this command instead. The host command stays the same.

```powershell
& $launcher --laptop $setup --decoder $decoder --fixture-dir $fixture --adapter-index $adapter --windowed
"laptop exit=$LASTEXITCODE"
```

In the resizable window, check the following during the ten-second sequence.

1. Resize briefly to wide and tall shapes. Expect the full picture below
   the menu with 16:9 proportions and centered black borders as needed.
2. With the window focused, click **Fullscreen (F11)**. Expect the menu to
   disappear and two local buttons to hide after two idle seconds. Move
   the pointer or press **Tab** to reveal them. Click **Windowed (F11)**
   or press **F11** to restore the previous bounds. The controls send no
   input to the host. Follow the [player checks](../../windows-video/decode/README.md#approved-windows-procedure)
   for separately approved control trials.
3. Let playback finish. A long menu, move or resize can stall playback
   and exhaust a deadline. Record any timing failure, clipping or freeze.
   For each separately approved interruption trial, try one of **Exit (Esc)**,
   Esc, close or minimize mid-stream. Require a nonzero result and cleanup.
   Minimizing ends the test. There is no resume.

The launcher starts `video-decode.exe --show-received60 <index>` or, for
`--windowed`, `video-decode.exe --show-received-window60 <index>`, then
`stream-io-setup-test.exe laptop <fixture-dir>`. A direct binary OS pipe
carries the receiver's reference header and received pictures. Never use
a PowerShell pipeline, save the pipe, or feed a local replay as a substitute.
The launcher drains laptop stderr and decoder stdout concurrently with a
4 MiB limit per stream and a 4096-byte line limit. It discards decoder
stderr, adapter details, window coordinates and per-picture logs.

**Cancel** by declining a prompt, using Esc, closing or minimizing the
playback window, or pressing Ctrl+C in the launcher console. Stop the
host with Ctrl+C if it is still waiting. The native receiver allows 60
seconds for first data. The launcher has a 120-second watchdog for the
two direct children including approvals, plus two seconds for cleanup. Let the
launcher finish cleanup. Force-closing the console bypasses that cleanup.
Check that both laptop children, window, host and listener are gone after
every attempt. Remove temporary firewall access by the agreed expiry.
Stop on any cleanup failure.

## Read the result

After the three machine-readable lines, the launcher prints a local
[player report](https://github.com/lhajoosten/stream-io/issues/200).
The 1080p60 label describes the planned synthetic workload. Authentication
and transfer require separate receiver markers. An unconfirmed transfer
has no reliable picture count. A child failure can include a declined
prompt or interrupted playback. The suggested check does not identify a
cause or authorize another run.

The report counts verified native outputs and distinct successful GDI
paints separately. Drops count submitted pictures without a paint.
Stalls include the unfinished final gap on interrupted playback.
The rate divides distinct paints by local playback seconds from decoder
playback start to summary, including waits for incoming pictures and time
after the last paint. A partial rate describes only that interval.
Missing or contradictory playback counters leave the rate unknown, as
does a zero duration. Zero paints over a measured interval gives zero.
The launcher rejects intervals longer than its watchdog and deadline
misses that could not have occurred by the last paint. A failed paint
ends playback, so at most one verified picture can remain unpainted.
This rate cannot establish physical refresh, network cause or end-to-end
latency. The launcher saves no report or logs. If cleanup is unconfirmed,
it withholds all observations and prints only the player report.

- Require host exit 0 with `setup test sent 600 pictures`, laptop exit 0,
  `synthetic_setup=complete`, the matching `requested_view=fixed` or
  `requested_view=windowed`, `connection=authenticated`, `received=600`,
  `native_decoded=600`, `distinct_gdi_blits=600` and `drops=0`. Verify
  the expected visible content and controls separately. The requested view
  identifies the selection even on failure. Completion requires the matching
  [decoder receipt](../../windows-video/decode/README.md#received-setup-test-for-190)
  and, in windowed mode, an initial windowed placement. Switching fullscreen
  never changes this selection. Report any discrepancy.
- Report `received_timing` separately. **outside_limits is a timing failure
  even with both exits 0.** The [fixed diagnostic limits](../../windows-video/decode/README.md#fixed-diagnostic-limits)
  include input deadlines, blit timing, cadence and stalls. Even
  `within_limits` describes this synthetic software workload only.
- Any nonzero exit, missing evidence or interrupted playback fails the
  setup attempt. Partial counters describe only work observed. Launcher
  exit 2 indicates usage or path errors, 124 a watchdog expiry, 130
  Ctrl+C and 1 other failures. For an unconfirmed connection, check
  approvals, pins and listener locally. For incomplete receipt, check
  host outcome and both fixture copies. For missing decode or paint,
  recheck the selected adapter and approved target check. Verify the
  same reviewed binaries for invalid diagnostics. Preserve the failure
  without changing address, profile, workload or decoder.
- For a separately approved repeat start fresh processes and confirm both
  prompts again. Check that the counter restarts and the entire sequence
  completes. In a separate cancellation trial interrupt mid-playback,
  require nonzero launcher exit and confirm teardown before another run.
  There is no automatic reconnect or fallback.

Return only the [sanitized handoff](../../../docs/operations/physical-test-handoff.md#pasteable-result)
with commit, role-based environment, coarse stage outcomes, timing result,
visible behavior and cleanup. Keep command lines, addresses, local paths,
certificates, identifiers, logs and images private.

## Developer comparison and portable checks

The original [Python launcher](run_setup.py) remains available for a
separately approved lab comparison. With Python 3.10+ on the laptop,
replace only `& $launcher` in the selected command with
`python -I -B prototypes/lan-video-contract/setup-test/run_setup.py`.
Use fresh processes and fresh consent for that attempt. Never switch
launchers to retry a failure under the same approval.

To exercise the Rust launcher with disposable processes, run the following
in `prototypes/lan-video-contract/native-session` with the pinned Rust
toolchain and dependencies already fetched for the development platform.

```text
cargo test --frozen --features setup-test --lib
```

From the repository root check the comparison tool with
`python3 -B prototypes/lan-video-contract/setup-test/test_run_setup.py`.
Each suite uses isolated child processes in place of the two executables.
These checks cover binary pipe behavior, backpressure, privacy, mode mismatches,
invalid evidence, timing classification, partial rates, cancellation and cleanup.
They exercise no network, certificates, display or native codecs.

To check the controls with a deterministic bridge double, in
`prototypes/laptop-client-ui` use the pinned dependencies above and the
[local Chromium setup](../../laptop-client-ui/README.md). Run
`npm run test:unit`, `npm run build:setup` and `npm run test:setup`.
The last command serves only the setup build at `127.0.0.1:4191`. On Windows
after the setup build, run
`cargo test --frozen --features setup-window --bin stream-io-setup-window`
in `src-tauri` for asset and invocation checks without opening a window.
Mocked results and hosted builds provide no device or playback evidence.
