# Live synthetic motion over the paired connection

`stream-io-live-test` runs one explicitly approved trial. The PC generates moving test pictures on demand. The laptop shows them in the [native viewer](../../prototypes/windows-video/decode/README.md). Desktop capture, audio and remote input stay off. There is no media file argument, automatic retry, profile fallback or display change. The [600-picture replay](SETUP-TEST.md) remains separate.

## Verify locally without a GPU

Run in this directory with the [native lab toolchain](WINDOWS-LAB.md) and the locked dependencies already fetched.

```sh
cargo fmt --check
rustfmt --check --edition 2024 tests/owned_pair/live_codec.rs
cargo clippy --frozen --features live-test --all-targets -- -D warnings
cargo clippy --frozen --all-features --all-targets -- -D warnings
cargo test --frozen --features live-test
cargo run --frozen --manifest-path tests/runner/Cargo.toml -- --live-test
cargo run --frozen --manifest-path tests/runner/Cargo.toml
```

The live runner builds disposable Rust codec stand-ins and creates fresh local identities. It uses the real CLI, pipes, process supervisor, policy, TLS 1.3 and close exchange on 127.0.0.1. Only the `loopback-fixture` build accepts `--approve-once <disposable-directory>`, bypasses native dialogs and treats a stdin byte as Stop. This build refuses LAN addresses. The fixtures model codec behavior and timestamps. Their bytes cannot verify H.264 playback, Windows controls or timing.

The cases cover all presets, restore after restart, stale pair metadata, exact pipe bytes, gaps, one and 900 pictures, a 1 MiB unit, paired probes, legacy or mismatched openings, wrong pins, child failure and hangs, truncation, local Disconnect, cancellation and revocation. A disposable authenticated laptop withholds the first reply until the second picture arrives and then sends a reordered acknowledgment. A separate decoder never reads its pipe. Failed attempts must withhold successful completion and preserve the previous choice. The runner checks child-held locks after cleanup.

The slow decoder fixture receives 80 small pictures with gaps in their source ticks. It checks that exactly 16 can arrive before the first receipt. It delays each receipt by 90 ms for over five seconds in total, allowing one more picture at a time. It withholds the last 16 receipts until it receives END and EOF. Other runs stall, return a wrong tick or stop the trial with that window full.

The D3D11 fixtures check the exact decoder command, omission of an uncredited picture, refusal of all-zero receipts, mismatch, early failure and device loss after a full receipt. They verify the default GDI selection after restoring a saved preset and reject changes of presenter on a reviewed retry. They do not exercise a graphics driver.

The unit test `delayed_acks_overlap_with_at_most_two_pictures_in_flight` uses a virtual clock and 900 immediately available pictures. Each acknowledgment arrives independently 40 ms after its send. With no other costs, waiting for each reply takes 36 simulated seconds. The two-picture window takes 18. This isolates sender waiting and omits the generator schedule, codec service times, link capacity, startup and final drain. It cannot predict the outcome of a physical trial.

## Separate owner-approved Windows trial

First follow the [physical handoff](../../docs/operations/physical-test-handoff.md) and [Windows lab enrollment](WINDOWS-LAB.md). Require scope for both devices, this synthetic encoder and viewer, approved private routing and temporary firewall scope. No command here enrolls a device or grants permission. Use a reviewed revision for all three binaries. Keep the executable directories and dependency search paths local, trusted and protected from replacement. A hash pin covers the executable only. Use the approved SHA-256 from the build record and compare the artifact independently. Never derive approval from the file presented at launch.

Build the [encoder](../../prototypes/windows-video/encode/README.md) and [decoder](../../prototypes/windows-video/decode/README.md) with their documented Windows tools. Build this supervisor from this directory on the same revision.

```powershell
cargo build --frozen --release --features live-test --bin stream-io-live-test --target x86_64-pc-windows-msvc
```

