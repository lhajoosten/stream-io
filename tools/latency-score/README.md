# Capture cohort scorer

This offline Rust CLI scores reconciled capture cohorts and delivery windows, calibrates clock probes, and reconciles endurance evidence. The legacy `score` command uses a 50 ms p95 target. The opt-in 1440p120 mode follows both percentile targets in [section C2](../../docs/measurement/001-capture-to-presentation.md#c2--clock-mapping-and-latency-decision). Run from the repository root with Rust 1.100.1. Fetch the locked dependencies before using frozen commands.

```sh
cargo fetch --manifest-path tools/latency-score/Cargo.toml --locked
cargo run --manifest-path tools/latency-score/Cargo.toml --frozen -- score cohort.json
cargo test --manifest-path tools/latency-score/Cargo.toml --frozen
```

Pass a UTF-8 JSON input file. Exit status `0` delivers the report as JSON on stdout for any of the three conditional dispositions. Invalid input exits `2` with a diagnostic on stderr and empty stdout.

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

For the legacy `score` command, `conditional_latency_disposition` uses the caller's attestations. With an approved manifest, qualified measurement and known nonempty cohort, `fail` requires the all-capture lower p95 to exceed 50 ms. `pass` requires the upper p95 to be at most 50 ms and the completeness limits to hold. The remaining cases yield `unverified`. The `reason` field identifies the first applicable decision condition.

The scorer's scope starts after ledger reconciliation, trace qualification, clock calibration and bound calculation. The report covers the supplied latency cohort. Hardware acceptance requires independent evidence from the target Windows run and separate evaluation of the cadence, loss and stall criteria. The CLI tests exercise synthetic cohorts, including the three published 100-frame examples, the cutoff and threshold, absent cohorts, invalid input and evidence gating.

## Conditional 1440p120 latency score

Score each reconciled cohort separately and select its nominal bitrate explicitly.

```sh
cargo run --manifest-path tools/latency-score/Cargo.toml --frozen -- score-1440p120 cohort.json 60
cargo run --manifest-path tools/latency-score/Cargo.toml --frozen -- score-1440p120 other-cohort.json 120
```

The required final argument is exactly `60` or `120` Mbps. It labels the caller's selection. The input does not establish the bitrate, resolution, frame rate, run identity or hardware path. Use the same input schema and evidence attestations described above for each run. Keep independent run metadata and reconciliation evidence. The command scores one cohort and does not combine runs.

The report gives independently ranked all-capture and matched-only p95 and p99 intervals. Matched-only percentiles also include independently ranked exact doubled midpoints. Infinity and unavailable ranks use the same `null` conventions as `score`. The targets are an all-capture p95 at most 30 ms and p99 at most 50 ms. Each has its own conditional disposition. With approved and qualified evidence, a lower bound above its target fails. An upper bound at or below its target passes only when completeness limits hold. Otherwise the target is unverified. Overall latency fails if either target fails, passes only if both pass, and is otherwise unverified. These statistics have no population confidence guarantee.

This mode implements only the C2 conditional latency decision. It does not validate the supplied profile or attestations, qualify hardware, or decide cadence, loss, stall or overall acceptance. The legacy `score`, calibration and endurance commands retain their existing 50 ms p95 rules.

## Offline clock calibration

Use `calibrate` before scoring when you have numbered probes and a reconciled ledger in raw QPC ticks. It implements [C2](../../docs/measurement/001-capture-to-presentation.md#c2--clock-mapping-and-latency-decision) and calls the existing scorer. It performs no device access or network probing. Qualify the markers, prove the frame joins and retain the original evidence separately.

Run the included [synthetic example](calibration-example.json) from the repository root. The first probe constrains the offset to 3–6 ms. Capture at 1010 ms and first display at 1064 ms give **48–51 ms**, so the conditional verdict is `unverified` even with the example's simulated attestations. The extra probes provide coverage and an independent holdout. The zero errors and constant offset are assumptions for this arithmetic example only.

```sh
cargo run --manifest-path tools/latency-score/Cargo.toml --frozen -- calibrate tools/latency-score/calibration-example.json --audit
cargo run --manifest-path tools/latency-score/Cargo.toml --frozen -- calibrate tools/latency-score/calibration-example.json --cohort > cohort.json
cargo run --manifest-path tools/latency-score/Cargo.toml --frozen -- score cohort.json
```

Write the redirected file in UTF-8. Use a fresh destination for each run. As with the scorer, exit 0 delivers a result even when unverified. Invalid input exits 2 with no report.

### Calibration file

Use the example's exact object keys. All numbers are unsigned 64-bit JSON integers. Redact the source data to run-local numeric keys before processing. Include no machine, process, user or network identifiers.

- **Clocks and window.** Supply the actual `host_hz` and `client_hz`, plus separate QPC origins at or before all used stamps on each machine. Use absolute host ticks for `start` and `end` of the fixed half-open window. Supply the positive `drain_ns` and the predeclared absolute client `cutoff` tick. The cutoff must cover the latest mapped end plus drain and frame error.
- **Manifest.** Freeze the planned `cadence_ns`, the maximum distance `max_gap_ns` to an anchor and the maximum usable offset width `max_width_ns` before collecting data. The gap governs actual coverage, allowing jitter and rejected probes. Set `b_ns` to cover probe stamp and ordering error including host rate conversion. Set `e_ns` to cover remaining frame, display, cutoff and elapsed-time scale uncertainty across the whole run. Use conservative uniform upper bounds. Set `rho_ppb` to a justified integer relative rate bound in parts per billion, rounded up and below 10⁹, or `null` for monotonic mapping alone.
- **Evidence.** Include all three scorer booleans and `clocks_continuous`, `errors_justified`, `rate_justified`. Affirm these only with independent records covering the whole run. Retain the derivations, source tolerances or calibrated reference evidence with the manifest. Set unavailable attestations to false. With a null rate the rate attestation is unused. Observed probe residuals alone cannot justify a rate bound.
- **Probes.** Supply rows in send order as `[id,status,h1,c2,c3,h4]`. Use increasing IDs. Only `ok` asserts a proven association and ordered local stamps surrounding the four message operations. Retain `timeout`, `ambiguous` and `invalid` rows, using null for absent ticks. All rows sharing an ID are excluded. Every ID divisible by the predeclared `holdout_every` (at least 2) is reserved. Include at least one usable holdout sent in the window and enough lead and tail anchors to bracket both endpoints of every usable holdout.
- **Captures.** Set `cohort_size` as for the scorer. Give every eligible capture in acquisition order as `[stream_epoch,frame_id,host_start,outcome,client_display]`. Require nondecreasing start ticks in the window and increasing IDs within each epoch. Use the scorer's four outcome names. Only `matched` supplies a unique first-display tick at or before the cutoff. Use null otherwise. Require proven permanent loss for `dropped` and continuous trace coverage through cutoff for `censored`. Use `unknown` when the join or disposition is ambiguous.

### Mapping and diagnostics

The mapper keeps both tick scales exact in a common integer unit. At each host time it intersects all local causal rate intervals when enabled and the strongest monotonic bounds. Both host endpoints of a local probe must be within the gap. A strictly earlier finish and later start must survive padding by twice `b_ns`. These anchors must cover the entire window through the drain, including gaps between frames. Require a later anchor received by the client at or beyond the padded cutoff and finished on the host within one gap of the drain end. The mapper tests withheld endpoints against the fit and checks all probes for mutual clock contradictions. Bounds round outward only at output.

The default report gives probe statuses in input order, counts, holdout checks, window mappings, faults and the conditional `score`. `--audit` adds mappings in frame order. Each mapping gives offset endpoints, width, nearest padded-eligible anchor distances and the zero-based probe rows determining the two bounds, or a reason for missing bounds. `apparent_rate_ppb` and `apparent_midpoint_ppb` describe offset change per elapsed host time from the two window intervals. `nominal_rtt_p95_ns` encloses the nearest-rank p95 of `(h4-h1)-(c3-c2)` over usable probes. These diagnostics never supply one-way delays.

Any clock fault, insufficient coverage, failed holdout, excessive width, unsupported error or rate assumption, short drain or entirely negative latency invalidates timing for this run. The report clears `client_start_ns`, forces measurement qualification false and preserves all timed rows as unknown. Other mapping diagnostics remain available for investigation. `--cohort` emits only the scorer input, preserving the supplied run-local frame keys. Keep the report and original ledger to audit exclusions. No output certifies hardware.

Use one regular UTF-8 file up to 32 MiB, 432,000 captures and 50,000 probe rows. The parser caps commas at 2,460,100 and opening containers at 482,010, allowing the maximum row counts plus the enclosing schema while bounding parsing. The byte limit still applies independently. A binary search restricts each mapping to at most 128 anchor starts within ± one gap. Denser neighborhoods are rejected. Synthetic hour tests exercise 216,000 images at 60 Hz and 432,000 at 120 Hz, with probes at 10 Hz. Run the latter explicitly with `cargo test --frozen --manifest-path tools/latency-score/Cargo.toml --test calibrate synthetic_120hz_hour_cohort -- --ignored`.

## Delivery scorer

`delivery` implements the separate delivery calculations in [C3, execution step 3](../../docs/measurement/001-capture-to-presentation.md#execute-and-archive). Run once per reconciled window. The same JSON and exit conventions apply as for `score`.

```sh
cargo run --manifest-path tools/latency-score/Cargo.toml --frozen -- delivery delivery.json > delivery-report.json
```

### Proposed manifest for 1080p60

Freeze the limits and obtain Chief of Staff approval **before qualification**. Use three separately scored 120 s windows, each after 30 s of representative motion and input, with at least 2 s of drain. Require each to meet the limits. Apply the same limits across the full uninterrupted 3,600 s endurance window with audio and input active. Keep failed attempts. Use all eligible acquisitions and every qualified first display. Do not pool runs or exclude slow frames.

| Criterion | Proposed limit per full window |
| --- | --- |
| Cadence | At least 58.8 unique first displays/s on average (7,056 or 211,680). One-second bins are diagnostic. |
| Stall | Longest gap ≤ 100 ms including both edges. An empty window has one full-duration gap. |
| Permanent drop | At most 1% of all eligible host acquisitions confirmed permanently dropped. Require resolved outcomes and complete stage and upstream counts. Report coalesced updates separately from acquired images. |
| Continuity | Full duration with zero reconnects and zero process restarts. A short or interrupted attempt fails continuity. |

Score capture-initiation to first Windows display feedback **p95 ≤ 50 ms** separately with `score` on the same host cohort. The software display marker is distinct from photon timing and input-to-display latency. Neither scorer qualifies hardware, performs joins or calibration, proves trace completeness, infers network loss, or decides overall acceptance. Preserve the manifest, ledger, qualification and stage evidence for independent review and reproduction per C3.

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
with `endurance`. Each directory contains a redacted `run.json` and the two
**input** files above, named `cohort.json` and `delivery.json`. The CLI checks
their hashes, reruns both scorers, reconciles the frame identities and outcomes,
and preserves each attempt's separate findings.

```sh
cargo run --manifest-path tools/latency-score/Cargo.toml --frozen -- endurance original repeat
cargo run --manifest-path tools/latency-score/Cargo.toml --frozen -- simulate-endurance
```

Even a conditional pass leaves hardware acceptance unverified.

The opt-in full-hour regression simulation generates distinct baseline and
candidate runs at both 60 and 120 Mbps, with 432,000 captures and 10 Hz clock
probes per run. It exercises calibration, latency, delivery and packaged
comparison through the CLI. This synthetic evidence does not verify hardware.
It is excluded from routine tests because full-size inputs require substantial
time and memory. Run it explicitly from the repository root:

```sh
cargo test --frozen --manifest-path tools/latency-score/Cargo.toml --test simulated_hours -- --ignored
```

## Conditional 1440p120 delivery and cadence

Run `delivery-1440p120 <input.json> <60|120>` separately for each bitrate and continuous-motion window. This command evaluates only the supplied evidence. It does not establish hardware qualification, validate the full manifest or packaged candidate, or decide overall acceptance. The bitrate argument identifies the selected profile. Record actual throughput and retain the evidence independently. The input is limited to 32 MiB and uses the same strict JSON rules as `delivery`.

The input is an object with exactly four keys.

- `delivery` contains the delivery file object specified above. The existing duration, identity, client-start bounds, stage reconciliation and evidence rules apply. `measurement_qualified` must cover the whole possible client window and rule out earlier displays. This is an attestation supplied by the operator. Include outside-cohort first displays from warm-up and cohort displays in the drain. Exclude repeats and synthesized pictures. A censored or unknown capture prevents a decision.
- `profile` contains `width`, `height`, `fps`, `output_hz`, `bitrate_mbps` and `fallback`. The expected values are 2560, 1440, 120, 120, the selected bitrate and `false`, respectively. Each value may be `null` when unavailable. A known mismatch or fallback fails the profile. Missing information leaves it unverified. The operator must substantiate these declarations with profile evidence.
- `motion` contains `continuous` and `unplanned_interruptions`. Set `continuous` to `true` only when the entire scored window contains the approved continuous-motion workload. Set it to `false` when that is not established. The interruption count may be `null` if unknown. A positive count fails motion continuity. Absent continuity or an unknown count leaves it unverified. Reconnect and process-restart evidence is still required by `delivery`.
- `schedule` contains `qualified` and `slots`. Provide exactly 120 × duration entries in chronological scheduled-opportunity order for the same client window. Each entry is `null` for a missed opportunity, including a source skip, or `[stream_epoch, frame_id]` for the distinct first display credited to that opportunity. Credit each identity at most once. Every credited identity must appear in the reconciled delivery ledger, fall inside the possible client windows, and have a display timestamp later than the previous credit. If the schedule contains any credits, at least one must refer to a host-cohort acquisition. An outside-only schedule is contradictory. Do not credit refresh copies.

Set `qualified` to `true` only after independently reconciling the schedule, its boundaries and each attribution against source and display evidence. Count each missed opportunity once. The scorer cannot infer attribution or source skips from first displays. Use `qualified: false` or `slots: null` when this evidence is unavailable. Malformed supplied slots are rejected even when unqualified.

The command returns `profile_disposition`, `continuity` and `motion_continuity` separately. `timing` and `scheduled_opportunities` are `null` when unverified. Both require a passing profile and motion continuity, complete qualified delivery evidence, at least one host-cohort acquisition and calibrated client-start bounds. If a first display can enter or leave the window across those bounds, both results remain unverified. When display membership is stable, the command scores cadence, pacing and opportunities over that shared set. It evaluates the best and worst possible edge-inclusive longest gap. A gap verdict that changes across possible starts is unverified. The legacy command's boundary-sensitivity calculation remains unchanged.

For eligible evidence, `timing.unique` counts qualified first displays in the half-open client window, including outside-cohort displays. Cadence passes at 119.5 unique images per second over the whole window. `motion_gap` includes both window edges and passes at 50 ms or less for every possible start. `longest_gap_min_ns` and `longest_gap_max_ns` are its best and worst possible values.

`pacing` is the nearest-rank p99 of absolute deviations of consecutive in-window unique-display intervals from exactly 1/120 s. Fewer than two displays leaves it unverified. `p99_deviation_ns_times_120` is the exact integer numerator in nanoseconds multiplied by 120. Divide by 120 to obtain nanoseconds. The inclusive limit is 2 ms. `scheduled_opportunities` passes at no more than one miss per thousand opportunities. These independent component results do not replace latency, gameplay, session-safety, endurance or reproduction gates.

## Packaged 1440p120 endurance assessment

`packaged-1440p120 <candidate-directory> <60|120> [baseline-directory]` assesses
one target at a time. It compares with the last qualified build only when a
baseline directory is supplied. Its absence is recorded explicitly. Both
attempts must have passing conditional results, matching scope, mode, limits
and condition digests, distinct revisions, installer hashes and evidence, and a
baseline qualification record. The report presents their latency bounds and
delivery metrics side by side. Independent review determines whether a change is
an improvement and whether a baseline was qualified.

Each directory contains `run.json`, `delivery.json` and `cohort.json`. The
summary uses the fields and null conventions in the
[legacy endurance procedure](../../docs/measurement/002-endurance.md#summary-fields),
with the following changes:

- `mode` is `{ "width": 2560, "height": 1440, "fps": 120 }`.
- `limits` has exactly `min_fps_tenths: 1195`, `max_gap_ns: 50000000`,
  `max_missed_per_thousand: 1`, `p99_deviation_ns: 2000000`,
  `p95_latency_ns: 30000000`, and `p99_latency_ns: 50000000`.
- `package` has `host_revision`, `laptop_revision`, `host_installer`, and
  `laptop_installer`: full lowercase 40-character revision IDs and lowercase
  64-character SHA-256 installer hashes respectively, or null if unavailable.
  Both revisions must match `revision`, and the two installer hashes must
  match the same unified installer. Record installed package evidence separately.
- `qualification_record` is a lowercase SHA-256 digest of the baseline's
  external qualification record, or null when unavailable. Its presence is an
  operator declaration requiring independent review.
- `delivery.json` is the complete 1440p120 delivery input described above,
  including its profile and scheduled-opportunity ledger. `cohort.json` is the
  existing cohort input. The command hashes their exact file bytes and compares
  them with the summary digests.

The command requires a full 3,600-second continuous-motion delivery window.
The observed scored duration must equal 3,600 seconds. A positive audio dropout
count fails the conditional assessment.
Representative gameplay with separate motion segments uses the separate
`segmented-1440p120` assessment described below. It checks matching
frame identities and outcomes, timing consistency, profile and continuity, and
retains diagnostic scorer results even when evidence conflicts. Missing files,
clocks, identities, or inconsistent ledgers leave gates unverified. Known
failures are retained. The input limits for this command are 64 KiB for the
summary and 96 MiB, 1.5 million opening containers, and 5 million commas per
ledger. Full-hour inputs can require substantial memory.

Check the [calibration input limits](#offline-clock-calibration) when preparing clock evidence.
The raw archive and calibration record digests are operator declarations. The
command checks their presence and syntax only. Independently compare those
digests with the actual retained files and validate the calibration evidence.
The command also checks attestations and timing consistency.

This is an offline conditional assessment. Digests and
attestations cannot prove provenance, completeness, actual installation or
clock quality. Preserve approved procedures, original evidence and failed
attempts. Hardware acceptance and independent reproduction remain unverified.

### Mixed-motion packaged assessment

`segmented-1440p120 <candidate-directory> <60|120> [baseline-directory]`
assesses a complete packaged hour with predeclared motion and static periods.
Run it independently for each bitrate. The existing packaged inputs and
whole-run checks still apply; set `motion.continuous` to false for a mixed
workload and provide the whole-hour schedule. Add `segments` to the
`delivery.json` object with this value:

```json
{"approved":true,"windows":[
  {"kind":"motion","start_s":30,"end_s":150},
  {"kind":"static","start_s":150,"end_s":180},
  {"kind":"motion","start_s":180,"end_s":300}
]}
```

The manifest must declare and approve these ranges before the run. The existing
`artifacts.delivery` digest binds the declaration to the delivery evidence;
retain the independent manifest, approval and evidence. `conditions.manifest`
continues to identify the manifest as in the packaged assessment.
The declaration contains at least one motion range; ranges are ordered,
non-overlapping, non-empty, half-open whole-second offsets from the host start,
within the 3,600-second window. Unspecified intervals are reported as static.
Static ranges have no motion performance requirement. All scheduled credits,
including those in static periods, must join a host-cohort capture in the same
range and may be used only once. A display crossing a range boundary receives
no credit in the other range. The declaration shares the delivery ledger's existing input limits.

Each motion range must independently pass capture latency p95 and p99,
cadence, pacing, missed opportunities and edge-inclusive 50 ms gap limits.
A failing range cannot be offset by another range. Missing clocks, possible
changes in display membership, incomplete reconciliation, unapproved or
mismatched declarations prevent a conditional pass. Whole-run interruptions,
reconnects, restarts and audio dropouts remain separate failures. The output
retains each range and the full-run findings. A missing baseline remains
unverified; comparison requires the same declaration and independent evidence.
This assessment does not establish hardware acceptance or provenance.

## Offline saved-pair startup scoring

`startup-1440p120 <input.json> <60|120>` scores one bitrate independently.
It accepts at most 1 MiB and 1,000 attempts, with the strict JSON rules used by
other scorers. The root has exactly `bitrate_mbps` (matching the selected
profile), `scope` (`simulated` or `windows_lan`), and `attempts`. Every attempt
has a unique unsigned integer `id`, `group` (`cold` or `warm`), `outcome`
(`success`, `denied`, `timeout`, or `incomplete`), `approval` (`required`,
`not_required`, or `unknown`), `unexpected_retries`, `unexpected_timeouts`,
`single_clock`, `saved_pair`, `display_qualified`, and `markers`. Counts and
booleans may be null when unknown. The last three booleans are operator
attestations. Only true supports scoring. `display_qualified` must be supported
by evidence of the first qualified display, not merely a decoder receipt.

`markers` contains exactly `connect`, `discovery`, `tcp`, `authentication`,
`approval_start`, `approval_end`, `helper`, `decode`, `display`, and `end`.
Each is an unsigned integer nanosecond reading on the **same monotonic clock**,
or null when missing. They must be in the listed order. Connect begins the
attempt, the named stages mark their completion, and end records termination.
For success, end equals display. Approval start and end bracket only the
measured human wait. Set both to null for `not_required`. An `unknown` approval state or missing
required markers prevent scoring. Do not combine unsynchronized host and
client timestamps. Raw evidence must substantiate the timeline and attestations.

The report retains each history, gaps, wall time and stage durations. It
subtracts only measured human approval time and reports nearest-rank p95 for
cold, warm and combined scored successes. A conditional pass needs at least 20
complete attempts, including both groups, combined p95 at most two seconds,
and no denial, timeout, unexpected retry or unexpected timeout. A denial, timeout, unexpected retry or unexpected timeout fails even when the
sample is too small or a group is missing. A percentile can fail only when the
sample has at least 20 attempts and includes both groups. With that sample,
missing times are treated optimistically for a failure verdict. The percentile
fails only if even treating every unscored attempt as fast cannot bring it
within the limit. Otherwise missing markers, unknown counts, incomplete attempts,
too few attempts or a missing group leave the result unverified.
The scorer does not establish hardware acceptance or production provenance.
Retain failed attempts and independently verify the procedure and evidence.

For an opt-in portable loopback check of the actual saved-pair test-request
opening and scorer CLI, run:

```sh
cargo test --manifest-path tools/latency-score/Cargo.toml --frozen --test startup_loopback -- --ignored
```

This creates and removes a disposable fixture and needs permission to bind
loopback sockets. The laptop's monotonic clock records completion of discovery,
TCP validation and peer authentication during the `TS01` test request. The
attempt is incomplete: approval, helper, decode, qualified display, retries and
timeouts are unknown. It neither measures hardware nor establishes a startup
acceptance result. The host clock, endpoints, credentials and protocol data are
not exported.
