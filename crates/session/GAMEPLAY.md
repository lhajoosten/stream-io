# Optional channels during a display share

The Rust `live::Share::run_gameplay` entry point adds optional host playback
audio and an owned input pad to a [display share](SHARE.md) for
[#273](https://github.com/lhajoosten/stream-io/issues/273). Every session
**starts view-only**. The pad moves a small fixture target and tracks two
buttons. It has no OS input callback and cannot control a game, another
application or an elevated window. Audio can include **all sound on the
selected host playback output**, including private calls and notifications.

This API does not authorize hardware access. For any separately authorized
Windows run, follow the [physical handoff](../../docs/operations/physical-test-handoff.md)
and the display safeguards first. Keep both owners present and the stop
controls visible. Use only a reviewed launcher with a local control surface
and approved playback endpoints. The ordinary `stream-io-share` executable
remains view-only. A preference, previous grant or paired identity alone
cannot start either channel.

## Launcher contract

1. Build with `live-test`. On each device construct a fresh
   `gameplay::Session::new(role)` and pass the single session to
   `share.run_gameplay(length, session, cancel)` on a dedicated worker.
   The endpoint must match that role. The native review shows the peer,
   codec digest, duration, display action and optional channel scope.
   Cancel is the default. The review expires after 60 seconds. The host
   separately confirms the display after authentication.
2. Keep the paired `Handle` on the local control surface. Call `poll()`
   at least once per second to refresh the UI. Workers use `status()`
   without extending that heartbeat. Display actual `local_audio`,
   `peer_audio`, `audio` and corresponding input flags. Only `audio` and
   `input` indicate active channels. The tick and round-trip estimate
   describe transport and decoder pipe delivery. Neither measures display
   latency. `Phase::Live` requires a validated video frame.
3. For each optional channel require a separate local decision on **both**
   devices. Set `set_audio(true)` only for an explicitly selected playback
   route and `set_input(true)` only for the pad. Never auto-enable either.
   On revocation, stale traffic or a lost endpoint, clear the affected grant
   and discard outstanding work. Wait for fresh approvals on both sides.
   Never fall back to another output. The endpoint must apply local mute
   and volume before rendering the first sample, preserve mute across
   replacement and stop the route when `audio_epoch` changes.
4. Only the laptop's focused pad sends `PadEvent` values. Map only points
   inside the visible image to pixels with x in 0–1919 and y in 0–1079.
   Do not send clicks used to focus the pad or operate local controls.
   Send `Blur` on focus change and `PointerLeft` on exit or capture loss.
   Either purges pending actions, clears the pointer and releases both holds.
   A new `Focus` is required. The host observes the release at the next
   validated reply or loses the grant on timeout.
5. On Disconnect or local UI failure call `stop()`. Stop and join all
   endpoint workers, clear the picture and confirm cleanup. Inspect
   `Handle::reason()` after the transport returns. `HostStopped` requires
   a complete authenticated stop record for this session. `Revoked`
   identifies a locally confirmed revoked pairing. `Timeout` indicates a
   deadline. Otherwise retain the returned result, including local Cancel,
   viewer Disconnect or unconfirmed cleanup. Unexpected loss alone does
   not identify a remote cause. A new connection always needs new review.

## Wire and bounds

The same full, mutually pinned TLS 1.3 connection carries every frame and
both optional channels. `PLY1` selects 15 seconds and `PLY2` selects up to
65 minutes. Neither can open a view-only `DSP1` or `DSP2` session. Display
ownership, hash checks, listener, codec processes, frame and transfer caps,
and the `share.active` fence follow the [display contract](SHARE.md).

Each nonterminal `FRM1` has a `GPA1` extension after the encoded video.
Its challenge binds the session ID, tick, source timestamp, fresh 128-bit
nonce and both parties' channel generations. Each `RCV1` reply carries a
`GPI1` extension echoing that exact challenge. Only one frame can be
outstanding. Generations advance with grant changes, including two changes
between frames. Both peers validate bounds before consuming variable data.
Enrollment permits guard writes and local application of received data.
Malformed peer messages fail the session. A local audio error disables
only audio. No retry, additional socket, saved credentials or grants are
introduced by this extension.

- At most eight 10 ms blocks per packet and eight queued at either end.
  Mono 48 kHz signed 16-bit samples have absolute value at most 10,000.
  The first block in each activation starts at sample zero. Later positions
  increment by 480. `push_timed_audio_at` supplies the host first-sample
  QPC timestamp in microseconds. `pull_audio_at` also provides the associated
  video tick, host source timestamp and local video receipt marker.
  The 120 ms age bound runs from host queue admission through laptop
  dequeue, conservatively including the interval since the preceding
  reply. It excludes device and downstream presentation time.
- The latest pointer position is coalesced. At most 16 button or direction
  transitions can queue per frame. Overflow revokes input instead of
  dropping a release. The host rejects a batch at 250 ms of combined local
  queue age and challenge elapsed time. A stalled exchange at 250 ms or a
  UI heartbeat missing for two seconds withdraws local grants.
- At a complete frame boundary the host can make one best-effort,
  nonblocking `STOP` write under a current permit. Loss during an in-flight
  packet can prevent its delivery. A blocked connect can still take up to
  five seconds. Never interpret a plain socket close as that record.

## Device-free checks

Run in this directory with the [pinned toolchain](WINDOWS-LAB.md) and
locked dependencies available.

```sh
cargo fmt --check
cargo clippy --frozen --all-features --all-targets -- -D warnings
cargo test --frozen --features live-test
cargo run --frozen --manifest-path tests/runner/Cargo.toml -- --live-test
```

The Rust runner creates disposable loopback credentials and stand-in
codecs. The gameplay cases use two processes, scripted local controls,
synthetic audio and 48 generated pictures. They exercise both duration
openings, mismatches, cancellation, focus release, independent revocation,
audio loss with continuing video, authenticated host Stop and stalled
delivery. The long case jumps to the final permitted tick. It does not
run for 65 minutes. The [audio reference limits](../../prototypes/windows-audio/README.md)
are 20 ms absolute offset and 5 ms drift. These synthetic checks cannot
establish device routing, audibility, physical synchronization, keyboard
reachability, LAN performance, gameplay control or endurance.
