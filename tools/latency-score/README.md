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
