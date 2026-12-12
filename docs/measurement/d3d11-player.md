# Compare laptop players with generated motion

This is an owner-operated test plan for [#298](https://github.com/lhajoosten/stream-io/issues/298).
Wait until the change lands and a reviewed build containing it is available.
Use the [physical handoff](../operations/physical-test-handoff.md) for each run.
Get both owners’ approval for the paired PCs, synthetic encode and playback,
private LAN, observations and results to keep. No remote access, tool installs,
desktop capture, audio or input. Mark missing prerequisites **NOT RUN**.

## Run three console tests

Use each build’s [hardware test guide](../release/hardware-test-guide.md),
steps 1–4, including verification, pairing, adapter checks and console settings.
Skip the First Run motion test. Match builds on both PCs for each row.
Recheck both installations and codec pins when changing builds. Keep
the same adapters, drivers, power mode, LAN, background load, panel refresh
and unobscured player size throughout.
Use **Balanced** every time (900 scheduled ticks, 1920 × 1080 at 60 Hz,
8 Mbps requested).

| Run | Build on both PCs | Laptop command in step 4 | Expected laptop count |
| --- | --- | --- | --- |
| A | v0.4.0-rc.3 | As printed | `local_software_paints` |
| B | Candidate with #298 | As printed | `local_software_paints` |
| C | Same candidate as B | Append `--d3d11` after `$decoderPin` | `local_dxgi_accepts` |

Use the gaming PC command as printed in each build’s guide. Approve
there first, then on the laptop within 60 seconds. Check each prompt
against the plan. In the laptop report, expect `presenter=gdi` in B and
`presenter=d3d11` in C. RC.3 has no D3D11 player option.

With permission, use Task Manager → Details at normal update speed. Read CPU %
only for your own laptop `video-decode.exe` at about 3, 6 and 9 seconds after
motion starts. Keep the player visible. Record each sample or **unknown** if
obscured, missed or ambiguous. These rounded samples include decode and
validation and can miss short spikes.

Require exit 0 and `live_synthetic=complete` on both PCs. Reconcile pictures,
payload bytes, probes and source ticks privately. On interruption or mismatch,
follow [stop and recovery](../release/hardware-test-guide.md#stop-recover-or-uninstall).
Record the failed stage if known. Laptop exit 6 means D3D11 failed or was
unavailable. Exit 7 means device loss. There is no automatic fallback.
Verify cleanup and get fresh approval before any new run.

## Compare the results

Keep one approved row per attempt with the full source commit, Windows and
driver versions, GPU models, conditions, outcome, CPU samples and these
[laptop diagnostics](live-diagnostics.md).

- Record `pictures`, `skipped_source_ticks`, `decoded_pictures`, the distinct
  count above and `withheld_paints` or `withheld_dxgi_accepts`. Count skipped
  source ticks separately from decoded pictures without credit.
- Record the window duration, credits per second, `paint_gap_p95_us` or
  `dxgi_accept_gap_p95_us`, and sample count and p95 for `decoded_to_paint`
  or `decoded_to_dxgi_accept`. Include `longest_gap_with_edges_us` and
  `software_stalls` (gaps over 100 ms including startup and drain).
- Mark actual queue depth and hardware codec attribution **unknown**. The
  console exposes neither. Queue limits and GPU activity cannot establish them.

Compare A to B for build changes and B to C for player changes. Flag different
source counts and workload drift. One short run per mode cannot establish a
speedup. GDI paint and accepted DXGI submission are distinct software events.
Neither proves scanout or [physical latency](001-capture-to-presentation.md).
Share only approved, sanitized summaries. Exclude identifiers and raw logs.
