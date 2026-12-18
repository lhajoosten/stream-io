# Endurance and independent reproduction

This offline check supports the historical 1080p60 gameplay window only.
It cannot qualify the [current 1440p120 targets](../spec/001-playable-lan.md#acceptance)
or their two latency percentiles. Follow [C1–C3](001-capture-to-presentation.md) for
approval, clocks, matching, collection, archive and independent reproduction.
The only supported latency endpoint here is first qualified Windows display
feedback. The only supported clock method is the measured QPC probe mapping
in C2. Obtain approval of the settings and limits before gathering results.

## Rehearse locally

From the repository root with Rust 1.100.1, fetch the locked dependencies and
run the simulator and scorer tests.

```sh
cargo fetch --locked --manifest-path tools/latency-score/Cargo.toml
cargo run --frozen --manifest-path tools/latency-score/Cargo.toml -- simulate-endurance
cargo test --frozen --manifest-path tools/latency-score/Cargo.toml --test endurance
```

The simulator builds two bundles in memory and runs the endurance scoring
logic on them. Each synthetic hour has 216,000 captures at 60 Hz with exact
identity, no omissions or interruptions, simulated timing error of ±1 ms,
and modeled first-display delays of 9 and 10 ms. Expect all-capture p95
intervals of [8, 10] and [9, 11] ms, a conditional comparison pass and
`hardware_acceptance: unverified`. All attestations, probe counts, digests
of external records and environment details in this rehearsal are simulated.
It makes no measurement of a device, gameplay or elapsed wall time.

## Supply records

Keep a separate immutable directory per attempt, including aborted runs.
Hash and preserve the original evidence independently. Run the CLI for every
attempt and retain the output alongside its summary digest. Never combine
fragments, discard failed attempts or select a successful replacement after
seeing results. Supply an optional second directory for the independent repeat.

```sh
cargo run --frozen --manifest-path tools/latency-score/Cargo.toml -- endurance original
cargo run --frozen --manifest-path tools/latency-score/Cargo.toml -- endurance original repeat
```

Use regular UTF-8 JSON files with unique keys, exact unsigned 64-bit integer
numbers and no extra fields. Use compact JSON for the large files. The CLI
reads only three fixed filenames in each directory. It does not follow
individual file symlinks. Keep paths, personal data, device identifiers,
credentials, raw inputs, traces, images and audio out of the bundle.

- `run.json` (64 KiB maximum) contains the summary below.
- `delivery.json` and `cohort.json` (32 MiB each) are the [existing scorer
  inputs](../../tools/latency-score/README.md), covering the **same**
  hour. Each file is bounded to 300,000 opening brackets and braces combined
  and 1,500,000 commas before JSON decoding. The 216,000-frame rehearsal
  fits these bounds. Run each standalone CLI on the same files to reproduce
  the full reports, including the delivery bins and gaps.

### Summary fields

All keys are required. Use JSON `null` for an unavailable leaf value, except
for `scope`, which is mandatory. Missing evidence stays unverified. Keep
the prescribed existing boolean conventions inside the two scorer inputs.
The [simulator source](../../tools/latency-score/src/simulate.rs) shows how
the rehearsal assembles the summary and both ledgers.

| Top-level key | Value |
| --- | --- |
| `scope` | `simulated` for any rehearsal, model or fixture, or `windows_lan` for actual integrated gameplay on the named pair. |
| `attempt`, `operator` | Distinct numeric aliases per attempt and per operator within this comparison. Reuse an operator's alias if they operated both runs. |
| `revision` | Full 40-character lowercase Git commit ID of the integrated build on both machines. Leave unknown for mixed or untracked builds. |
| `mode` | Object with actual `width`, `height`, `fps`. The objective requires 1920, 1080 and 60 respectively, from capture through rendering. |
| `limits` | Object with approved `min_fps_tenths`, `max_gap_ns`, `max_drop_percent`, `target_ns`. Only the [existing scorer profile](../../tools/latency-score/README.md#proposed-manifest-for-1080p60) is implemented. Different or absent limits leave the measurements unverified. |
| `conditions` | Object with lowercase SHA-256 digests of the approved `manifest` and actual redacted `machines`, `drivers`, `topology`, `workload`, `display`, `codec`, `protocol`, `procedure` records. |
| `artifacts` | Object with lowercase SHA-256 digests of the attempt's `raw` evidence archive, `calibration` record, and exact file bytes of `delivery` and `cohort` inputs. Use null and omit an unavailable file. |
| `counts`, `observations`, `attestations` | Objects specified below. |

Use the same frozen serialization of each condition record for both attempts.
Include C3 machine and Windows builds, adapters and hardware codec selection,
network medium and background load, workload revision and motion schedule,
panel and presentation configuration, capture backend, encoding settings,
trust configuration, measurement tools and revisions, window and clock policy.
Keep attempt-specific timestamps, probe observations and run IDs in the
separate evidence archive. A changed condition or revision prevents comparison.

**Counts** are unsigned integers. Use `observed_ns` for continuous scored time
excluding warm-up and drain. Use `reconnects`, `process_restarts`,
`interruptions` and `crashes` for events on either endpoint. Supply
`audio_dropouts` even when zero. This count is reported without imposing a
dropout threshold. Supply `valid_probes` for the number of accepted calibration
probes, including valid holdouts. Fewer than three cannot provide even
one anchor before and one after a capture plus a separate C2 holdout.
A count alone cannot establish calibration quality. Verify actual coverage,
cadence, holdouts and acceptable error against the approved manifest.
Supply `timing_error_ns` for a conservative run-wide upper bound on the
change in mapped offset from the start plus remaining marker and conversion
error. Preserve the actual calibration and per-frame bounds.

**Observations** are booleans. A definite false records failure of that
behavior. Use null for an unobserved behavior.

- `representative_gameplay`, `video_active`, `hardware_encode` and
  `hardware_decode` cover the continuous integrated workload and selected
  hardware paths with positive device evidence.
- `paired`, `authenticated`, `encrypted_media_and_control` and
  `unauthorized_rejected` cover the current session, including input, and
  independent rejection tests for unpaired or revoked devices.
- `audio_started`, `audio_sustained`, `audio_audible` and `audio_stopped`
  cover host game audio heard at the laptop through teardown.
- `input_active`, `key_press_release`, `mouse_press_release`, `mouse_motion`
  and `disconnect_cleanup` cover authorized gameplay and release cleanup
  after the scored window.
- `host_teardown` and `client_teardown` cover clean shutdown on both machines.

**Attestations** are booleans. Set true only with evidence for
`manifest_approved` in advance, `conditions_as_declared`,
`markers_qualified` for capture initiation and first display, `clock_qualified`
under C2 including coverage and holdouts, `dropout_method_recorded` and
`resource_trends_recorded`. Retain the supporting methods, results and any
deviations separately for independent review.

## Interpret the report

Exit 0 prints a JSON report, including on failure or uncertainty. Invalid
schema, malformed input or exceeded size limits exit 2 with a redacted
diagnostic. Missing or digest-mismatched scorer files are excluded and
reported as gaps. A missing summary requires a new invocation with the
original summary restored.

Each attempt retains its summary SHA-256, counts, compact conditional scorer
outputs, `failed` and `unverified` findings. Known failures, including any
interruption, restart, reconnect, crash or less than 3,600 seconds, take
precedence over gaps. The CLI checks the delivery duration, continuity
counters, approval, cohort size and every epoch/frame identity and outcome.
The declared host seconds, display timestamps, latency bounds and timing
error must admit a common mapped window start and nondecreasing capture
times in frame ID order within each epoch. First displays can be reordered.
An outside image with an ID above the last scored ID in its epoch must allow
a capture at or after the mapped window end, accounting for timing error.
This lower bound does not apply to warm-up captures or epochs without scored
IDs. This coarse consistency check cannot reconstruct a frame join or
calibrate clocks. Conflicting ledgers and unqualified clocks prevent use of
the affected measurement verdicts. Raw scorer results remain visible for
diagnosis.

The comparison requires the same scope, revision, conditions, mode and
limits. Reused attempt or operator aliases, repeated artifact digests or
identical scored rows even after reordering leave comparison unverified.
Without an independent repeat only the original is assessed. A conditional
comparison pass requires both attempts to pass separately.

**Hardware acceptance always remains unverified.** Digests can link files
and flag reuse. They cannot prove who collected them, whether records are
complete or whether the external declarations are true. A distinct verifier
must inspect the approved manifest and underlying archive, repeat the joins
and scoring, and independently reproduce the run on the target Windows pair
before the physical gate can close.

## Owner-reported physical baseline

On 2026-12-13, the owner reported that the physical 1080p60 baseline
succeeded on the intended Windows PCs. The installed build and measurements
are unavailable. Formal hardware verification remains open.
