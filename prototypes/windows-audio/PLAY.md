# Play with a paired PC

`stream-io-audio-output.exe --owner-approved --play` starts one attended
Windows [gameplay session](../../crates/session/GAMEPLAY.md)
for [#273](https://github.com/lhajoosten/stream-io/issues/273). It starts
**view-only**. The two owners can separately approve
sharing audio and operating a small built-in test target. Both must
consent to each channel they use. The launcher cannot inject Windows
input or control an external game.

**The whole selected host display can be seen by the laptop.** Sharing
playback also sends every sound mixed into the selected host output,
including alerts, calls and monitored inputs. There is no microphone
capture. Keep the desktop, output labels, audio and console free of
private material. Keep the host controls on an unshared display if needed.
Check listening conditions before unmuting. Skip any step whose scope or
device is unclear.

## Start with video only

1. Obtain [separate physical approval](../../docs/operations/physical-test-handoff.md)
   for the pair, builds, LAN, display, optional features, workload,
   duration and retained observations. Stay present. Complete the
   [view-only prerequisites and trial](../../crates/session/SHARE.md)
   and the approved individual audio and input fixtures first. Resolve
   pairing, hardware, loss or cleanup failures before combining features.
2. Use the reviewed x64 MSVC toolchain and Rust 1.100.1 in an ordinary
   interactive Windows console on each PC. Keep the existing private
   pairing, approved firewall scope and protected executable directories.
   Build the [sharing encoder](../windows-video/encode/SHARE-DISPLAY.md),
   [viewer](../windows-video/decode/README.md) and launcher from the same
   revision. From [output](output/) build the launcher with the locked
   dependencies already fetched.

   ```powershell
   cargo build --frozen --release --target x86_64-pc-windows-msvc
   ```

3. Set `$play` to the verified absolute path of the resulting
   `stream-io-audio-output.exe`. Use the same reviewed boot-local display
   selector, decoder adapter, absolute paths and 64-hex-digit SHA-256
   pins as in the view-only procedure. The host executable is
   `video-share.exe`, the laptop executable is `video-decode.exe`.
   Use no redirection or CI. The default ceiling is 15 seconds.

   ```powershell
   # Host first
   & $play --owner-approved --play host $hostAdapter $outputIndex $pci $luid $display $encoder $encoderSha256
   # Laptop after the host listener opens
   & $play --owner-approved --play laptop $laptopAdapter $decoder $decoderSha256
   ```

   Only for a separately approved longer run, append
   `--up-to-65-minutes` to **both** commands before starting. The ceiling
   cannot be extended during play. Mismatched modes and durations fail.
   The ordinary view-only launcher, setup and [audio-only trials](README.md)
   retain separate protocols and approvals.
4. Review the paired device, certificate fingerprint, local codec digest,
   action and duration on each PC within 60 seconds. After mutual
   authentication the host owner must also check the peer hint and display
   and explicitly approve capture within 30 seconds. Keep Stop available.
   Use only a permitted moving scene. Confirm that the controls show Live,
   Balanced, 1080p60, 8 Mbps requested and both optional channels off.
   These values describe the request. Actual cadence needs measurement.

## Use the native controls

The controls window stays above the live picture during borderless
fullscreen. Use the pointer or focus it and use Tab, Shift+Tab and Space.
With the viewer focused, F11 toggles fullscreen. In the laptop controls,
click **Hide controls / diagnostics** or press **Alt+C** to collapse to a
bar. The bar retains channel status, local mute, level and Disconnect.
**Show controls / diagnostics** or Alt+C expands it. The expanded view
includes the current video tick, previous frame exchange, audio counters,
route choices and test pad. Frame exchange includes decoder pipe delivery
and excludes display latency.

### Share one output

1. After separate approval, each owner chooses **List outputs**. On the
   host, pick the exact render endpoint playing the test material. On
   the laptop, pick the intended headphones. Check each full name in
   the preview. Ambiguous, missing or clipped choices cannot be approved.
2. The host clicks **Share all playback**. The laptop clicks **Receive
   muted**. Either order is valid. Confirm both show audio on, the
   selected route active and the laptop muted. A local grant alone
   cannot start a device stream. Host playback can still be sent while
   the laptop is muted.
3. When safe, use **Unmute**, **Mute** and **Level - / +** on the laptop.
   Gain is 1–5% of the limited signal, applied to this stream only.
   Volume changes do not unmute. The first submitted block on every
   route is silent. Verify that other system levels remain unchanged.
4. For a change use **Stop audio** first. On loss, check that audio is
   withdrawn and the picture continues. No speaker or default output is
   selected automatically. After release both owners must review fresh
   lists and approve again. The laptop keeps its level for the run and
   always restarts muted. If cleanup is uncertain, check the device and
   end the session. A new launch starts muted at level 1 with no grants.

### Try the owned target

Use **Grant test input** on the host and **Use test input** on the laptop.
Focus the laptop's 16:9 test image with Tab or a click. A focus click
stays local. Left and Right move the host square. Hold Space for A or
hold the left mouse button inside the image for B. Test both edges and
the letterbox margins. Coordinates are scoped to that image. No global
shortcut, clipboard, file transfer, elevated target or unattended
control is provided.

Tab away, operate a local control, collapse the panel or leave the pad
and check that the host releases held actions. Refocus before trying
again. **Revoke input** withdraws this channel independently. Test fresh
grants after revocation and check that stale actions never replay.

## Stop and interpret results

Use **Disconnect** or Esc in the controls, the host display Stop button,
the viewer's Disconnect or Ctrl+C in the console. Check that the viewer
clears, the listener closes, both endpoints stop, held actions release,
the game stays open and all child processes exit. Work already in
flight or queued on the device cannot be recalled. The launcher allows
eight seconds for workers to finish after the controls close, including
a possible five-second connect and supervisor cleanup.

A normal completion prints numeric counts. Exit 0 alone cannot establish
that sound was audible, input was used or the requested duration elapsed.
Code 5 indicates a confirmed local viewer disconnect. Other nonzero
exits are incomplete. A reported remote host stop requires an authenticated
stop record. Revocation requires local policy evidence. Timeouts, local
cancellation and unknown loss are separate. A broken connection can leave
the cause unknown. Never reconnect automatically. Resolve any
[share fence or uncertain cleanup](../../crates/session/SHARE.md)
on both PCs before a new launch, review and authentication.

## Timing and limits

Video, audio and the pad use one mutually pinned TLS session. The
15-second and 65-minute openings are `PLY1` and `PLY2`. Each grant has
its own lifetime. On Stop, revocation or loss, old queues and grants
are discarded. The transport caps audio at eight queued blocks per
side and expires stale audio at 120 ms. All device I/O runs on a separate
worker. It keeps at most one 2,400-frame native packet
plus a partial block during capture and at most one candidate plus
20 ms of device padding during playback.

- WASAPI loopback reads 48 kHz stereo i16 from the selected host output,
  downmixes to mono and limits magnitude to 10,000. Each block contains
  480 samples with a 48 kHz position and the first sample's host QPC
  time. The laptop duplicates the scaled mono signal to stereo.
- For the first picture and each new acquisition, compare the first
  audio sample with the host video source timestamp. When consecutive
  pictures share a source timestamp, use the current picture's encode
  completion time for audio sync. This is a software estimate that
  includes encoding delay. The frame and challenge still identify the
  original acquisition. Missing sample times and absolute host timestamp
  differences over 120 ms cause a drop.
- The live estimate subtracts laptop time since the paired video frame
  arrived plus pending device time from that host audio-minus-video
  difference. At 120 ms since receipt the block expires. Positive means
  audio leads. Blocks over 20 ms early wait and blocks over 20 ms late
  are dropped. Counters cover local
  submissions, timing drops, emptied running queues and failures.
  They exclude transport discards and downstream acoustic gaps.
- At completion, the laptop pairs up to 400,000 submission markers with
  successful software paints by tick. For each match, subtract the
  interval from laptop paint to estimated audio output (submission QPC
  plus device padding) from the same host interval used for live playback.
  No absolute clocks from different PCs are subtracted. Report peak
  absolute offset and maximum absolute change from each route's first
  matched offset. The [offline reference](README.md) uses 20 ms and
  5 ms respectively. Missing paints prevent a complete comparison.
  These estimates include muted submissions and cannot prove actual
  playout, physical A/V synchronization or capture-to-display latency.

For independent qualification, predeclare the workload, timing method,
uncertainty and pass criteria. Exercise each feature and failure separately
before the integrated game and continuous 60-minute reproduction. Record
generic device and driver configuration, duration, observed audio gaps,
drift, picture progress, release behavior, resource trends and teardown.
Keep credentials, endpoint labels, display contents, recordings, private
paths and raw logs out of the handoff. Hardware results remain unverified.

## Device-free reproduction

On Linux, cache the locked Rust dependencies for [output](output/), the
native session and the [fixture runner](../../crates/session/WINDOWS-LAB.md#disposable-verification).
From `output`, run

```sh
cargo fmt --check
cargo clippy --frozen --all-targets -- -D warnings
cargo test --frozen
cargo run --frozen --manifest-path ../../../crates/session/tests/runner/Cargo.toml -- --gameplay
```

The Rust runner creates disposable loopback profiles, builds the synthetic
codec stand-ins and exercises the parser, authenticated transport and
endpoint workers on both sides. It replaces the UI and devices. It checks
48 pictures, audio during refreshes over 120 ms after capture, motion
resuming, mute, local gain, held input during output loss, fresh approval,
muted replacement and cleanup. Unit tests also simulate 390,000 timing
markers in memory. The two older ignored paired trials have a separate
[fixture procedure](README.md#device-free-checks). Windows CI builds and
links the launcher and runs a hidden control-dialog test with no device
or real media session.
