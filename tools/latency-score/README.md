# Capture cohort scorer

This offline Python 3 CLI scores one reconciled capture cohort using the frame outcomes and p95 rules in section C2 of `docs/measurement/001-capture-to-presentation.md`. It uses the Python standard library. Run from the repository root with a UTF-8 JSON input file.

```sh
python3 tools/latency-score/score.py cohort.json
python3 tools/latency-score/test_score.py -v
```

On Windows, the corresponding launcher commands start with `py -3`. Exit status `0` delivers the report as JSON on stdout for any of the three conditional dispositions. Invalid input exits `2` with a diagnostic on stderr and empty stdout.

## Input

This one-frame example is synthetic.

```json
{
  "cohort_size": 1,
  "evidence": {
    "manifest_approved": true,
    "measurement_qualified": true,
    "completeness_limits_met": true
  },
  "frames": [
    {"stream_epoch": 0, "frame_id": 0, "outcome": "matched", "lower_ns": 45000000, "upper_ns": 49000000}
  ]
}
```

Use the acquired-image count from the reconciled capture ledger for `cohort_size`. Include one row per eligible capture in the fixed host scoring window, including rows with an unknown outcome. `cohort_size` must equal the array length when known. Use `0` for an empty cohort or `null` when the cohort size is unknown. A file belongs to one run and frame identity is the unique pair `(stream_epoch, frame_id)`. Row order has no effect on the score.

The outcome determines the allowed bound fields. Supply finite bounds as exact integer nanoseconds after applying the protocol's conservative rounding and lower-bound floor wherever required.

| Outcome | Additional fields | Interval used |
| --- | --- | --- |
| `matched` | `lower_ns` and `upper_ns`, with `lower_ns` ≤ `upper_ns` | Qualified first-display interval |
| `dropped` | None | `[+∞, +∞]` for a confirmed permanent drop |
| `censored` | `lower_ns` | `[lower_ns, +∞]` for a frame with continuous coverage through the cutoff and no display by then |
| `unknown` | None | `[0, +∞]` for missing or ambiguous identity, timing or display coverage |

Every numeric input field is an unsigned 64-bit JSON integer. The CLI rejects extra fields, duplicate object keys and duplicate frame identities. Keep the run identity, original outcomes and reasons, raw observations and calibration evidence in the reconciliation record used to build the file.

Set the evidence booleans from the approved run records. `manifest_approved` attests preapproval. `measurement_qualified` attests qualification of the measurement and validity of the supplied bounds for the decision, including clock mapping and feedback coverage. `completeness_limits_met` attests that the predeclared completeness limits for a pass hold. Set an unavailable or unmet attestation to `false`.

## Report

The JSON report gives the observed row count, each outcome count, the supplied evidence and the target in nanoseconds. The `all_capture` and `matched_only` entries give the applicable sample size and a `p95` object with one-based nearest rank and endpoints. Each endpoint distribution is ranked independently. The matched-only result additionally ranks the interval midpoints and reports `midpoint_twice_ns` as twice the midpoint in nanoseconds to represent a half nanosecond exactly. Parse numeric output losslessly to retain full precision.

Within a `p95` object, a `null` endpoint represents positive infinity. A `null` `p95` means no rank is available. An empty cohort has zero sample sizes and no ranks. When cohort size is unknown, the report includes observed outcome counts, leaves sample sizes and ranks `null`, and gives an `unverified` disposition.

The `conditional_latency_disposition` uses the caller's attestations. With an approved manifest, qualified measurement and known nonempty cohort, `fail` requires the all-capture lower p95 to exceed 50 ms. `pass` requires the upper p95 to be at most 50 ms and the completeness limits to hold. The remaining cases yield `unverified`. The `reason` field identifies the first applicable decision condition.

The scorer's scope starts after ledger reconciliation, trace qualification, clock calibration and bound calculation. The report covers the supplied latency cohort. Hardware acceptance requires independent evidence from the target Windows run and separate evaluation of the cadence, loss and stall criteria. The CLI tests exercise synthetic cohorts, including the three published 100-frame examples, the cutoff and threshold, absent cohorts, invalid input and evidence gating.

## Delivery scorer

