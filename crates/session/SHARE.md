# Share one display with a paired laptop

The installed hardware app and `stream-io-share` each run one **view-only**
Windows session for [#272](https://github.com/lhajoosten/stream-io/issues/272).
The host can send the **whole selected desktop**, including visible overlays
and notifications. The CLI defaults to **15 seconds** (900 source ticks at
60 Hz). Both owners may separately opt into **up to 65 minutes** for one
attended CLI session. A choice cannot extend an existing connection.
The default is progressive 1920 × 1080 H.264 at 8,000,000 bps.
The installed app also offers experimental 2560 × 1440 at the same rate
and three experimental 120 fps targets at 60,000,000 bps by default.
All five installed profiles also offer 120 Mbps and 240 Mbps overrides.
No audio, input, saving, replay, automatic retries or fallback displays.
The [generated trial](LIVE-TEST.md) and [local display check](../../prototypes/windows-video/encode/LOCAL-DISPLAY.md)
remain independent. Their approvals never authorize sharing.
The separate [gameplay API](GAMEPLAY.md) requires its own opening and
fresh local decisions for optional playback audio and the owned test pad.

## Share from the installed hardware app

Follow the [paired app walkthrough](../../docs/release/hardware-test-guide.md#share-your-desktop-from-the-app)
on two attended, privately owned PCs. Find displays on the gaming PC
checks metadata only. Choose the exact Windows display number, even
when two displays have the same size. Leave Windows display settings
unchanged. Use a clean moving scene and keep private content off the
selected display.

Choose the same resolution, target frame rate, bitrate and duration on both
machines. All display paths use the GDI reference viewer. **Profile default**
uses Balanced at 8 Mbps for 60 fps and 60 Mbps for 120 fps.

- **1080p** sends a 1920 × 1080 stream. The host uses a 1920 × 1080
  source or scales down a 2560 × 1440 source.
- **1440p (experimental)** requires an exact 2560 × 1440 source,
  sends 2560 × 1440 and uses
  separately pinned `video-share-1440.exe` and `video-decode-1440.exe`.
  The viewer fits the picture to its window. There is no source upscaling
  or automatic fallback. A mismatch ends the attempt before either
  codec starts. Check both choices before starting again. This option
  does not establish hardware qualification or sustained frame rate.
- **120 fps (experimental)** supports heights 1440, 1600 or 1800. Use
  only a 2560 × 1440 source. The H.264 Main outputs are
  2560 × 1440 (level 5.2), 2880 × 1600 or
  2880 × 1800 (level 6). The host fits the entire desktop into the
  chosen frame, centered with even dimensions and black padding as
  needed. Windows display settings stay unchanged. These modes use
  separately pinned `video-share-H-120.exe` and `video-decode-H-120.exe`
  with the chosen height in place of H. Unsupported configurations
  fail without fallback. A 120 fps target does not establish capture,
  decode, paint or physical refresh cadence.

With **120 Mbps** or **240 Mbps** selected, both owners must agree on the
exact rate for each attempt. These rates can overload a link or exceed codec
capabilities. They are requests, with no automatic downgrade. The 1080p60
overrides require H.264 Main level 5.1. Neither the console, synthetic test nor
gameplay can opt into an override.

The installed app runs its resolved selection with `Share::run_selected_traced`.
For Rust callers, `run_window_bitrate(length, BitrateSelection { height, fps,
mbps }, cancel)` is the explicit-rate entry point. Callers migrating
`run_window_measured` or `run_window_traced` should pass a `WindowSelection {
height, fps, mbps }` in place of the separate format and rate arguments.
`mbps: None` selects the profile default. Both methods retain their existing
measurement and trace behavior.

Each attempt opens a local
**Review display share** dialog on each machine before listening or
connecting. Check the peer, fingerprints, bitrate, action and duration. Scroll
if necessary. Initial Enter makes no decision. Choose **Approve once**
within 60 seconds, or decline with **Cancel**, Esc or close. After the
laptop connects and authenticates, the gaming PC still requires a separate
native capture decision within 30 seconds. Verify the physical monitor,
dimensions and laptop fingerprint prefix before sharing.

Use **Stop** in the app on either machine, including during native review.
Keep the native sharing control visible. **Stop sharing** on the gaming PC
and **Disconnect** in the viewer work independently of the app interface.
Wait for cleanup before another attempt. Every new attempt requires fresh
decisions. Neither a motion test nor a completed trial grants permission
for a longer connection. For hardware qualification use the procedure below.

## Owner-operated Windows console procedure

1. Follow the [physical handoff](../../docs/operations/physical-test-handoff.md).
   Obtain separate approval for these devices, exact builds, LAN route and
   temporary firewall scope, whole-display capture, encoding, transport,
   viewing and the metrics to retain. Use an ordinary interactive console
   on each computer. Keep both desktops clear of private material and
   notifications. Use a clean moving test scene. Leave the game running.
2. Require [paired authentication](WINDOWS-LAB.md) (#141) and the approved
   hardware decoder (#142) and encoder (#143) evidence on this pair. Repeat
   the [synthetic trial](LIVE-TEST.md) at Balanced with the hardware paths
   verified. Resolve unsupported paths, failed cleanup or revoked approval
   before continuing. No test here creates an enrollment.
3. Review the [display route](../../prototypes/windows-dxgi-capture/README.md#metadata-only-nvidia-host-routing-check)
   independently on this boot. Use the approved NVIDIA adapter index,
   output index, PCI device ID, boot-local LUID and exact Windows display
   suffix for one active, upright 8-bit SDR 1920 × 1080 or 2560 × 1440
   output. Use the approved laptop decoder adapter. Stop on any mismatch.
4. Build the [sharing encoder](../../prototypes/windows-video/encode/SHARE-DISPLAY.md),
   [viewer](../../prototypes/windows-video/decode/README.md) and supervisor from the
   same reviewed revision. From this directory use the [lab toolchain](WINDOWS-LAB.md)
   with the locked dependencies already fetched.

   ```powershell
   cargo build --frozen --release --features live-test --bin stream-io-share --target x86_64-pc-windows-msvc
   ```

5. Use trusted executable directories and dependency search paths on fixed
   local drives, protected against replacement. No links, junctions or
   alternate streams. Independently check all build hashes. Use the approved
   64-hex-digit pins from the build record. They cover the executables only.
   In the commands below `$share` is the reviewed supervisor, `$encoder`
   and `$decoder` are the absolute paths to `video-share.exe` and
   `video-decode.exe`. Use canonical unsigned decimal indices. Supply PCI
   as `0x` followed by four hex digits, LUID as eight hex digits per half
   separated by a colon, and display as `DISPLAY` followed by its number.

   ```powershell
   # PC first
   & $share host $hostAdapter $outputIndex $pci $luid $display $encoder $encoderSha256
   # Laptop, after the listener opens
   & $share laptop $laptopAdapter $decoder $decoderSha256
   ```

   For a separately approved long session use the following commands
   **instead**. Stay present, keep the same owners and display in view,
   and stop if sensitive content might appear. A missing or mismatched
   duration on either machine prevents the longer session.

   ```powershell
   # PC first
   & $share host $hostAdapter $outputIndex $pci $luid $display $encoder $encoderSha256 --up-to-65-minutes
   # Laptop, after the listener opens
   & $share laptop $laptopAdapter $decoder $decoderSha256 --up-to-65-minutes
   ```

6. On each machine, verify the peer address and full certificate fingerprint,
   codec hash, action and maximum duration in the native prompt. The
   laptop chooses its single enrolled PC by confirming it here.
   Decline any other PC. Each prompt
   defaults to No and rejects a reply after 60 seconds. The host listens
   for one connection for up to 60 seconds. **After authentication** the
   host must also verify the laptop fingerprint prefix and exact display
   in the separate capture window and explicitly approve within 30 seconds.
   Keep the Stop control visible throughout.
7. Press **Stop sharing** or Esc in that window, **Disconnect** in the
   viewer, or Ctrl+C / Ctrl+Break in either console to stop. During the
   initial local prompt, dismiss it with No. An outstanding TCP connect
   can take five seconds. Stop and revocation cannot recall in-flight work.
   End the attempt if identity, display, visibility or permissions change.
8. Require exit 0 on **both** machines. For the trial require
   `live_display=complete` and matching probe rows. For the longer session
   require `live_display_session=complete` and matching `observations_sha256`.
   Confirm the same picture and skipped-tick counts on both sides. A clean
   finish alone says nothing about achieved duration or cadence.
   Code 2 means invalid arguments. Laptop code 5
   requires confirmed local viewer disconnect. Other nonzero exits mean
   incomplete. A broken pipe or lost peer never identifies the cause.
   Confirm that the viewer cleared, both children and supervisors exited,
   capture ended and the listener closed before a new launch. A new run
   needs new approvals on both machines.

An empty `share.active` in the local Pair directory blocks concurrent
sharing on that profile. A crash or unconfirmed cleanup can leave it in
place. Keep both sides stopped. Only after independent inspection confirms
all the above cleanup, the local owner may remove **only** that stale empty
marker. Preserve all policy, credential and lock files. A new launch checks
authorization again. This fence does not control unrelated apps.

## Boundaries and diagnostics

The supervisor pins the local codec by path, expected filename and SHA-256,
retaining a deny-write, deny-delete handle. Both ends require a current
enrollment and full pinned TLS 1.3. A distinct opening binds each mode to
a fresh session ID. A synthetic opening cannot start a display codec.
The laptop starts its viewer after the authenticated `PRE1` probe. Only
after its acknowledgment may the host launch the sharing child.

These openings and argument lists apply to profile defaults.

| Owner choice | Opening | Host child | Local greeting | Viewer child | Allowed ticks |
| --- | --- | --- | --- | --- | --- |
| 1080p · 15 seconds | `DSP1` | `--share-display-once` | `VIEW1` | `--live-display` | 0–899 |
| 1080p · up to 65 minutes | `DSP2` | `--share-display-session` | `PLAY1` | `--live-display-session` | 0–233999 |
| 1440p · 15 seconds | `DQP1` | `--share-display-once` | `QHD15` | `--live-display` | 0–899 |
| 1440p · up to 65 minutes | `DQP2` | `--share-display-session` | `QHD65` | `--live-display-session` | 0–233999 |
| 1440p120 · 15 seconds | `H141` | `--share-display-once` | `H1415` | `--live-display` | 0–1799 |
| 1440p120 · up to 65 minutes | `H142` | `--share-display-session` | `H1465` | `--live-display-session` | 0–467999 |
| 1600p120 · 15 seconds | `H161` | `--share-display-once` | `H1615` | `--live-display` | 0–1799 |
| 1600p120 · up to 65 minutes | `H162` | `--share-display-session` | `H1665` | `--live-display-session` | 0–467999 |
| 1800p120 · 15 seconds | `H181` | `--share-display-once` | `H1815` | `--live-display` | 0–1799 |
| 1800p120 · up to 65 minutes | `H182` | `--share-display-session` | `H1865` | `--live-display-session` | 0–467999 |

The session API supports 1, 5, 15 and 60 minute choices for desktop windows.
Both endpoints independently approve the exact same profile, bitrate and duration.
For default rates, append `3`, `4`, `5` or `6` respectively to the profile
prefix `DSP`, `DQP`, `H14`, `H16` or `H18` in the table above. The
corresponding local greeting is `M`, the profile letter `A`–`E`, and the
three-digit minute count. Examples include `MA001`, `MC015` and `ME060`.
The host uses `--share-display-1m`, `--share-display-5m`,
`--share-display-15m` or `--share-display-60m`. The viewer uses the
matching `--live-display-1m`, `--live-display-5m`, `--live-display-15m`
or `--live-display-60m`. Tick ceilings are duration in seconds times the
profile frame rate. Allowed ticks start at zero and end one below the ceiling.
Different choices have different openings and cannot acknowledge each other.
These minute choices are limited to the desktop window, leaving the CLI,
short test series and separate gameplay choices unchanged.

An override retains the pinned executable and five-byte local greeting.
Both helpers receive exactly two additional trailing arguments,
`--mbps 120` or `--mbps 240`. Before either helper launches, the
authenticated four-byte opening uses `B1` for 120 Mbps or `B2` for
240 Mbps, then a profile letter and duration digit. Letters `A` through
`E` identify 1080p60, 1440p60, 1440p120, 1600p120 and 1800p120
respectively. Digit `1` requests a trial, `2` the legacy longer session, and `3`–`6` the 1, 5, 15 and 60 minute choices respectively.
For example, `B2D1` requests 1600p120 at 240 Mbps for 15 seconds.
Each side checks every SIO1 header against the agreed rate in bits per
second (120,000,000 or 240,000,000 for an override). A rate change
terminates the attempt.

The local greeting is followed by a space, the leading 8 bytes of the
authenticated laptop certificate's SHA-256 as 16 uppercase hex digits,
and LF. This prefix is a display hint. The parent keeps the dedicated
control pipe open until exit. In Rust, `live::Share::run` always chooses
the trial. For the longer path use the same fresh approvals as the CLI
and call `run_for(ShareLength::UpTo65Minutes, cancel)`.

During the owner's decision the host waits on one bounded frame read.
On a 200 ms wait it exchanges `HOLD` / `HERE` over TLS. The first valid
frame requires `SEND` / `HERE` before transmission. Each record carries
the session ID and each write rechecks local approval. The initial wait
has a 45-second absolute limit after authentication. Streaming and close
then share 30 seconds for the trial or 3,915 seconds for the long session.
Each allowance includes 15 seconds for drain and close. The encoder's
acquisition budget stays at 15 or 3,900 seconds. Progress checks still
expire after five seconds, even in the longer mode. A stall, source
change, bad frame, failed child or revoked permit aborts the attempt.
The supervisor allows two seconds to confirm local cleanup.

The 60 fps display modes retain one outstanding access unit at most
(`FRM1`). The 120 fps modes use the [two-picture protocol](LIVE-TEST.md#protocol-and-limits)
(`FRM2`) after the same first-picture consent exchange. The first
validated picture is sent before reading another. The host checks approval
on every send and waits for the oldest acknowledgment before a third
read. The laptop checks approval before each decoder write, tracks at
most 16 submitted pictures awaiting receipts and lets END bypass that
limit for drain. Only adjacent picture probes may overlap. The host
drains picture acknowledgments before END, and the laptop verifies the
complete decoder receipt before acknowledging END. At 120 fps use
`ShareLength::ticks_120()` and `Timing::ordered(true)`. The display
bitrate is independent of the report's synthetic preset field. Long runs
at this target allow at most 468,000 frames and receipts and 468,003 probes.

All modes enforce the 1 MiB body cap, increasing tick IDs starting at
zero with possible skips, verified decoder receipts and authenticated
close. The source can skip obsolete ticks under pressure. No arbitrary
dependent H.264 pictures are dropped in transit. OS, codec and network
queues are separate. Only numeric observations survive the transfer.
The display source timestamp is the host QPC just before the successful
DXGI image acquisition, in microseconds. The laptop's paint timestamp
means successful software paint. The reported interval from PRE through
drain includes owner decision time and startup. The monotonic clock
brackets are uncalibrated.

The 1080p console trial prints raw numeric probes and frame rows. The long console session
instead prints up to 65 nonempty source-minute rows and aggregate
diagnostics. Minute zero covers scheduled ticks 0–3599. A missing minute
has no emitted frames. The frame, receipt and timing vectors contain at
most 234,000 frames, 234,000 receipts and 234,003 probes. The per-frame
clock brackets use binary searches of ordered probes. The typed Rust
report still exposes the full numeric frame and probe rows in memory.

For long runs `observations_sha256` checks agreement on the common numeric
observations alone. The hash input is ASCII `DSP2`, host frequency, laptop
frequency and probe count (three big-endian u64 fields), then all probe
rows (h1, c2, c3, h4 as u64) and then all frame headers (tick and byte
count as u32, source and encoded microseconds as u64), all in network
order. It excludes contents, credentials, IDs of sessions and devices,
and laptop-only observations. It cannot verify paint, elapsed play or
hardware use. Keep the approved numeric evidence private.

## Installed desktop history

The setup app uses `Share::run_selected_traced` to return a fresh in-memory
history on completion or interruption. The untraced entry points remain
available. Neither the video connection nor the codec media pipe carries this
history. The supervisor requests fixed numeric lines on the helper's
local standard error pipe. It discards unrelated text and invalid rows.
The helper stops reporting if the pipe cannot accept a complete record.
No screen content, raw packets, pairing material or device identity is
part of the history.

Each row contains an event code, a zero-based scheduled tick, elapsed
microseconds and an event-specific value. Untimed events use a zero
duration. A measured duration may also round down to zero. The bounded
tail uses local receipt order. Aggregates cover observed events including
evicted rows. For the test procedure see [live diagnostics](../../docs/measurement/live-diagnostics.md#compare-the-two-histories).

| Code | Local observation | Value |
| --- | --- | --- |
| 1 | Successful host capture poll, including applicable copy submission | 0 new acquisition, 1 refresh |
| 2 | Submit conversion and scaling | 0 |
| 3 | Encoder input accepted through validated output | Remaining pending inputs |
| 4 | Gap before this submitted tick | Number of missing scheduled ticks |
| 5 | Laptop texture readback | Pending decoder inputs |
| 6 | Convert mapped pixels to BGRA | 0 |
| 7 | Accepted software paint | 0 |
| 8 | Withheld picture | 1 superseded, 2 hidden, 3 other |
| 9, 10 | Waiting screen shown, then elapsed time when it ends | 0 |
| 11, 12 | Host send, then age from send start at acknowledgement | Outstanding pictures after the operation |
| 13 | Laptop receive including waiting and framing | 0 |
| 14, 15 | Decoder handoff and reply | 0 |
| 16 | Host full-window wait for the older acknowledgement | 2 outstanding at entry |
| 17 | Age of oldest pending picture at send completion | Outstanding pictures |
| 18 | Rejected desktop updates since previous report | Count of stale, pre-run or duplicate updates |
| 19 | Decoder input accepted through output | 0 |
| 20, 21 | Encoder or decoder input accepted | Pending inputs |

These durations measure local operations. GPU submissions can finish
after the CPU returns. Codec times include queueing and output handling.
A receive includes waiting for the sender. Keep the two clock domains
separate and use calibrated display feedback for end-to-end claims.

### Optional paired collection

Both installed apps must enable **Collect diagnostics**. The media protocol stays unchanged. After teardown, an opted-in attempt with a shared opening can use separate signed discovery and mutually authenticated TLS connection (opening `DGN1`). The laptop requests up to 20 missing reports by 16-byte run key derived from the authenticated media opening. The host answers each in order with a four-byte big-endian byte count and canonical JSON, at most 2 MiB per report. Zero means unavailable. Duplicate requests fail. The usual authenticated close follows. The retained cache is scoped to the current local enrollment binding. Reports exclude pairing material, addresses, media and raw session IDs.

The automatic exchange retries once on failure while collection remains active. **Sync saved reports** opens a separate authenticated connection (opening `DGN2`) without launching capture or the decoder. The PC offers up to 20 retained run keys. The laptop requests a subset. Both lists use a one-byte count and distinct 16-byte keys. Unoffered requests fail. Responses use the same framing as automatic collection. Explicit recovery includes separate host records for attempts without a matching laptop report.

Stop suppresses or cancels the exchange. Transfer failure leaves the original stream result intact and the laptop can request missing records after a later opted-in share. A failed opening has no common key. Preserve these attempts locally and never match by wall clock. See [collection and export](../../docs/measurement/live-diagnostics.md#compare-installed-desktop-sessions).

## Physical evidence still required

Before the run freeze the [measurement manifest](../../docs/measurement/001-capture-to-presentation.md)
and have the coordinator approve thresholds and workload. A proposed
**diagnostic** for this short mode uses the first 150 ticks as warm-up,
ticks 150–749 as the 10-second scored window and 150 ticks for tail
observations. Inspect every scheduled tick. Report missing ticks, withheld
paints, cadence outside 1/60 s ±8 ms and gaps over 100 ms including edges.
Provisional limits are at most 1% missing or withheld, at most 5% of
intervals outside tolerance and no stalls. Keep these diagnostics
separate from any acceptance decision. For long sessions predeclare
warm-up, scoring and drain windows under the measurement protocol.
Provide separate qualified instrumentation for a scored run. A compact
summary cannot reconstruct individual samples.

Exercise refusal, expiry, Stop on both sides, fullscreen, resizing and
DPI changes, clearing, hot-unplug, link loss, local and peer revocation,
and repeated fresh starts under separate approvals. Verify game continuity
and teardown each time. Record devices, builds, drivers, display modes,
LAN conditions, hardware engine attribution and sanitized counts. Use an
independent reproduction. Exclude pixels, recordings, command lines,
credentials, identifiers, private paths and raw logs from the handoff.

The bounded report cannot account for every acquired, coalesced or dropped
image, all queue depths or distinct display events. Require a qualified
capture ledger, correlated display feedback, and calibrated clock mapping
with uncertainty or an independently calibrated equivalent. Use nearest
rank over **all** eligible captures under the protocol's omission rules.
Require capture-to-presentation p95 ≤ 50 ms. Record a proven miss as a
failure and uncertain measurements as unverified. Neither view-only
mode establishes that gate, sustained 60 FPS or #146 endurance.

## Disposable checks

With the [lab prerequisites](WINDOWS-LAB.md) run from this directory.

```sh
cargo fmt --check
rustfmt --check --edition 2024 tests/owned_pair/live_codec.rs
cargo clippy --frozen --features live-test --all-targets -- -D warnings
cargo clippy --frozen --all-features --all-targets -- -D warnings
cargo test --frozen --features live-test
cargo run --frozen --manifest-path tests/runner/Cargo.toml -- --live-test
cargo run --frozen --manifest-path tests/runner/Cargo.toml
```

Only `loopback-fixture` replaces prompts with `--approve-once DIR` and
a stdin byte for Stop. It rejects LAN addresses. The tests run the CLI,
policy and TLS on 127.0.0.1 with disposable identities and stand-in codecs.
They exercise matching duration, mismatch, interruption and near-end
tick IDs. Disposable workers call all app profiles for both durations and verify
refusal of mismatched resolutions, rates, lengths, codec names and pins.
They exercise both bitrate overrides across all five profiles, check
exact helper arguments, and simulate a rate change after picture zero.
The 1080p cases also cover Stop during simulated host review and Stop
after the first delivered frame.
The loopback build bypasses the GUI. Windows-only hidden dialog tests
check the initial focus order, explicit decisions, Stop and expiry. Unit
tests simulate all 234,000 or 468,000 IDs and numeric receipts and check a compact
report without waiting 65 minutes. They cannot verify
elapsed gameplay, device behavior, Windows consent or hardware timing.