Select the approved adapter index on each machine. Use absolute paths on a fixed local drive, without links, junctions or alternate streams. In these PowerShell examples `$trial` is the reviewed supervisor, `$encoder` and `$decoder` are the approved codec executables, and each SHA variable is a 64-digit hexadecimal pin. Use a console with readable diagnostics and drain output. Keep the approved pairing on each machine throughout.

```powershell
# PC first. Approve once and wait for the listener notice.
& $trial host $hostAdapter 'Balanced' $encoder $encoderSha256
# Laptop in a separate console. Confirm the same requested preset.
& $trial laptop $laptopAdapter 'Balanced' $decoder $decoderSha256 --save-working
```

The laptop uses **GDI (reference)** by default. To compare experimental D3D11 presentation, start a separate trial with fresh approval on each machine and the same host command, adapters, pins and preset. Use this laptop command and verify the presenter in the local prompt.

```powershell
& $trial laptop $laptopAdapter 'Balanced' $decoder $decoderSha256 --d3d11
```

Only the synthetic laptop trial accepts `--d3d11`. It changes local presentation only. The host cannot select or detect the presenter through the protocol. `--save-working` still saves only the quality preset. Even with `Saved`, D3D11 requires a new explicit selection. Display sharing, gameplay and replay have no such option.

Each launch asks the local owner before networking. Check the preset, adapter and both lines of the codec SHA-256. Choose **Send test once** on the gaming PC, then **View test once** on the laptop. The PC waits up to 60 seconds for one connection. Both endpoints must match the current enrollment and selected preset in a full pinned TLS 1.3 session. A changed binding blocks codec launch. The decoder starts after the initial authenticated probe arrives. The encoder starts only after the laptop acknowledges that probe. Each trial starts new native processes and rechecks adapter and codec support. No setup result authorizes a later run.

| Exact choice | Requested average bitrate | Tradeoff |
| --- | ---: | --- |
| Balanced | 8,000,000 bps | Medium bandwidth |
| Low Latency | 5,000,000 bps | Less traffic may cost fine detail |
| High Quality | 12,000,000 bps | More room for detail may congest the link |

All choices request the same low-latency option and progressive 1920 × 1080 at 60 Hz. The names express intent. Actual delay, picture quality, hardware use and achieved bitrate require separate evidence. No 1440p mode is offered.

Only the laptop accepts `--save-working`. After a verified decoder receipt, clean exits and authenticated close, it atomically replaces `live.quality` under the policy lock. This record contains a preset tag, pair binding and checksum. It grants no permissions. Omit the flag for experiments. To restore, use `Saved` instead of a preset on the laptop and choose the matching explicit preset on the PC. The laptop prompt shows the resolved choice. A missing, damaged or stale preference fails closed. If support or negotiation fails, check adapter selection and both approved builds, then explicitly retry a saved choice if available.

Press Ctrl+C or Ctrl+Break to stop. After TCP connects, either side can stop during TLS authentication or while waiting for the opening record or its acknowledgment. A connection attempt still in progress can take up to five seconds. Disconnect in the viewer exits the laptop supervisor with code 5 when the local child confirms it. Peer loss alone does not establish a cause. Exit 2 means invalid arguments. Other nonzero exits indicate an incomplete attempt, cancellation, report failure or a separately reported save error. A failure names the observed stage where possible. Do not infer completion of unreported stages. Require exit 0 and matching final summaries on **both** machines. After interruption verify both children, listener and window have stopped before trying again. Unconfirmed cleanup requires manual inspection. Never force a retry by deleting policy or lock files.

In an opted-in D3D11 trial, laptop exit 6 indicates a local presentation failure or unavailable support. Exit 7 indicates confirmed device loss. Neither is inferred from peer loss, invalid media, a timeout or missing receipts. Neither triggers a fallback or saves a preset. Verify teardown, check the laptop adapter and driver, and start a fresh test without `--d3d11` to return to the GDI reference.

