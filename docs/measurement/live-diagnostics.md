# Live video diagnostics

## Compare installed desktop sessions

Use the [installed sharing flow](../release/hardware-test-guide.md#share-your-desktop-from-the-app) on an [approved Windows pair](../operations/physical-test-handoff.md). Use matching builds. On a 2560 × 1440 source, repeat the same 15-second moving scene at 120 fps with **Profile default** (60 Mbps), then **120 Mbps**. Run a 1440p60 control and record its actual target. Repeat with a quiet desktop to separate idle refreshes from motion. Keep the display modes, scaling, workload, power settings and LAN fixed.

On matching builds enable **Collect diagnostics** on both machines before starting. Keep both apps open until results appear after each attempt. On the laptop select **Export diagnostics ZIP** once after the trials. The app writes `Stream-IO-<timestamp>.zip` under `%LOCALAPPDATA%\StreamIO\Diagnostics`. Paste that folder into Explorer. Check `runs.csv` for one row per laptop attempt and both outcomes. Each run folder contains `laptop.json` and the matching `host.json` when available. The included README describes the fields. Each side retains up to 32,768 events per collected attempt and whole-attempt aggregates. The screen still shows only the latest 256 events.

After a drop, allow the automatic retry to finish. To recover missing reports without streaming, keep the same pairing, enable collection on both devices and select **Sync saved reports** on the gaming PC, then on the laptop within 30 seconds. Export again. Check `host-only/` for unmatched PC attempts. If the machines cannot reconnect, use **Save host ZIP** on the PC as a local backup.

Check `interruptions.csv` for the first failure observed by each device, the active operation and its duration, OS or helper codes, last frame ticks and available TCP measurements. Compare the same run and tick on both sides. A socket closure can be a consequence of a peer failure. Older reports lack these fields.

For a host encoder exit, compare `encoder_category` and `encoder_stage` in the host incident and CSV with the pipe or socket failure. A stage such as `process-dxgi-input` identifies where the native helper failed. An unknown stage is reported as `other`. Missing fields mean the helper supplied no usable line or the report predates these fields. A final conversion can finish too late for submission. Confirm both endpoints completed and all submitted pictures drained before treating a missing final tick as normal.

Collection starts off at launch. Each device retains its latest 20 collected attempts per enrollment across restarts. A later collected share retries missing host reports while both records remain. If the opening failed, each side has only local evidence. A host-only attempt cannot be associated with a laptop run. No cloud upload occurs. Keep the ZIP private. Remove old ZIPs manually. To clear all cached diagnostics and exports, close the apps and remove the Diagnostics folder on each machine.

For each run record the revision, profile, source and viewer refresh rates, wired or wireless connection, observed symptom and outcome. If collection is off or storage failed, before leaving the result screen open **Local frame history** on both devices. Focus **Comparison report** and press **Ctrl+A**, then **Ctrl+C**. Keep the two numeric reports together. Label each pair by trial number and role. A successful share also has **Frame timings**. Leave unavailable fields blank, including on older releases. Keep failed attempts with their reported stage and outcome. Keep screen content, identifiers, credentials and input out of the evidence.

### Compare the two histories

Start with the same zero-based source tick in both reports. Tick numbering restarts with each attempt. Match ticks within a single run only. The history shows the latest 256 **events** per device, often several events per picture. Use the eviction count and the maximum for each timed stage to check for earlier spikes. The tail cannot reconstruct events already evicted. Native helper records arrive asynchronously, so local receipt order can differ from execution order. The last observed operation is a starting point for investigation. An early refusal can leave the history empty. Closing the app discards unsaved reports.

| Observation | What to check on the same tick and surrounding ticks |
| --- | --- |
| Source tick gap | On the host, compare new captures, refreshes, rejected desktop updates, conversion submission time, encoder backlog and outstanding sends. A rejected update and a missed scheduled tick are different counts. |
| Host has two pictures outstanding | Compare oldest pending age at send completion and the wait for the older acknowledgement with laptop receive, decoder handoff and reply. A slow handoff can delay the host even on a healthy LAN. |
| Laptop receives pictures but motion stops | Check decoder input and output, GPU readback, BGRA conversion, GDI paint and withholding reasons. A hidden window or a superseded picture can explain a missing paint even when decoding succeeded. |
| Waiting screen flashes | Compare observed starts and completed wait time with the last credited paints. An interruption during a wait can leave a start without a matching end. |
| One peer stops reporting | Keep both outcomes and last observations. Check whether a send, receive, reply or codec output was actually observed. A missing row can reflect incomplete diagnostics. |

For a completed moving run, compare the laptop's first-capture paint gaps with gaps across **all** GDI paints. The first-capture rate divides the number of intervals between credited first pictures by their elapsed span. A refresh never rescues an unpainted first picture. Fewer than two credits or a zero span cannot establish a rate. Idle periods can lower it even with timely refreshes.

Desktop helper timings are best effort. An unavailable or full diagnostic pipe can stop helper observations without stopping the stream. Treat counts as observations, especially on interrupted runs. Keep missing intervals unknown. The [event definitions](../../crates/session/SHARE.md#installed-desktop-history) describe each boundary.

### Where did pictures go?

1. Match payload bytes, picture count and skips on the two devices. A missing scheduled tick has no picture in the exchanged sequence. Source inactivity, missed capture opportunities and downstream backpressure can all leave gaps. An unused tail also contributes to the total.
2. Compare acquisitions with pictures. Repeated acquisition timestamps identify refreshes. They can keep an idle viewer current without providing new motion. A new timestamp alone cannot establish changed pixels.
3. On the laptop, compare acquisitions with paints of their first pictures. Count refresh paints separately. A picture without a GDI paint credit made it to the decoder but has no credited paint. Use the history for explicit withholding reasons. Keep any unexplained difference unclassified.
4. Match the tick following the longest interior skip against the worst tick for each stage. For ticks 0, 4 and 5, ticks 1–3 are absent and 4 ends the gap. A wait on tick 0 can delay later work. A paint gap belongs to its later picture and includes refresh paints. Maxima may describe different events. A matching tick suggests where to investigate. Confirm the cause with an isolated comparison.

### Where did time accumulate?

Read each stage with its sample count. Ticks start at zero. Ties use the earliest tick. Percentiles use nearest rank. At 120 Hz a frame interval is about 8.33 ms. Pipeline work overlaps, so never add stage percentiles. Check the same workload repeatedly before assigning a bottleneck.

| Interval | What it includes |
| --- | --- |
| Capture to encoded | First picture per acquisition, including capture, conversion, encoder queue and output. These operations are still grouped. |
| Encoded to send | Delay before the host starts sending, including pipe and scheduling waits. The first picture can include startup synchronization. |
| TLS write | Host framing, timing, write and flush at 120 fps. Socket backpressure can extend this interval. |
| Full-window ACK wait | At 120 fps the host can have two pictures outstanding. This counts only waits for the older reply when the window fills, keyed to that older tick. An early reply or final drain contributes no sample. |
| Send to acknowledgement | Host send start to observed acknowledgement. Includes receiver handoff and any host delay in reading the reply. Compare with local TCP round-trip estimates and outgoing retransmitted bytes separately. |
| Receive to reply | Laptop framing complete to reply start, including decoder capacity and pipe write. Acknowledgement can precede decode. |
| Receive to decode | Laptop framing complete to decoder output, overlapping handoff. |
| Decode to GDI paint | Laptop decoder output through the credited GDI paint, including any readback and conversion. Does not establish physical display. |

Payload Mbps uses compressed bytes × 8 divided by microseconds from the first picture send to the last picture acknowledgement. This window excludes human approval and may include idle time. TCP observations cover a different interval and are local to each socket. Missing TCP data cannot rule out network problems.

Each interval uses a single machine’s clock. No cross-machine timestamp subtraction or one-way network estimate is implied. Use the [calibrated protocol](001-capture-to-presentation.md) for capture-to-display latency.

## Reading a generated-scene trial

Use the laptop report from one [live synthetic trial](../../crates/session/LIVE-TEST.md) to investigate slow stages, sparse paints or long gaps. Require both endpoints to finish successfully and reconcile their raw probe rows, tick IDs and payload counts. A partial printout, interrupted trial or missing peer result cannot establish completion. Keep only the numeric records with the approved private run manifest.

The trial starts timing each emitted picture before generating its pixels and ends at a successful synchronous GDI paint. Desktop acquisition, Windows display feedback and panel output remain unmeasured. **Both display latency targets stay unverified** regardless of the diagnostic numbers. Qualification needs the separate [capture-to-presentation protocol](001-capture-to-presentation.md), calibrated uncertainty and independent hardware evidence.

## Reconcile the counts

Each invocation is one epoch. In the raw rows, picture number `i` joins `frame i` to `probe i`, counting from one. The second frame field is the original source tick. It can skip forward. The decoder verifies the picture identity and returns one ordered receipt per delivered tick. A tick receives at most one paint credit.

- The generator schedules 900 ticks at 60 Hz. `skipped_source_ticks` equals 900 minus `pictures`, including unused trailing ticks. It repeats the existing `missing_source_ticks` field. A skipped tick has no source timestamp or picture.
- On the laptop, `decoded_pictures` should equal `pictures`. Subtract `withheld_paints` to get `local_software_paints`. A decoded picture without paint credit can be hidden or obsolete. The receipt alone cannot distinguish these reasons.
- The host lacks local decoder observations. A dash means unavailable. The loopback fixture reports modeled rows and counts, including the legacy gap field. It suppresses timing brackets and derived stage, cadence and p95 reports. Check `software_timing=unavailable` and its reason before interpreting results.

## Find slow stages

All p95s use nearest rank, the value at position `ceil(0.95 × N)` after sorting in ascending order, starting at one. Use the reported sample count. Each stage uses only its own clock. QPC conversion floors to whole microseconds. A missing stamp or negative difference omits that sample, including a possible small inversion within marker rounding tolerance.

| Stage | Elapsed interval |
| --- | --- |
| `source_to_encoded` | Host picture generation through reading the encoded output, including conversion and queued work |
| `picture_exchange` | Host `h4 − h1` for the picture packet, including payload transfer, laptop framing, decoder pipe write and acknowledgment |
| `received_to_decoded` | Laptop `c2` after framing to decoder output, including pipe and decoder waits |
| `decoded_to_paint` | Laptop decoder output through verification, conversion and credited paint |

These intervals can overlap. Adding their p95s would misstate total delay. The picture exchange measures more than network round-trip time. Synthetic v2 allows two pictures in flight. The host can read or send the following picture before reading the oldest acknowledgment. Its h4 marks when it finished reading the reply, which can include local encoder and send waits even when the reply was already buffered. Adjacent picture exchanges can overlap and the source-to-paint brackets may widen. Compare runs using the same protocol version.

## Check the laptop cadence

Use all credited paints, including startup and drain, with no warm-up exclusion. The laptop window runs from probe zero's PRE `c3` just before the acknowledgment that releases the encoder to END `c3` after decoder exit. END is probe `pictures + 1`. POST closes the probe sequence. Convert each edge with `laptop_hz` before subtracting. The measured duration can differ from the 15-second generator schedule.

- `software_paints_per_s` divides credits by the full window duration and truncates to three decimals. `paint_second` rows count credits by whole seconds since the start. Empty bins are omitted. Include a paint exactly at the end in the last bin, which may be partial.
- `paint_intervals`, `paint_gap_p95_us`, `longest_paint_gap_us` and `cadence_outliers` use successive paint stamps only. With just one paint, both gap statistics are unavailable. Count an outlier when the gap differs from 1/60 second by more than 8 ms.
- `longest_gap_with_edges_us` and `software_stalls` also include the time to the first paint and the time after the last paint. Each gap strictly over 100 ms counts as one stall. Inspect the head and tail separately for startup or shutdown costs.

The 8 ms and 100 ms markers follow the [native replay diagnostics](../../prototypes/windows-video/decode/continuous_contract.hpp) for troubleshooting. They do not establish acceptance thresholds or an achieved display rate.

## Interpret the source-to-paint bounds

The final two fields of each frame row give elapsed microseconds. The [existing probe brackets](../../crates/session/LIVE-TEST.md#read-the-timing-report) place source generation between a preceding laptop reply and a following laptop receipt. They require more than 2 µs of host separation on either side and pad elapsed endpoints by 2 µs. They assume continuous counters and sufficiently small read errors. The report flags `clock=uncalibrated` because these bounds lack a calibrated error budget. `widest_bracket_us` gives the largest matched upper-minus-lower span. Sparse probes or queued work can produce wide intervals.

- `matched` counts credited paints with usable brackets. `matched_p95_lower_us`, `matched_p95_mid_us` and `matched_p95_upper_us` rank the lower endpoints, floored interval midpoints and upper endpoints separately. Midpoints are descriptive and carry no clock-symmetry guarantee.
- `emitted` includes every emitted picture. `unknown` combines withheld paints and `unbracketed_paints`. Each unknown contributes a conservative interval from zero to infinity. Rank the two endpoint lists separately for `emitted_p95_lower_us` and `emitted_p95_upper_us`. For 100 emitted pictures the upper rank is finite with 95 matches and `unbounded` with 94. With zero matches, the report withholds both p95 summaries.
- Missing clock rates, incomplete probes or an invalid paint window suppress the diagnostic summaries. An authenticated successful trial already requires ordered markers, full decoder receipts and at least one credited paint.

## Reproduce the checks locally

From `crates/session` with the [lab prerequisites](../../crates/session/LIVE-TEST.md#verify-locally-without-a-gpu), run the deterministic report tests, fixture suppression checks and disposable loopback process tests.

```sh
cargo test --frozen --features live-test
cargo test --frozen --all-features --bin stream-io-live-test
cargo run --frozen --manifest-path tests/runner/Cargo.toml -- --live-test
```

The [report tests](../../crates/session/src/bin/stream-io-live-test/tests.rs) supply synthetic counters with separate epochs and frequencies. They cover missing clocks, probe loss, sample omissions, cadence boundaries and percentile ordering. The loopback runner exercises the actual CLI with temporary codec stand-ins. Neither supplies Windows or physical timing evidence.
