# Local diagnostics and optional monitoring

**Status** · Proposed monitoring and support export design. The installed desktop app already provides a separate [local, per-attempt measurement report](../measurement/live-diagnostics.md#compare-the-two-histories). Its scheduled tick ordinals restart at zero for each attempt and carry no persistent identity. The result screen retains the latest 256 timing observations and per-stage maxima until dismissed or the app exits. It writes no files and sends no telemetry. The log retention and support export rules below apply to the proposed logging feature.

## Decision

Ship a useful native-client **Diagnostics** panel without a monitoring server. The native session layer owns bounded measurements; the UI reads sanitized snapshots and never receives media, raw packets, or unrestricted log access. Start with a synthetic timeline for the offline pane (#79), then validate the live source boundaries on the approved 1440p120 pair at both target bitrates (#272). This design does not change the [Playable LAN](001-playable-lan.md) acceptance gates or their [measurement protocol](../measurement/001-capture-to-presentation.md).

```text
Transport and native render callbacks
    | numeric events, typed reason codes, monotonic time
    v
Bounded per-session sampler --> sanitized snapshot --> Diagnostics panel
    |                                                   |
    | optional, separately enabled                       +--> explicit local export
    v
Loopback /metrics <-- same-host Prometheus <-- Grafana
```

## What the owner sees

Put **Diagnostics** in the connection menu. Show source (test clip or live), phase (Disconnected, Connecting, Playing, or Reconnecting), health (Unknown, Stable, or Unstable), and age since the last usable sample. Keep the recent rates and events available in the expanded panel. Show **Unavailable** per field when the current build has no trustworthy measurement; show **Unknown** for a supported field whose current sample is missing or stale, with the reason. A measured zero is neither.

| Signal | Proposed measurement | Boundary |
| --- | --- | --- |
| Decode and unique presentation rate | Count decoded pictures and first presentation markers for distinct captured frames over the actual elapsed observation window; show both in frames/s. | Do not count repeat presents as unique; label software presentation markers as such. |
| Application drops and stalls | Count explicit drops at the owning stage once per stage; report them separately. A stall starts when presentation is expected and no unique frame arrives for a policy-defined interval. Count a sustained stall once; close it at recovery or mark it ended by session teardown. | Do not sum stage counts into unique frame losses without deduplication; exclude pause, intentional idle sources, and disconnected time. Stage attribution does not establish a network cause. |
| Media arrival variation | During a continuous timestamp sequence, calculate the p95 of the absolute difference between consecutive client access-unit arrival intervals and their media timestamp intervals, both expressed in milliseconds. Use a monotonic client receive clock; require valid timestamp progression and reset on discontinuity. | Client-observed application timing variation, **not** RTP jitter or physical packet loss. Skip when meaningful media timestamps are absent. |
| Transport evidence | If available and qualified, show the current TCP RTT estimate and retransmission counter delta with its actual Windows API scope and sampling interval. | Never derive a packet-loss percentage from retransmissions, TCP byte delivery, or media gaps. Leave packet loss unavailable for the current TLS/TCP prototype. |
| Capture-to-presentation latency | Match eligible capture and presentation by frame identity, with calibrated clock offset/uncertainty or an independently calibrated equivalent. Show boundary, uncertainty and sample count. | Leave one-way latency unavailable when calibration or provenance is missing; neither RTT nor decoder duration substitutes for this measurement. |

For the first synthetic check, sample at 1 Hz with a rolling 5-second window and treat samples older than 3 seconds as stale. With an explicitly continuous fixture, classify Unstable after two consecutive fresh windows with a stall or cadence below the fixture's declared minimum; recover after three consecutive passing windows. Require a full fresh window before classification. Reset on a new session, reconnect, pause, or timestamp discontinuity; never inherit a green state from an old session. These are fixture defaults, not approved live thresholds. For a live source that can be intentionally idle, report connectivity separately and leave media health Unknown when the sampler cannot distinguish idle from a stall. Health reasons identify a symptom (e.g. low presentation cadence), not a root cause.

### Offline fixture policy boundary

The Rust `fixture_diagnostics` policy accepts complete five-second windows on a one-second timeline for a source explicitly declared continuous. The caller must supply a monotonic clock, unique presentation counts, the fixture's own minimum count, and any stall symptom already qualified by the sampler. The model accepts no per-frame input and does not compute stalls or choose a cadence for the existing four-frame preview. It ignores incomplete, future, stale, duplicate, reordered, and cross-epoch windows. A missing evaluation tick or observation gap resets hysteresis. Reset and suspend sampling at pause, reconnect, teardown, or timestamp discontinuity; do not sample intentional idle.

The offline reading is waiting, stale with age, or fresh with age, health, and a count (including an actual zero). One passing window establishes Stable from Unknown; two consecutive failing windows establish Unstable; three consecutive passing windows recover an Unstable reading. There is no sampler, Windows or WebView connection, live policy, or support for network and latency values in this module.

The no-window integration test authors a separate logical 10 Hz source with 50 required unique presentation markers per five-second window. It supplies two markers for each acknowledged logical frame, omits all markers for the five seconds after the initial clean window, and then resumes the nominal trace. Its test-only aggregator deduplicates by logical frame and counts timestamps in `(start, end]`. The expected sequence is 50, 40, 30, 20, 10, 0, 10, 20, 30, 40, 50, 50, 50 unique presentations at consecutive one-second evaluations. It checks the second failed evaluation and third recovered evaluation without inventing a stall threshold. The test advances logical time without sleeping. It does not sample the private four-frame preview, measure a renderer, or establish production throughput.

## Logs and support exports

- Use fixed event codes for state changes, connect/handshake outcome, decode and presentation failures, stalls, and teardown. Keep one current-session ring in memory (at most 256 records, ten minutes, and 128 KiB total, whichever limits are reached first). Retain the last session's terminal summary for inspection until the next session starts, diagnostics are cleared, or the app exits. Never combine histories across sessions by default.
- Display elapsed time, component, severity, and bounded enum reason; coalesce repeated errors and show an omission counter. Never include addresses, host/peer identifiers, certificate fingerprints, credentials, window titles, file paths, raw exception strings, media bytes, or exact frame IDs. Keep this boundary at event creation and again at export by serializing only the approved schema.
- Export only by explicit owner action, with a preview of included fields and destination selection. Use schema version, build version, source class, elapsed times, coarse reason codes, and aggregate measurements. Do not write automatically, attach automatically, or transmit logs. Exports are separate from Prometheus; clearing local diagnostics does not delete files already exported.

## Optional Prometheus path

Evaluate this **after** standalone Diagnostics works. It is not needed to use Stream I/O and is not part of live-stream acceptance.

- Prefer a read-only HTTP scrape endpoint on an explicit IP literal `127.0.0.1`, with a separate local setting off by default and an in-app warning that other software on the same machine can read it. No listener until explicitly enabled in the current app run; close it on disable or app exit. A port collision shows a local error and does not widen binding or affect streaming. Restrict it to a bounded, fixed metrics response, reject unexpected hosts/origins, and export no runtime debug/control endpoints, CORS access, or log route.
- For a remote dashboard, keep the scraper on the same OS network stack as the exporter and have Grafana query an **existing authorized Prometheus API** through its approved secure route. If the only available scraper is remote and cannot use an approved local collector, leave the feature off; a separate integration design must address access control and deployment. No Stream I/O LAN listener, firewall changes, discovery, push/remote write, installed service, or external credentials in this design.
- Keep labels absent unless fixed semantic enumeration is required. No labels for peer, address, hostname, build, vendor, session, frame, or error string. Prometheus adds scrape labels such as job and instance externally; use a neutral job and loopback target and review any central relabeling separately. A metric never carries logs.

### Proposed metric contract

| Metric | Type | Meaning |
| --- | --- | --- |
| `streamio_session_active` | Gauge | 1 when the client has a playing session, 0 otherwise. Scrape reachability and native session state are separate. |
| `streamio_metrics_sample_age_seconds` | Gauge | Age of the latest usable native snapshot; absent if none. |
| `streamio_frames_decoded_total` | Counter | Decoded picture count during the current process lifetime while collection is active. |
| `streamio_frames_presented_unique_total` | Counter | First qualifying presentation markers over the same lifetime; software marker unless separately qualified. |
| `streamio_frames_dropped_total{stage="decode|present"}` | Counter | Explicit stage-classified application drops; two enumerated values, never a network-loss rate. |
| `streamio_presentation_stalls_total` | Counter | New stall intervals over the current process lifetime, not repeated samples in one stall. |

Counters are monotonic within a process and do not reset on reconnect or re-enable; a process restart resets them. Do not expose an unsupported counter until it has an actual measurement source. Do not interpret counters as a fresh stream when the session is inactive, the scrape is down, or the snapshot is stale. Use `rate(streamio_frames_presented_unique_total[1m])` for the Grafana trend where at least two scrape samples exist; query connectivity and freshness separately. Grafana should mark missing data rather than projecting zero. Defer latency histograms, transport RTT/retransmit export and any alert thresholds until their native sampling contracts are exercised.

## Acceptance checks for future implementation

1. Replay a clean fixture, then bounded drops/stalls, recovery, stale observations, and reconnect with a fake monotonic clock. Assert Unknown → Stable → Unstable → Stable, window thresholds, independent sample freshness, and reset on a new session. Include idle, absent transport stats, discontinuity, repeated frames, teardown during a stall, and known zero vs unavailable.
2. Open the client without Prometheus or Grafana; Diagnostics stays usable. Test queue saturation, session isolation and export cancellation. Feed sensitive canaries into the synthetic event source and verify none reach UI, logs, metrics, or saved export.
3. For the later exporter, verify default-off, restart-default-off, explicit bind, port conflict, non-loopback unreachability, disable/exit cleanup, bounded responses and strict allowlist. Check counter resets, reconnects and missing values using synthetic traffic. Verify Grafana obtains data only from the test scraper and can distinguish stale or missing from zero.
4. Record test evidence by environment. Simulated transitions and successful scraping cannot establish transport, display, or physical LAN performance on the owner’s equipment.

References: [Prometheus metric and label naming](https://prometheus.io/docs/practices/naming/), [Prometheus security model](https://prometheus.io/docs/operating/security/), and [Grafana Prometheus data source](https://grafana.com/docs/grafana/latest/datasources/prometheus/).