For interrupted transfers the console can report `step`, `last` and `limit`. Read these as local observations. For example, `step=ack last=send` means the host sent a packet and is waiting for the oldest picture reply. On the laptop, `step=decoder_write last=receive` means the packet passed framing checks and the decoder pipe delivery step has begun. These steps include local permission checks where applicable. `last=unknown` means no previous transfer step was confirmed. Compare both endpoints before drawing conclusions.

- `encoder_read` waits for a source record. `encoder_drain` checks EOF and child exit.
- `send`, `receive`, `ack` and `reply` cover individual transport operations. A picture reply confirms a decoder pipe write. A GDI paint or DXGI acceptance requires a separate decoder receipt.
- `decoder_write` includes waiting for a free decoder slot before a picture write. A timeout here can mean a missing receipt or a blocked write. The laptop has yet to acknowledge this packet.
- `decoder_drain` covers decoder exit and receipt validation. `drain_ack` waits for the end reply. `close` covers POST through authenticated shutdown.
- `limit=inactivity` indicates a supervised step expired. `total` indicates the shared budget expired. `socket` indicates a socket timeout before a supervised limit was observed. `none` means no timeout was confirmed.

## Optional setup window

Installed and private kits open these controls through the
[verified launcher](FIRST-RUN.md#run-one-motion-test). Home shows the
installed role, checks local pairing and lets you select an adapter
(default 0) before reviewing a motion test. Opening home starts no
listener or trial. Use **Review pairing** to check fingerprints privately
or revoke local approval. These controls are absent from the direct
`--live` commands below.

In the installed hardware app, open **Advanced** to change adapter 0.
Review the generated motion request on both devices. Choose **Start live
test** on the gaming PC first, then on the laptop within 60 seconds.
That action authorizes one local synthetic attempt. **Start retry**
requires another explicit review and decision. Neither action opens a
second approval dialog in the verified hardware home. Both still check
local pairing, the requested setup and the pinned sibling executable.
A failed check stops the attempt. Desktop sharing always needs separate
native approvals. The private kit and the direct window below retain
their additional native test prompt.

Use the same physical handoff, Windows enrollment, approved builds, adapter
indices and independent codec pins as for the console trial. Close other
sessions. On either or both approved devices, build and review the extra
`stream-io-setup-window.exe` using the
[setup window build block](../../prototypes/lan-video-contract/setup-test/README.md#optional-laptop-setup-window).
The live test uses no replay files. Use the reviewed window **in place of**
the local console supervisor. In developer PowerShell, with the variables
defined above and `$window` pointing to the approved setup executable, open
one window on each participating device.

```powershell
# Gaming PC
& $window --live host $hostAdapter $encoder $encoderSha256
# Laptop
& $window --live laptop $laptopAdapter $decoder $decoderSha256
```

1. Opening the window makes no connection. Pick the same preset on both
   devices. On the laptop, **Saved** looks up this pair’s previous choice
   when you start. Check the resolved preset in the native prompt. Decline
   a mismatch. A missing, unsupported or stale choice never falls back.
   Keep **GDI (reference)** or opt in to **D3D11 (experimental)** on the
   laptop. Confirm this choice in both the review and the native prompt.
2. Select **Review test**. For a new laptop preset, optionally check the
   box to save only on success. Choosing **Start live test** or **Start
   retry** confirms that you completed the checks and have permission.
   Approve the separate local prompt on the gaming PC first.
   Start on the laptop during the 60-second listening window and approve
   there too. No permission carries over. Watch for colored bars and a moving
   counter in the separate laptop player.
3. **Stop test** or closing the controls requests cancellation. Decline
   any pending local prompt so the worker can finish. Escape in the
   player disconnects. Wait for the result, stop the other side and
   confirm both programs and the listener have closed. A Stop arriving
   before Start blocks this window. Unconfirmed cleanup blocks retries
   and requires manual inspection. Never use a fresh window to bypass it.
4. Compare both final results. The window receives aggregate results only
   after the local worker finishes. An interrupted stage identifies where
   the attempt stopped. Its root cause and unreported stages may be
   unknown. **Back to presets** clears the report. **Review saved choice**
   also clears it and still requires explicit confirmation and a new trial.
   Reviewed retries keep the selected presenter. After a D3D11 failure or
   device loss, return to presets for a new test with fresh approvals.

The laptop reports the visible size checked by the decoder and counts
at most one successful GDI paint or accepted DXGI submission per verified
picture. The payload and presentation rates divide by the laptop interval between receiving the
opening and post-drain probes, including startup, waits and decoder exit.
The payload numerator includes compressed picture bytes only. Unknown
intervals produce no rate. The gaming PC can show the laptop’s acknowledgment
but receives no local presentation counts. These rates cannot establish display
refresh, encoder configuration, hardware acceleration or physical latency.
Use the console trial for a separate, explicitly approved numeric timing run.

Both setup windows use the authenticated picture probes for the same
nearest-rank p95 measurements from `Report::network_metrics()`. They exclude
the opening, drain and closing probes.

- Picture exchange covers the host's send through reading the acknowledgment
  for that picture. It includes transfer, decoder pipe delivery and any
  host delay before reading the reply. It cannot isolate LAN round-trip time.
- Decoder handoff covers laptop receipt after framing through the start of
  the acknowledgment. It includes capacity waits and the decoder pipe write.
- Send and arrival gaps use consecutive host send starts and consecutive
  laptop read completions respectively. A delayed handoff can stall the
  next read. A single picture has no gap sample.
- Jitter measures how much the spacing of consecutive pictures changed
  between sending and receiving. For each adjacent pair, convert the host
  send interval and laptop receive interval to microseconds using their own
  clocks, then take the absolute difference. A single picture has no jitter
  sample.

Each device separately samples its own TCP socket before the opening probe
and after the final probe completes. `Report::tcp_rtt_us` uses only the
final Windows TCP round-trip estimate. A missing or zero estimate leaves
it unknown. `Report::retransmitted_bytes` gives the
increase in outgoing retransmitted bytes. Missing samples or a decreasing
counter leave this result unavailable. TCP does not provide a packet loss
percentage here. Zero retransmitted bytes cannot prove that no packets were lost.

Only native code handles paths, pins and pairing credentials. The
hardware home uses `Request::run_home_motion` for the reviewed synthetic
Start action. The separate `run_reviewed` entry retains its native prompt.
The isolated WebView can send fixed, empty-body actions. It receives
no raw probes, pictures or credentials. Only home mode adds local pairing
status, pairing management and adapter choices (0–15). Native code rechecks
current approval before the test. The original replay
command remains separate. See the [headless checks](../../apps/laptop/README.md#test-an-approved-windows-pair).

## Protocol and limits

- Synthetic v2 opening records `L205`, `L208` and `L212` bind the requested preset to the new random session ID. Update both peers together. Earlier trial versions fail before codec launch. The existing saved preference format stays valid. The ordinary session, pinned replay and other presets cannot acknowledge a different opening. Only the reviewed `video-encode.exe --live-synthetic <index> --preset <name>` and `video-decode.exe --live-synthetic <index>` (or explicitly selected `video-decode.exe --live-synthetic-d3d11 <index>`) commands can run. No shell is involved. The supervisor hashes a regular executable of at most 128 MiB and retains its deny-write, deny-delete handle on Windows.
- Each `FRM2` request carries one binary pipe record, with unsigned big-endian fields. `SIO1` precedes tick (u32), requested bps (u32), absolute host source and encoded QPC microseconds (two u64), length (u32) and 1–1,048,576 bytes of Annex B H.264. The first tick is zero, later ticks strictly increase through at most 899. PTS in 100 ns units is `floor(tick * 10000000 / 60)`. Both endpoints screen the envelope and require SPS/PPS before the first IDR. Codec validation, picture identity and rendering remain native responsibilities. `END1` and the matching nonzero u32 count require pipe EOF and encoder success.
- The host can have two synthetic pictures awaiting acknowledgment. The Rust endpoints retain one bounded payload each plus numeric rows. The laptop acknowledges each decoder pipe write in order. The host checks for replies while waiting for the next encoded picture. With two outstanding it must read and validate the oldest acknowledgment before sending again. It consumes the last picture reply before encoder EOF and sends END only after the drain. Display sharing and gameplay retain their one-picture limit.
- The laptop allows up to 16 synthetic pictures submitted to the decoder without matching decoder receipts, including pictures buffered in the OS pipe. Each ordered receipt with valid fields and the expected tick releases one slot, even for a zero presentation marker. The laptop forwards END without waiting for a slot so the decoder can drain its final pictures. The encoder can skip obsolete source ticks under backpressure. Discarding an arbitrary dependent access unit could break later pictures, so broken framing or stalled delivery ends the trial. A permit check covers each send and local delivery. Stop and revocation cannot recall in-flight work.
- The supervisor owns one reviewed leaf child. A separate I/O worker and concurrent bounded decoder receipt reader let the supervisor monitor cancellation and stalls. After consent the startup budget is 20 seconds plus the host listen allowance. Transfer and close share 30 seconds. Each blocking transfer stage has up to five seconds. Cleanup polls for confirmed process exit and worker completion for up to two seconds. Local dialogs, OS process creation, storage operations and final console output depend on the trusted machine. A lost peer during a blocking pipe operation can take until the stage deadline to detect.
- Decoder stdout must have one ordered receipt per delivered tick and an exact `DONE count` with EOF. The reference decoder emits `FRAME tick decoded_us present_us`. Only the synthetic D3D11 decoder emits `GPU tick decoded_us present_us reason`. A positive `present_us` requires `accepted`. Zero requires one of the six miss reasons below. The D3D11 decoder alone must send one [STATS line](../../prototypes/windows-video/decode/README.md#pipe-contract) after the last picture and before `DONE`. Use the matching decoder build on the laptop. A wrong receipt type, missing reason or inconsistent marker ends the test. The receipts stay local and leave the LAN protocol unchanged. The supervisor requires at least one nonzero marker and exit 0 before acknowledging the end. `POST`, `LAST`, the native `CLOS`/`DONE` exchange, TLS close alerts and TCP EOF complete the trial. A successful pipe write alone never completes it.

## Read the timing report

One process invocation is one stream epoch. Retain the numeric report with its run manifest privately. Discard credentials, identifiers, terminal transcripts and media. Native Rust callers can use `live::Request::run` on a dedicated worker with a fast cancellation predicate and consume the typed `Report` or `Failure`. The [setup window](#optional-setup-window) reduces this to fixed status labels and aggregate measurements.

The report gives each machine's QPC frequency, then `probe n h1 c2 c3 h4` in raw ticks. Probe zero precedes encoding. Each picture has one numbered probe, followed by the end and post-drain probes. The host samples h1 before writing and h4 after reading the acknowledgment. The laptop samples c2 after receipt and framing checks, then c3 before acknowledgment. All messages carry the session ID. Replies echo the sequence with the laptop frequency, c2 and c3. The two reports can be compared without retaining session IDs.

A probe header carries the sequence, clock frequency, h1 and a closing stamp. PRE and the first picture use zero for that stamp. Each later `FRM2`, including END, carries the h4 from two records earlier. END appends the last picture h4 after its eight-byte pipe record. POST carries the END h4. `LAST` supplies the POST h4. Each stamp is a big-endian u64. Adjacent picture probes may overlap. Both h1 and h4 must remain independently ordered and each reply must precede the send two pictures ahead. PRE, END and POST remain serialized.

Each `frame` row carries probe number, original tick, payload bytes, source, encoded, decoded, presentation marker and lower/upper source-to-marker diagnostics. Times after the byte count are absolute QPC microseconds in each event's local domain, except the final two elapsed bounds. A dash means unavailable. Missing source ticks use the fixed 900-tick workload. The longest marker gap covers consecutive credited pictures only. Inspect the full rows for omissions and edge gaps.

Read the laptop's `presenter` and `marker` fields before comparing runs. The Rust fields `Frame::paint_us` and `Report::source_to_paint_us` follow the same distinction using `Report::presenter`.

For **display sharing**, `captures` counts distinct acquisition timestamps among received pictures. `refreshes` counts later pictures with the same timestamp and a new tick. The laptop splits credited paints into `local_capture_paints` and `local_refresh_paints`. Picture totals, skipped ticks, exchange, decode and paint cadence cover all pictures. Only the first picture per acquisition enters `source_to_encoded` and source-to-paint diagnostics, including the `emitted` denominator. Refreshes have no latency bounds and cannot replace a missing first paint. Synthetic diagnostics retain per-picture timing.

- `presenter=gdi marker=software_paint` credits a successful reference paint. The count is `local_software_paints`.
- `presenter=d3d11 marker=dxgi_accept` credits a new picture only after DXGI accepts the submission. `local_dxgi_accepts` excludes redraws and uncredited pictures. `withheld_dxgi_accepts` counts decoded pictures without a marker. `dxgi_accepts_per_s`, `dxgi_accept_gap_p95_us`, `stage=decoded_to_dxgi_accept` and `source_to_dxgi_accept` all end at acceptance. Neither marker confirms scanout. The supervisor suppresses child stderr. Actual GPU queue depth and per-picture hardware attribution remain unknown.

For a completed synthetic run, compare these [diagnostics](../../docs/measurement/d3d11-player.md#check-the-connection).
A dash means unavailable.

- Both PCs report `picture_samples`, `exchange_p95_us`, `handoff_p95_us`,
  `send_gap_p95_us`, `arrival_gap_p95_us` and `jitter_p95_us` from the
  same probes. `local_tcp_rtt_us` and `local_retransmitted_bytes` are
  local to each socket.
- `Report::engine_activity` uses Windows GPU Engine counters for the
  spawned codec process. `local_engine` is VideoEncode on the gaming PC
  and VideoDecode on the laptop. `engine_active` counts intervals with
  positive activity among `engine_samples` valid intervals. Missing
  observations are distinct from zero active intervals.
- Only D3D11 laptop runs provide `Report::presentation_stats`.
  `gpu_wait_p95_us` includes immediate polls. `gpu_expired` and
  `gpu_wake_limit` are subsets of readiness misses. Compare
  `dxgi_observed` with `local_dxgi_accepts` for video present matches.
  `dxgi_gap_p95_refreshes` covers `dxgi_intervals` valid refresh counter
  gaps. Zero intervals leave the percentile unavailable.

Only a successful D3D11 test on the laptop includes `Report::gpu_misses`. The console prints these counts even when all are zero. Their sum equals `withheld_dxgi_accepts`. Skipped source ticks and redraws never contribute.

| Reason | Console field | Local observation |
| --- | --- | --- |
| `readiness` | `gpu_miss_readiness` | The swap chain was still unavailable when its readiness wait ended. |
| `busy` | `gpu_miss_busy` | The submission returned `DXGI_ERROR_WAS_STILL_DRAWING`. |
| `occluded` | `gpu_miss_occluded` | DXGI reported occlusion. |
| `hidden` | `gpu_miss_hidden` | The player was hidden, minimized or waiting for a fresh picture after restore. |
| `superseded` | `gpu_miss_superseded` | The picture was stale or a newer picture took priority. |
| `other` | `gpu_miss_other` | The decoder withheld credit for another reason. |

The optional software interval uses the last c3 whose h4 precedes source and the first c2 whose h1 follows source, requiring more than two microseconds of host separation. It brackets the start on the laptop's monotonic timeline. The calculation pads both sides by two microseconds for conversion and floors the lower elapsed endpoint at zero. It assumes continuous counters and sufficiently small read errors. It has no calibrated error budget or holdout qualification. Mocked codec runs suppress the interval. These observations cannot establish scanout, capture latency, an achieved frame rate or the p95 target. Follow the [measurement protocol](../../docs/measurement/001-capture-to-presentation.md) separately.
