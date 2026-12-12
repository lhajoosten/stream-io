# Compare laptop players with generated motion

In the owner’s [RC.5 High Quality tests](https://github.com/lhajoosten/stream-io/issues/300)
both players verified all 900 pictures. GDI painted 900. DXGI accepted 784
and the other 116 missed swap-chain readiness. Both tests showed roughly
150 ms picture exchange p95 and 136 ms arrival jitter p95. The 4 ms wait
in RC.5 left the [experimental player](https://github.com/lhajoosten/stream-io/issues/298)
close to its RC.4 result of 787 accepts. These runs don’t identify the
source of the jitter or show which pictures reached the panel.

RC.6 waits for a DXGI slot or window messages within the remaining time
for a fresh picture at 60 Hz. Check whether more pictures earn credit
**and** the gaps between them shrink. Watch for any increase in decoder
handoff time or skipped source ticks that might indicate a new backlog.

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

Record the [connection results](https://github.com/lhajoosten/stream-io/issues/303)
on both PCs. Each p95 is the nearest-rank 95th percentile, displayed in
milliseconds in the app. Both PCs use the
same [picture probes](../../prototypes/lan-video-contract/native-session/LIVE-TEST.md#read-the-timing-report)
for these timings, excluding PRE, END and POST. Invalid timings are
unavailable. The local TCP counters below come from each PC separately.

| App | What it measures |
| --- | --- |
| Picture exchange latency p95 | Host send start to reading the reply (`h4 - h1`). Includes transfer, laptop handoff and any host delay while sending the next picture. |
| Decoder handoff p95 | Laptop receipt after framing to starting the reply (`c3 - c2`). Includes waiting for capacity and writing the decoder pipe. Decoding can finish later. |
| Send gap p95 | Spacing between consecutive host send starts (`h1`). |
| Arrival gap p95 | Spacing between consecutive complete laptop reads (`c2`). Data can wait in a socket while the laptop handles an earlier picture. |
| Arrival jitter p95 | Absolute difference between arrival and send gaps **for each pair**, ranked after taking the differences. |

Each spacing or jitter result uses one fewer sample than the picture count.
A single picture gives no spacing or jitter result. Convert intervals on
their own clocks. For example, pictures sent 16 ms apart and received
20 ms apart give one 4 ms jitter sample. Subtracting the two p95s would
generally give a different answer.

**Local TCP RTT snapshot** is Windows’ round-trip estimate for that socket
after POST. A missing or zero estimate is unavailable. This single sample
can miss spikes during motion. **Local TCP bytes retransmitted** is the
increase in outgoing bytes resent between the samples just before PRE and
after POST. Missing or decreasing counters give **Unavailable**. Zero
means no retransmitted bytes recorded. **Packet loss (%)** stays unknown.

For a large gap, check the matching console probe rows if available.
A long send gap means the host was already sending unevenly. In RC.6
the host checks for replies while awaiting another encoded picture.
With two pictures in flight, it still needs the oldest reply before
sending again. Check prior replies for delays. A long
handoff can delay the next laptop read. If both are short but arrivals
are uneven, check TCP evidence and laptop scheduling. These probes cannot
isolate transit time or assign all jitter to the LAN. Don’t add or subtract
percentiles to estimate a missing stage.

## Check the video engines

On the gaming PC record **GPU video encode**. On the laptop record **GPU
video decode** for both players. Windows GPU Engine counters track the
local codec process and the matching engine type. Record active intervals
over valid intervals, for example 8 of 12. An active interval had nonzero
activity on at least one matching engine. This ratio measures how often
activity was observed. It does not measure GPU utilization or the fraction
of pictures accelerated.

Missing counters or no valid samples mean **Unavailable**. Zero active
intervals means no activity observed in those samples. Short bursts can
be missed. Neither result proves software fallback. Even positive samples
cannot identify the adapter or certify every stage of a hardware path.

## Compare the results

Record counts, rates and gaps from each successful laptop test.

- The full test rate divides the count by the test interval including
  startup and drain. Compare rates from the same tool. The app measures
  between PRE and POST probe receipts. The console uses PRE and END replies.
- **Active paint rate** and **Active submission rate** use
  `(count - 1) / (last - first)` with the first and last credited laptop
  marker times in seconds. This includes gaps between markers. With fewer
  than two markers or no valid positive span, record **Unavailable**.
  To calculate it from console output, use the seventh field after `frame`,
  skip missing markers (`-`) and convert microseconds to seconds.
- **Paint gap p95** or **Submission gap p95** measures spacing between
  consecutive credited markers. A skipped picture can lengthen the gap.
  Fewer than two markers give no gap result.

Only the laptop’s generated motion test with D3D11 reports **D3D11 misses**.
The six counts must sum to verified pictures minus accepts
(`withheld_dxgi_accepts`). Zero means none. A missing breakdown is unavailable.

| App | Console | What prevented credit |
| --- | --- | --- |
| Slot not ready | `gpu_miss_readiness` | The swap chain had no slot when the readiness check ended. |
| DXGI busy | `gpu_miss_busy` | `Present` returned `DXGI_ERROR_WAS_STILL_DRAWING`. |
| Occluded | `gpu_miss_occluded` | DXGI reported occlusion. |
| Hidden | `gpu_miss_hidden` | Player hidden or minimized, or picture decoded before restore. |
| Superseded | `gpu_miss_superseded` | More than six ticks behind, or at least 500 ms old since decode. |
| Other | `gpu_miss_other` | Another skip, such as a layout change during submission. |

**Slot wait p95** includes immediate polls (zero wait) for distinct video
slot attempts. Expired waits and the message wake limit explain subsets
of readiness misses. Don’t add them to the six counts. A picture already
behind its schedule can get just one poll.

### Read DXGI observations

Compare [**Matched video presents**](https://github.com/lhajoosten/stream-io/issues/304)
with accepted submissions. The decoder matches Windows frame statistics to
individual accepted video pictures.
A match is stronger evidence than acceptance alone. A missing match can
result from sparse sampling, unsupported statistics or timing at shutdown.
Don’t count unmatched pictures as dropped.

Record **Valid gaps** and **Refresh gap p95** together. Each valid gap
counts refresh periods between matched pictures in a continuous sequence.
Redraws and breaks in the statistics can interrupt the sequence. A gap
of two means the refresh counter advanced by two. With no valid gaps
the percentile is unavailable. Sparse coverage can hide stutter, and
refresh periods can vary in duration. These counters cannot establish
a precise display timestamp or a panel frame rate.

### Record a console run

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
- Record the [connection and engine samples](../../prototypes/lan-video-contract/native-session/LIVE-TEST.md#read-the-timing-report)
  on each PC. For D3D11 include readiness details and refresh gap coverage.
  Leave actual queue depth and per-picture hardware attribution **unknown**.

Flag different source counts and workload drift. One short run per mode
cannot establish a speedup. GDI paint and accepted DXGI submission are
distinct software events. Neither proves scanout or [physical latency](001-capture-to-presentation.md).
Share only approved, sanitized summaries. Exclude identifiers and raw logs.
