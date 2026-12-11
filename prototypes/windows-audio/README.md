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
