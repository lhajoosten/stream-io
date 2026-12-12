# Compare laptop players with generated motion

On **High Quality** in RC.4, the owner reported steady colors with slight
stutter on D3D11 (787 DXGI acceptances for 900 verified pictures) and smooth
motion on GDI (900 paints). That report cannot explain the 113 misses.
The RC.5 candidate gives the [experimental player](https://github.com/lhajoosten/stream-io/issues/298)
up to 4 ms to wait for the swap chain on each new picture. Use a reviewed
build for the [pacing retest](https://github.com/lhajoosten/stream-io/issues/300).

Use the [physical handoff](../operations/physical-test-handoff.md) for each run.
Get both owners’ approval for the paired PCs, synthetic encode and playback,
private LAN, observations and results to keep. No remote access, tool installs,
desktop capture, audio or input. Mark missing prerequisites **NOT RUN**.

## Run two matched tests

Follow steps 1–4 of the [hardware test guide](../release/hardware-test-guide.md).
Use the same build on both PCs and choose **High Quality** on both for
each run (900 scheduled ticks, 1920 × 1080 at 60 Hz, 12 Mbps requested).
Select **GDI (reference)** first and **D3D11 (experimental)** second on
the laptop. Keep the adapters, drivers, power mode, LAN, background load,
panel refresh and unobscured player size fixed. Watch for stutter in the
moving box and counter, and any flicker in the stationary bars. Compare
both final results before closing. Confirm cleanup and renew approval
between runs.

### Optional console runs

For detailed timings, run a separate pair using the console settings and
commands in step 4. Replace `Balanced` with `'High Quality'` **on both PCs**
for both runs. Change only the laptop command for the second run.

| Laptop player | After `$decoderPin` | Laptop report | Distinct count |
| --- | --- | --- | --- |
| GDI | No flag | `presenter=gdi` | `local_software_paints` |
| D3D11 | Append `--d3d11` | `presenter=d3d11` | `local_dxgi_accepts` |

Approve on the gaming PC first, then on the laptop within 60 seconds.
Check each prompt against the plan.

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

## Check the connection

After each successful First Run test, record the
[connection results](https://github.com/lhajoosten/stream-io/issues/301)
on **both PCs**. Each p95 is the nearest-rank 95th percentile in milliseconds.
Both PCs use the same [picture probes](../../prototypes/lan-video-contract/native-session/LIVE-TEST.md#read-the-timing-report)
for these timings, excluding PRE, END and POST. Invalid timings are unavailable.

- **Picture exchange latency p95** uses one host interval per picture,
  from send through reading its acknowledgment (`h4 - h1`). It includes laptop
  framing, the decoder pipe write and waits while the host may send the
  next picture. It cannot isolate network latency or measure display delay.
- **Arrival jitter p95** uses each consecutive pair of pictures. Take
  the absolute difference between their arrival interval on the laptop
  (`c2`) and their send interval on the host (`h1`). Convert each interval
  on its own clock. Pictures sent 16 ms apart and received 20 ms apart
  give one 4 ms sample. There is one fewer sample than pictures. A single
  picture gives no jitter result.

**Local TCP bytes retransmitted** counts bytes each PC resent on this
connection. Windows supplies a local counter sampled just before PRE and
after POST. Keep the two directions separate. Zero means no retransmitted
bytes recorded. Missing or decreasing counters give **Unavailable**.

**Packet loss (%)** is always unavailable. TCP can recover missing data,
and neither resent bytes nor skipped source ticks give a loss rate.

Compare timings alongside the local player counts. A high jitter value
can reflect delays in the network or on either PC. A presentation miss
can occur even when the laptop receives every picture.

## Compare the results

Record the distinct count and both rates from each successful laptop test.

- The full test rate divides the count by the test interval including
  startup and drain. Compare rates from the same tool. First Run measures
  between PRE and POST probe receipts. The console uses PRE and END replies.
- **Active paint rate** and **Active submission rate** use
  `(count - 1) / (last - first)` with the first and last credited laptop
  marker times in seconds. This includes gaps between markers. With fewer
  than two markers or no valid positive span, record **Unavailable**.
  To calculate it from console output, use the seventh field after `frame`,
  skip missing markers (`-`) and convert microseconds to seconds.

Only the laptop’s generated motion test with D3D11 reports **D3D11 misses**.
The six counts must sum to verified pictures minus accepts
(`withheld_dxgi_accepts`). Zero means none. A missing breakdown is unavailable.

| First Run | Console | What prevented credit |
| --- | --- | --- |
| Readiness timeout | `gpu_miss_readiness` | Swap chain was still unavailable at the readiness check. |
| DXGI busy | `gpu_miss_busy` | `Present` returned `DXGI_ERROR_WAS_STILL_DRAWING`. |
| Occluded | `gpu_miss_occluded` | DXGI reported occlusion. |
| Hidden | `gpu_miss_hidden` | Player hidden or minimized, or picture decoded before restore. |
| Superseded | `gpu_miss_superseded` | More than six ticks behind, or at least 500 ms old since decode. |
| Other | `gpu_miss_other` | Another skip, such as a layout change during submission. |

For console runs, keep one approved row per attempt with the full source
commit, Windows and driver versions, GPU models, conditions, outcome, CPU
samples and these [laptop diagnostics](live-diagnostics.md).

- Record `pictures`, `skipped_source_ticks`, `decoded_pictures`, the distinct
  count above and `withheld_paints` or `withheld_dxgi_accepts`. Count skipped
  source ticks separately from decoded pictures without credit.
- Record the window duration, credits per second, `paint_gap_p95_us` or
  `dxgi_accept_gap_p95_us`, and sample count and p95 for `decoded_to_paint`
  or `decoded_to_dxgi_accept`. Include `longest_gap_with_edges_us` and
  `software_stalls` (gaps over 100 ms including startup and drain).
- Mark actual queue depth and hardware codec attribution **unknown**. The
  console exposes neither. Queue limits and GPU activity cannot establish them.

Flag different source counts and workload drift. One short run per mode
cannot establish a speedup. GDI paint and accepted DXGI submission are
distinct software events.
Neither proves scanout or [physical latency](001-capture-to-presentation.md).
Share only approved, sanitized summaries. Exclude identifiers and raw logs.
