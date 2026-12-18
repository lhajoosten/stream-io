# Playable LAN · 1440p120

Install Stream I/O on two Windows PCs, pair once, select the saved gaming PC and play on the laptop. The host approves the display, audio and input. Disconnecting leaves the game running. No cloud service or internet access is required.

## Roadmap

| Milestone | Outcome |
| --- | --- |
| v0.5.0 · Reliable play | Diagnose the installed path, correct measured bottlenecks, integrate sound and controls, then qualify both profiles below. Provide local performance diagnostics and a sanitized report. |
| v0.6.0 · Everyday play | Prototype the complete host and laptop journey during diagnostics. Validate accessibility and recovery before building the redesigned apps. Explore game launch, controllers, Wake-on-LAN and display selection. |
| v0.7.0 · Advanced streaming | Evaluate adaptive bitrate, newer codecs, HDR and virtual displays against the qualified baseline. Select features based on measured benefit and device support. |

[Track the release](https://github.com/lhajoosten/stream-io/issues/331). Later features are candidates. Keep 1080p60 and 1440p60 as controls and explicit compatibility options where supported. Neither qualifies a 120 fps profile.

## Diagnostics first

Start with [live desktop measurements](https://github.com/lhajoosten/stream-io/issues/323). Compare matching installed pairs from v0.4.0-rc.9, v0.4.1, v0.4.2 and v0.4.3 where available and approved. No version is presumed healthy. Repeat the same moving workload at both targets and at 1440p60 with its actual settings recorded. Hold devices, drivers, power, network, display configuration and workload constant. Record build and package hashes, negotiated settings, payload rate, duration and failures. Separate upgrade effects from clean installs.

Trace discovery, authentication, user approval, stream startup and first display separately. Correlate scheduled ticks, new captures, repeated images, conversion, encode, send, acknowledgement waits, receive, decode and display. Record queue depth and age, gaps, waiting screens and drops by reason. A skipped tick alone cannot establish packet loss. Use bounded local data without content, credentials, device identifiers or raw input. Compare one change at a time before choosing transport, rendering or pacing changes.

## Acceptance

Qualify **2560 × 1440 at 120 fps** on a 120 Hz output independently at **60 Mbps** and **120 Mbps** video targets. Record actual throughput separately. No silent fallback or averaging across profiles. Start on wired Ethernet and report Wi-Fi separately. Use the RTX 4080 / Ryzen 9 7900X / 64 GB host and intended laptop. Record OS, adapters, drivers, hardware codec use on both machines, topology, refresh and scaling.

Follow the [owner-operated procedure](../operations/physical-test-handoff.md). Before testing, approve the game and repeatable continuous-motion workload, warm-up, sample windows, limits, clock calibration, drain and coverage requirements. Use nearest-rank percentiles. Retain failed trials. Missing evidence leaves a gate unverified.

| Gate | Required result per profile |
| --- | --- |
| Connect | On a saved pair, p95 ≤ 2 seconds from Connect to first displayed frame, excluding only documented human approval time. Include discovery and authentication. Run at least 20 attempts including cold and warm starts, report both groups and wall time, and fail on an unexpected timeout or retry. |
| Motion | During continuous motion, ≥119.5 unique images displayed per second over the window. At most 0.1% of scheduled frame opportunities may lack a distinct displayed image. Count each missed opportunity once, including source skips. Exclude refresh copies from delivery credit. |
| Pacing | During motion, p99 absolute deviation of consecutive unique display intervals from 1000/120 ms ≤ 2 ms. No unplanned gap over 50 ms during active motion or unplanned interruption during play. Report static periods separately. |
| Latency | [Capture to first qualified display](../measurement/001-capture-to-presentation.md) ≤ 30 ms p95 and ≤ 50 ms p99 including uncertainty. Paints, submissions and decoder receipts alone cannot establish display. Report input latency separately. |
| Gameplay | Synchronized game audio without audible gaps or progressive drift. Record detection method, mute and teardown. Exercise approved keyboard and mouse presses, motion and releases. |
| Session safety | Authenticate and encrypt media, control and input. Test denial, unpaired and revoked devices, interruption and disconnect. Clear the picture and release held inputs on loss of authority. After loss of authority require fresh approval. For Test series, one host grant permits consecutive authenticated view-only 15-second 1440p120 tests at 60 or 120 Mbps on the selected display while the host app stays open. Host Stop, close, revocation or a mismatched display ends access. |
| Endurance | Sustain all applicable limits for 60 uninterrupted minutes of representative gameplay with audio and input per profile. Include declared continuous-motion segments. Record resource trends and teardown. A reconnect or process restart fails the run. |
| Reproduction | Independently repeat on the exact packaged candidate and device pair. Preserve sanitized results, settings and reproduction steps. Compare against the last qualified build when available before release. |

The [legacy endurance tool](../measurement/002-endurance.md) covers 1080p60 only. Extend and verify scoring for both profiles before claiming automated qualification. Portable tests and generated scenes cannot establish hardware acceptance.
