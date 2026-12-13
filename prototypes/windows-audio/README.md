# Synthetic audio clock

This offline Rust reference exercises the first step of [#81](https://github.com/lhajoosten/stream-io/issues/81).
It uses generated mono PCM and an in-memory sink. It opens no devices or
network connections, records nothing and changes no OS settings.

## Proposed limits for the simulation

Use 30 seconds of 48 kHz signed 16-bit PCM, 480 samples per callback.
Require all 1,440,000 samples in sequence with the expected local level,
no underruns or overruns, and all 1,800 synthetic video markers at 60 Hz
starting at zero. At each marker take the audio media timestamp of the
sample reaching the sink minus the video media timestamp. Positive means
audio leads. Both media timestamps use 48 kHz ticks with a common origin.
Require every absolute offset ≤960 ticks (20 ms) and every absolute change
from the first offset ≤240 ticks (5 ms). The first limit permits roughly one
video interval. The second catches accumulating error within that interval.
These are proposed fixture limits only.

The sink runs 100 ppm fast. At marker n it samples position
`floor(n × 800 × 1.0001)` in the output stream. This model has less than one
tick of truncation and no real scheduling jitter, device latency, display
latency or clock calibration error. A muted callback still advances time.

## Reproduce

From `prototypes/windows-audio` with Rust 1.100.1, run

```sh
cargo fmt --check
cargo clippy --locked --offline --all-targets -- -D warnings
cargo test --locked --offline
cargo run --locked --offline --quiet
```

The executable exits unsuccessfully on an error or failed limit. It generates
a 375 Hz triangle, queues up to two blocks ahead and checks every output
sample and timestamp against the expected timeline. Playback starts muted.
It switches to full volume at 1 s, half at 15 s and mute again at 29 s.
Mismatches count affected samples once each. The report includes signed first
and last offsets, peak absolute offset, peak drift and queue counters. Tests inject
sample corruption, rate error, queue pressure and output faults.

## Playout contract

A single caller owns `Playout`. A new session requires explicit synthetic
approval and output selection. Local mute and volume apply at render time.
`state()` exposes host disabled, no output, running, playback failure and
disconnect. Read `muted()` separately. No output or a playback failure
clears the queue and requires explicit `resume_at` on a selected output at
the current media position. Disconnect is terminal. A reconnect needs a
fresh instance and approval.

Push ordered blocks aligned to the selected starting timestamp. Late,
duplicate, out-of-order and misaligned blocks are rejected. The queue holds
at most four slots (40 ms). An arrival beyond that window is dropped and
counted as an overrun. Each missing slot inserts one block of silence and
counts one underrun. Video has its own schedule and never waits on audio.

## Remaining verification

For #81, integrate only after separate authorization and a working video
session. Bind audio permission to the current authenticated session. Check
actual playback, presentation timing, synchronization uncertainty, dropouts,
video continuity and teardown independently on approved Windows devices.
Synthetic timestamps cannot establish audibility or physical A/V sync.

For [#158](https://github.com/lhajoosten/stream-io/issues/158), the separate
[paired trial](#paired-audio-trial) now saves local settings. Check reconnect,
output replacement and disconnect during switching. Confirm mute before the
first sample, no automatic speaker fallback and unchanged host settings.
This fixture has no persistence, capture, microphone or hardware routing.

## Optional Windows output trial

[#193](https://github.com/lhajoosten/stream-io/issues/193) adds a separate
[output](output/) package. The offline commands above stay device-free.
The local mode sends generated PCM to a real Windows render endpoint only after
local approval and selection. In that mode there is no capture, microphone access, host,
network, input hook, stored preference or system volume change.

### Build and test without using a device

From `prototypes/windows-audio/output` with Rust 1.100.1 on x64 Windows, run

```sh
cargo fmt --check
cargo build --locked
cargo clippy --locked --offline --all-targets -- -D warnings
cargo test --locked --offline --bin stream-io-audio-output
```

Use an x64 Visual Studio developer shell as in the [native session build](../../crates/session/WINDOWS-LAB.md#windows-builds).
The Windows build fetches the locked Microsoft `windows` bindings (0.62.2,
MIT or Apache-2.0) for COM, console cancellation and WASAPI. The dependency
is Windows-only. The output package also links the local native-session crate
with its setup-test feature for the paired modes below. This reuses the
existing rustls, webpki and ring versions and requires the C build tools for
ring. The generated Windows interfaces own COM references and property
values. The lockfile pins transitive dependencies. CI links the executable
and runs only unit tests with synthetic endpoint labels, a mock sink and
simulated time. These check selection, PCM levels, loss, cancellation,
timeout, starvation, teardown and manual reselection with reordered lists.
On Linux the same unit tests run with
`cargo test --locked`. With the MSVC Rust target installed, check the Windows
code using `cargo check --locked --all-targets --target x86_64-pc-windows-msvc`.

### Manual procedure for a separately approved owner

Only the owner should do this, on an approved Windows PC in a private local
console. Avoid recording the console or sharing endpoint names. Confirm safe
listening conditions first. A digital level limit cannot ensure safe acoustic
volume. Do not proceed if the intended output is unclear.

1. Build as above. From the output package, start a single trial using
   `cargo run --locked --offline -- --owner-approved`. Redirected input or
   output and environments with `CI` set are refused.
2. Review the numbered list of active render endpoints. Enter `q` to quit
   before opening a stream. To verify silence first, enter `N mute`, replacing
   N with the number beside the intended output. Missing, invalid or duplicate
   names prevent selecting that output. Each launch requires a fresh selection.
3. Only when ready for sound, repeat with `N level 1`. Levels 1 through 5
   apply 1–5% gain to the generated ±10,000 signal. The digital peak is at
   most 500 of 32,767 (about −36 dBFS). Press Ctrl+C to cancel playback.
   Cancellation, output loss and errors exit unsuccessfully without retrying
   or choosing another endpoint. If needed, review the output list again on
   a fresh run.
4. Check silence when muted, sound on the chosen output only, immediate
   silence after teardown, unchanged settings and a clean second launch.
   Record the revision, OS and driver versions, generic output type, mode,
   result and any audible gaps privately without device names or IDs.

### Optional manual output change or recovery

To try one manual change for [#158](https://github.com/lhajoosten/stream-io/issues/158)
under the same private console and owner safeguards, use
`cargo run --locked --offline -- --owner-approved --allow-reselection`.
Select the initial output as above. Start with mute.

1. Wait until the first stream has drained or reported output loss. The
   prompt appears only after Stop, Reset, stream release and cancellation
   handler removal succeed. Windows may reject cleanup on an invalidated
   device. In that case the trial ends. An opening failure, cancellation,
   timeout or other playback error also ends the trial.
2. Enter `q` to finish with the first result, or `reselect` to list active
   outputs again. No output opens automatically. Review the new list before
   typing. Numbers can change, and the app keeps no previous name or ID.
3. Choose a unique output from the new list. The prompt shows a fresh
   eight-character code to guard against queued commands. Type that code
   exactly in place of CODE and use the new output number for N. Enter
   `CODE N mute` for silence. Only if the first trial used sound and another
   tone is safe, enter `CODE N level G` with the same gain G to approve it.
   The second trial starts from silence. A missing or incorrect code,
   a different gain, an incomplete selection or `q` ends the run without
   opening another stream. There is no third attempt, even on loss.

Check the first output falls silent before reselection and only the newly
chosen output plays. Success reports a drained and closed final stream.
Record any earlier loss separately. This fixture does not monitor default
output changes or switch devices during playback.

### Stream limits and evidence

The trial reuses `Playout` with a 500 Hz sine in 48 kHz, 16-bit stereo PCM.
It queues at most 50 ms including a muted prefill, with 100 ms of silence
before and after a 600 ms tone with 10 ms fades. Shared WASAPI may convert
to the endpoint mix format. The app requests a nonpersistent stream, rejects
a buffer below 50 ms and fails on unexpected starvation. It polls padding
and checks for cancellation and a two-second deadline between calls from
stream opening through draining. The [playback clock guard](#bounds-state-and-recovery)
applies to local and paired output. Blocking OS calls and device latency can
extend wall time. The app attempts Stop and Reset and releases the stream on
exit. See Microsoft's [render loop](https://learn.microsoft.com/windows/win32/coreaudio/rendering-a-stream)
and [shared initialization contract](https://learn.microsoft.com/windows/win32/api/audioclient/nf-audioclient-iaudioclient-initialize).

A successful exit means the shared stream drained and closed. Audibility,
physical routing, device loss, latency and A/V synchronization remain
unverified without approved hardware runs. Local rendering alone cannot establish
authenticated delivery or grant permission to enable it.

## Paired audio trial

The output executable also supports a single **audio-only** session for
[#81](https://github.com/lhajoosten/stream-io/issues/81) and
[#158](https://github.com/lhajoosten/stream-io/issues/158). Audio is off
unless both owners start matching modes. The regular host, laptop, video
and setup protocols do not start an audio listener, capture or render.
Use the enrolled test port exclusively for this trial. Do not start it
against a waiting video or normal host. A mismatched attempt can consume
the one-shot listener. This command handles audio only. It cannot stop,
pause or restart a video process. Integrating audio into a live video session
still requires independent approval, routing and timing work.

### Device-free checks

On Linux with Rust 1.100.1, fetch the locked dependencies for the output
package, native session and [fixture runner](../../crates/session/WINDOWS-LAB.md#disposable-verification).
Run these checks from the output package.

```sh
cargo fmt --check
cargo clippy --frozen --all-targets -- -D warnings
cargo test --frozen
cd ../../../crates/session
cargo fmt --check
cargo clippy --frozen --all-targets --features loopback-fixture -- -D warnings
cargo test --frozen --lib --features loopback-fixture audio_trial
cargo run --frozen --manifest-path tests/runner/Cargo.toml -- --audio
```

The Rust runner creates temporary certificates and profiles. Its build
allows only 127.0.0.1. Tests send deterministic PCM with pinned mutual TLS,
exercise mismatched openings and pins, revoke either peer during a synthetic
capture callback, stop mid-transfer, simulate capture loss and a stalled
client, and check storage failure. Output unit tests use mocks for WASAPI,
including fragmented capture packets, mute, disconnect and loss. They do
not establish Windows device behavior.

For an additional Linux integration check, generate the [pinned synthetic
video fixture](../windows-video/fixture-gen/README.md#build-generate-and-verify)
first. From the output package, with `$build/first` pointing to that bundle, run

```sh
cargo run --frozen --manifest-path ../../../crates/session/tests/runner/Cargo.toml -- --paired-output "$build/first"
```

This uses two temporary pairs on different loopback ports. One transfers
all 60 authenticated video pictures to a test sink. The other transfers
tone blocks through the paired receiver, playout clock and a mock output.
The check removes the first output, requires video progress after audio
teardown, starts a new audio grant and checks silence on the replacement
despite an earlier failed settings write. A second case revokes enrollment
before the replacement connection. Only Unix test builds of the output
package add the native session's loopback fixture feature. This check covers
independent transfers with simulated device time. It cannot establish
video presentation, shared live-session behavior or physical A/V sync.

### Owner-operated pair only

Require [physical approval and preflight](../../docs/operations/physical-test-handoff.md)
and [approved enrollment on both machines](../../crates/session/WINDOWS-LAB.md).
Use the output package in private interactive Windows consoles, with no
redirection or CI. Use only a designated private profile directory for each
role. No address argument, automatic firewall rule, device permission
change or retry is provided. Keep all profile paths, endpoint information,
keys and session data private. Use safe listening conditions.

1. For the generated tone, from the output package on the gaming PC run
   `cargo run --locked --offline -- --owner-approved --send-tone HOST_PROFILE`.
   Substitute the enrolled host directory. The listener accepts one attempt
   in 30 seconds. This mode never opens a capture endpoint.
2. On the laptop run
   `cargo run --locked --offline -- --owner-approved --receive-tone LAPTOP_PROFILE`.
   Substitute its own enrolled directory. Review the current render list
   and enter `CODE N mute`, using the new prompt code and unique output
   number. Confirm silence and successful closure first. Enter `q` instead
   to cancel. Press Ctrl+C to stop during the trial.
3. For each repeat, restart both roles and review the new list. When safe,
   `CODE N level 1` through `CODE N level 5` select an audible local gain.
   `CODE N mute` preserves the level, `CODE N unmute` enables that level, and
   `CODE N saved` explicitly applies the displayed mute and gain. This can
   be audible. No setting alone authorizes connection, capture or sound.
4. Only after independent synthetic checks on the approved pair and
   **additional explicit system playback approval**, use the matching
   `--share-system-playback HOST_PROFILE` and
   `--receive-system-playback LAPTOP_PROFILE` flags in place of the two tone
   flags. Keep `--owner-approved`. On the host, inspect the render endpoint
   list and type `CODE share N` to approve one output before the listener
   opens. The laptop must independently choose its own endpoint again.

**Sharing includes every application playing through the chosen host
output**, including notifications and any monitored inputs mixed there.
Use only known nonprivate test material. Close private applications and
disable any monitoring outside the trial beforehand, or skip sharing.
The app selects only active render devices and requests shared WASAPI
loopback on that exact endpoint. It never opens a microphone, records to
a file or changes Windows volume. Laptop mute affects rendering only.

### Changing headphones during the paired trial

On the laptop only, append `--allow-reselection` to an approved receive
command. For a tone, use

```sh
cargo run --locked --offline -- --owner-approved --receive-tone LAPTOP_PROFILE --allow-reselection
```

1. Start with `CODE N mute`. After the first stream drains or the selected
   output is lost, the app closes the audio connection and releases the
   endpoint. The prompt requires confirmed cleanup. Cancellation, transfer
   errors, playback failure and uncertain cleanup end the run. Some unplugged
   devices reject Stop or Reset. Check the output before starting over.
2. Enter `q` to finish or `reselect` for one more trial. Connect the new
   headphones first. Review the refreshed list and the current local level.
   Output numbers can change. No audio connection or capture remains open
   on the laptop while it waits for a decision.
3. The host owner must start a **fresh matching trial** on the same pair.
   System playback requires a new host endpoint confirmation and the same
   privacy checks each time. The previous grant cannot resume or replay.
4. Type the new prompt code and number as `CODE N keep` to keep the current
   mute and gain, or `CODE N mute` for silence. Keeping an audible setting
   permits sound on the newly selected device. The setting comes from this
   run even when saving failed. No command can increase gain or unmute on
   reselection. To do so, start a new run. An invalid choice, changed
   enrollment, disconnect or second loss ends the trial without fallback.

### Bounds, state and recovery

- Each launch authorizes a fresh full TLS 1.3 exchange with enrolled pins,
  IP checks, a random session identifier and a distinct opening for tone
  (`AT01`) or system playback (`AS01`). One pull requests one fixed 480-sample
  mono block, identified by session and sequential 48 kHz sample position.
  Every tone sample must match the deterministic generator. System audio
  uses 48 kHz stereo i16 capture, averaged to mono, scaled to a peak of
  10,000, faded and limited by the same local 1–5% gain as the tone.
- The host opens the loopback service only after an authenticated pull and
  starts it for the first content block. At most 60 content blocks (600 ms)
  cross the connection, surrounded by 100 ms of silence on either side.
  Native capture may run longer during stalls. The host retains at most one
  native packet (2,400 frames) plus the current block. It aborts on a
  missing block after 40 ms, packet overflow, midstream discontinuity or
  unsupported conversion. No alternative device or format is tried.
- The media exchange has a three-second deadline. Allow one second for
  first-block initialization and 250 ms per subsequent exchange. Session
  opening and closing have separate native-session deadlines. OS calls
  may extend elapsed time. Each peer rechecks authorization per block,
  including after capture or network read, and fails closed on contention.
  One block in flight and up to 50 ms queued locally cannot be recalled.
- Each fresh grant starts at media tick zero. Playback requires the exact
  authenticated 48 kHz sample position of every consecutive 10 ms block.
  The laptop checks elapsed time again after each pull and rejects a block
  that has already reached its presentation deadline. While playback is
  queued it compares submitted samples minus device padding to the local
  monotonic clock from stream start. A discrepancy over 960 ticks (20 ms)
  ends playback, including while muted. This guard allows for device
  scheduling in bursts. It does not measure video or acoustic latency.
- The laptop writes just a version, mute and gain to `audio.level` in its
  owner-only profile, via a new `audio.next` and atomic rename. It saves
  the explicit choice before connecting, even if the host is unavailable.
  The initial selection is muted at level 1. Unreadable settings default
  to muted. The app reports failed saves and keeps the selected values
  in memory. An older saved setting may still apply on relaunch. Check
  the displayed setting every time. Routes and authorizations never persist.
- The laptop reports the authenticated source separately from local mute.
  Host system playback sharing stays off for a tone. An unavailable session
  can mean host audio is off, a mismatch, a network problem or lost
  authorization. Check the pairing and restart matching trials. For missing
  output, reconnect it and select it explicitly. For a timing fault, check
  network and output delays. For other playback failures check format and
  driver support. Loss, cancellation and errors never select speakers
  automatically or send a command to video.

On approved devices verify mute before first sound, saved gain on relaunch,
reordered or removed headphones, disconnect, resource release and unchanged
system levels. Report generic settings and results only. Physical isolation,
audio continuity alongside video, actual A/V offset, drift and audibility
remain open. The simulation thresholds above do not qualify this trial.
