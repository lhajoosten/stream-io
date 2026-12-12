# Reading a generated-scene trial

Use the laptop report from one [live synthetic trial](../../prototypes/lan-video-contract/native-session/LIVE-TEST.md) to investigate slow stages, sparse paints or long gaps. Require both endpoints to finish successfully and reconcile their raw probe rows, tick IDs and payload counts. A partial printout, interrupted trial or missing peer result cannot establish completion. Keep only the numeric records with the approved private run manifest.

The trial starts timing each emitted picture before generating its pixels and ends at a successful synchronous GDI paint. Desktop acquisition, Windows display feedback and panel output remain unmeasured. **The 50 ms target stays unverified** regardless of the diagnostic numbers. Qualification needs the separate [capture-to-presentation protocol](001-capture-to-presentation.md), calibrated uncertainty and independent hardware evidence.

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

The final two fields of each frame row give elapsed microseconds. The [existing probe brackets](../../prototypes/lan-video-contract/native-session/LIVE-TEST.md#read-the-timing-report) place source generation between a preceding laptop reply and a following laptop receipt. They require more than 2 µs of host separation on either side and pad elapsed endpoints by 2 µs. They assume continuous counters and sufficiently small read errors. The report flags `clock=uncalibrated` because these bounds lack a calibrated error budget. `widest_bracket_us` gives the largest matched upper-minus-lower span. Sparse probes or queued work can produce wide intervals.

- `matched` counts credited paints with usable brackets. `matched_p95_lower_us`, `matched_p95_mid_us` and `matched_p95_upper_us` rank the lower endpoints, floored interval midpoints and upper endpoints separately. Midpoints are descriptive and carry no clock-symmetry guarantee.
- `emitted` includes every emitted picture. `unknown` combines withheld paints and `unbracketed_paints`. Each unknown contributes a conservative interval from zero to infinity. Rank the two endpoint lists separately for `emitted_p95_lower_us` and `emitted_p95_upper_us`. For 100 emitted pictures the upper rank is finite with 95 matches and `unbounded` with 94. With zero matches, the report withholds both p95 summaries.
- Missing clock rates, incomplete probes or an invalid paint window suppress the diagnostic summaries. An authenticated successful trial already requires ordered markers, full decoder receipts and at least one credited paint.

## Reproduce the checks locally

From `prototypes/lan-video-contract/native-session` with the [lab prerequisites](../../prototypes/lan-video-contract/native-session/LIVE-TEST.md#verify-locally-without-a-gpu), run the deterministic report tests, fixture suppression checks and disposable loopback process tests.

```sh
cargo test --frozen --features live-test
cargo test --frozen --all-features --bin stream-io-live-test
python3 -B tests/run_owned_pair.py --live-test
```

The [report tests](../../prototypes/lan-video-contract/native-session/src/bin/stream-io-live-test/tests.rs) supply synthetic counters with separate epochs and frequencies. They cover missing clocks, probe loss, sample omissions, cadence boundaries and percentile ordering. The loopback runner exercises the actual CLI with temporary codec stand-ins. Neither supplies Windows or physical timing evidence.
