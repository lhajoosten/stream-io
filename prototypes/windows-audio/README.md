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

For [#158](https://github.com/lhajoosten/stream-io/issues/158), add local
preference storage and UI separately. Test unavailable storage, reconnect,
output replacement and disconnect during switching. Confirm mute before the
first sample, no automatic speaker fallback and unchanged host settings.
This fixture has no persistence, capture, microphone or hardware routing.

## Optional Windows output trial

[#193](https://github.com/lhajoosten/stream-io/issues/193) adds a separate
[output](output/) package. The offline commands above stay device-free.
This trial sends generated PCM to a real Windows render endpoint only after
local approval and selection. There is no capture, microphone access, host,
network, input hook, stored preference or system volume change.

### Build and test without using a device

From `prototypes/windows-audio/output` with Rust 1.100.1 on x64 Windows, run

```sh
cargo fmt --check
cargo build --locked
cargo clippy --locked --offline --all-targets -- -D warnings
cargo test --locked --offline --bin stream-io-audio-output
```

The Windows build fetches the locked Microsoft `windows` bindings (0.62.2,
MIT or Apache-2.0) for COM, console cancellation and WASAPI. The dependency
is Windows-only. Its generated interfaces own COM references and property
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
stream opening through draining. Blocking OS calls and device latency can
extend wall time. The app attempts Stop and Reset and releases the stream on
exit. See Microsoft's [render loop](https://learn.microsoft.com/windows/win32/coreaudio/rendering-a-stream)
and [shared initialization contract](https://learn.microsoft.com/windows/win32/api/audioclient/nf-audioclient-iaudioclient-initialize).

A successful exit means the shared stream drained and closed. Audibility,
physical routing, device loss, latency and A/V synchronization remain
unverified without approved hardware runs. This trial provides no evidence
of authenticated session audio or permission to enable it.