`delivery.py` implements the separate delivery calculations in [C3, execution step 3](../../docs/measurement/001-capture-to-presentation.md#execute-and-archive). Run once per reconciled window. The same JSON and exit conventions apply as for `score.py`.

```sh
python3 -B tools/latency-score/delivery.py delivery.json > delivery-report.json
python3 -B tools/latency-score/test_delivery.py -v
```

### Proposed manifest for 1080p60

Freeze the limits and obtain Chief of Staff approval **before qualification**. Use three separately scored 120 s windows, each after 30 s of representative motion and input, with at least 2 s of drain. Require each to meet the limits. Apply the same limits across the full uninterrupted 3,600 s endurance window with audio and input active. Keep failed attempts. Use all eligible acquisitions and every qualified first display. Do not pool runs or exclude slow frames.

| Criterion | Proposed limit per full window |
| --- | --- |
| Cadence | At least 58.8 unique first displays/s on average (7,056 or 211,680). One-second bins are diagnostic. |
| Stall | Longest gap ≤ 100 ms including both edges. An empty window has one full-duration gap. |
| Permanent drop | At most 1% of all eligible host acquisitions confirmed permanently dropped. Require resolved outcomes and complete stage and upstream counts. Report coalesced updates separately from acquired images. |
| Continuity | Full duration with zero reconnects and zero process restarts. A short or interrupted attempt fails continuity. |

Score capture-initiation to first Windows display feedback **p95 ≤ 50 ms** separately with `score.py` on the same host cohort. The software display marker is distinct from photon timing and input-to-display latency. Neither scorer qualifies hardware, performs joins or calibration, proves trace completeness, infers network loss, or decides overall acceptance. Preserve the manifest, ledger, qualification and stage evidence for independent review and reproduction per C3.

### Delivery file

Use one UTF-8 JSON object (up to 32 MiB). Require every key below, unique keys, unsigned 64-bit integers for all numeric inputs, and JSON booleans for attestations. No identifiers beyond run-local numeric frame keys. This abbreviated workload is a valid synthetic example with unavailable stage evidence.

```json
{
  "duration_s": 120,
  "client_start_ns": [999900, 1000100],
  "evidence": {
    "manifest_approved": true, "measurement_qualified": true,
    "captured": 2, "first_displays": 2, "trace_losses": 0,
    "observed_ns": 120000000000, "reconnects": 0, "process_restarts": 0
  },
  "matched": [[0, 5, 0, 17000000]],
  "dropped": [[0, 6, 0]],
  "censored": [], "unknown": [],
  "other_first_displays": [[0, 4, 2000000]],
  "stage_bins": {
    "encoded": null, "decoded": null, "coalesced": null,
    "duplicate_arrivals": null, "reordered_arrivals": null,
    "reordered_displays": null, "repeated_displays": null
  }
}
```

- `duration_s` is the planned 120 or 3600. Supply the actual observed scored duration in `observed_ns`, excluding warm-up and drain. Use `null` for any unavailable evidence counter. Set unavailable attestations to `false`. Approval covers this manifest. Qualification covers valid reconciliation, measurement and continuous coverage of the entire possible client window, including evidence ruling out earlier displays. Include ETW and consumer losses in `trace_losses`.
- Use the four C2 outcomes above, one row per eligible capture, keyed by `[stream_epoch, frame_id, host_second]`. Append `first_display_ns` to each `matched` row, even for a display in the drain. The zero-based second is the floor of elapsed host time at capture initiation. Use `other_first_displays` for qualified first displays of images acquired outside the host cohort (e.g. warm-up), as `[stream_epoch, frame_id, first_display_ns]`. Supply the independent ledger counts `captured` (four outcomes) and `first_displays` (matched plus other). Require distinct identities across arrays and distinct first display times on the single output. Exclude repeats and synthesized pictures from first displays.
- Each `stage_bins` series contains one observed count per host capture second or `null` for an unavailable series. Attribute events to the originating acquisition, including later completions. Count distinct images reaching encode and decode, additional source updates coalesced at acquisition, duplicate arrivals, first-arrival and first-display order inversions (images behind the previous highest capture order), and additional displays. Retain the raw stage timeline, queues and discard reasons separately. Unknown counts must never become zero.
- Check order separately in each stream epoch. An outside acquisition ID cannot fall between two host cohort IDs. Include qualified first displays from warm-up through the feedback cutoff, including the drain. In timestamp order, count each matched image whose ID falls below the highest ID already displayed in that epoch, including outside images when tracking the highest ID. Supplied `reordered_displays` must match these counts in each host capture second. Leave the series `null` if unavailable.
- Use one relative client QPC origin in integer nanoseconds. Supply `client_start_ns` as the inclusive, outward-rounded calibrated interval for the mapped host start, or `null` if unavailable. Include conversion uncertainty in qualification. For the nominal report, round the interval midpoint down. Count first displays in the equal-duration half-open window and its half-open one-second bins.

### Delivery report

The host bins and totals count observed rows and supplied stage observations. Consult the independent evidence counters for completeness. `nominal_client` reports the count, mean rate, bins and ordered gaps (including leading and trailing). Threshold decisions use integer comparisons. Cadence and stall each consider **every** integer start across the calibrated interval. The scorer checks coverage by ranges of starts that contain enough consecutive displays or overlap a gap beyond the limit. A mixed result leaves that criterion `unverified`, even when the two endpoints agree.

`conditional_dispositions` reports each criterion separately. Missing continuity evidence or approval prevents a continuity pass. Delivery decisions require continuity, qualification, intact traces, known ledger counts and zero unknown outcomes. Without those or a calibrated start the client report is `null`. The fixed host drop criterion also requires a nonempty denominator, no censored outcomes and complete stage series. Exceeding the gap or drop limit by even one nanosecond or one frame fails the respective criterion when the evidence is conclusive.

## Endurance and reproduction

[Reconcile one 60-minute gameplay attempt or compare two independent attempts](../../docs/measurement/002-endurance.md)
with `endurance.py`. Each directory contains a redacted `run.json` and the two
**input** files above, named `cohort.json` and `delivery.json`. The CLI checks
their hashes, reruns both scorers, reconciles the frame identities and outcomes,
and preserves each attempt's separate findings.

```sh
python3 -B tools/latency-score/endurance.py original repeat
python3 -B tools/latency-score/simulate_endurance.py
python3 -B tools/latency-score/test_endurance.py -v
```

Even a conditional pass leaves hardware acceptance unverified.
