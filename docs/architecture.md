# How Stream I/O works and what a change can break

This is a map of the installed desktop share at rc.4 (`1e02a39`) and the test paths around it. The [playable LAN spec](spec/001-playable-lan.md) defines the destination. The [hardware test guide](release/hardware-test-guide.md) describes the product a user can actually run today.

**Start with one picture.** The gaming PC turns a desktop image into compressed video. The laptop turns the video back into pixels. Each end has a Rust process that manages the session and a C++ process that talks to Windows video APIs. The laptop tells the PC when it has handed a picture to its decoder. That message does not tell the PC when the user saw the picture.

```mermaid
flowchart LR
  subgraph PC [Gaming PC]
    A[Approved display] --> B[Capture and encode]
    B -->|Local pipe| C[Rust sender]
  end
  subgraph Viewer [Laptop]
    D[Rust receiver] -->|Local pipe| E[Decode]
    E --> F[Read back and convert]
    F --> G[Window paint]
    G -. receipt .-> D
  end
  C -->|Authenticated video| D
  D -. acknowledgement after handoff .-> C
  C -. saved reports after teardown .-> D
```

## Read this path first

| Question | Entry point | What it owns |
| --- | --- | --- |
| What did the user select? | [DesktopHome](../apps/laptop/src/setup/DesktopHome.tsx), [stream options](../apps/laptop/src/setup/StreamOptions.tsx), [bridge](../apps/laptop/src/setup/bridge.ts) | The same setup frontend serves both roles. Profile, duration, display, opt-in and stop commands cross a native boundary. |
| Which code starts the share? | [Desktop worker](../apps/laptop/src-tauri/src/bin/setup_window/desktop.rs) → [Share](../crates/session/src/live/share.rs) | Follow `Job::execute` → `run_window_traced` → `execute_measured`. Selection, role-specific helper hashes, approval and lifecycle meet here. |
| Can these machines communicate? | [First run](../crates/session/src/first_run.rs), [discovery](../crates/session/src/discovery.rs), [policy](../crates/session/src/policy.rs) | Enrollment establishes trust. Discovery finds the current endpoint. Each connection must authenticate. A saved enrollment alone never approves capture. |
| Who stops a stuck helper? | [Supervisor](../crates/session/src/live/supervisor.rs) and [transfer worker](../crates/session/src/live.rs) | The supervisor owns child lifetime, cancellation, progress deadlines and teardown. The worker performs the transfer. A failure at one end may appear as EOF on the other. |
| Where do pixels originate? | [Share helper](../prototypes/windows-video/encode/share.cpp) → [display capture](../prototypes/windows-video/encode/display_capture.hpp) → [encoder](../prototypes/windows-video/encode/encoder.hpp) | DXGI acquires an approved surface. D3D11 converts it to NV12. Media Foundation produces H.264. Follow `encode_paced` → `read_output` → `ShareSource::frame`. |
| Why can the host stop sending? | [Pipe framing](../crates/session/src/live/wire.rs), [120 fps pipeline](../crates/session/src/live/pipeline.rs), [timing](../crates/session/src/live/timing.rs) | Two outstanding pictures at 120 fps. At capacity the sender waits for the oldest ACK before another read. A blocked reader can back up the encoder pipe. The 60 fps path exchanges one picture at a time. |
| Why can the laptop stop accepting pictures? | [Decoder credits](../crates/session/src/live/decoder.rs), [decoder](../prototypes/windows-video/decode/main.cpp), [window](../prototypes/windows-video/decode/player_window.hpp) | A 16-picture limit bounds unreported work. The receiver reserves capacity and writes to the decoder before ACK. Decoder receipts release capacity. The installed software path copies an NV12 texture, maps it, converts to BGRA and paints through GDI. |
| Where did the evidence come from? | [Native markers](../prototypes/windows-video/desktop_trace.hpp) → [Rust trace](../crates/session/src/live/trace.rs) → [reports](../apps/laptop/src-tauri/src/bin/setup_window/reports.rs) → [archive](../apps/laptop/src-tauri/src/bin/setup_window/archive.rs) | The worker collects local observations. [Collection](../crates/session/src/live/collection.rs) transfers retained reports separately after sharing. Match run key and tick, never subtract device clocks. |

### Why the folders are confusing

At the baseline, 385 tracked Rust, C++ and TypeScript files (`.rs`, `.cpp`, `.hpp`, `.ts`, `.tsx`) total 96,343 lines including tests. Three directories account for 66,730 lines. These counts describe the reading surface, not code quality.

- **[crates/session](../crates/session)** covers 27,016 lines. In addition to streaming it owns pairing, discovery, policy, helper supervision, tests and multiple experimental modes. The [host executable](../apps/host/src/bin/stream-io-host.rs) is built through its Cargo manifest.
- **[apps/laptop](../apps/laptop)** covers 20,405 lines. Despite the name, its setup window also coordinates the gaming PC. Start with `src/setup` and `src-tauri/src/bin/setup_window`. Browser and hosted preview tests cannot validate native GPU behavior.
- **[prototypes/windows-video](../prototypes/windows-video)** covers 19,309 lines. Some of it ships. [Hardware packaging](../tools/windows-hardware/src/build.rs) compiles profile-specific helpers from here. [ADR 1](adr/0001-rust-engine-cpp-reference.md) captures the intended separation. Treat the current helper protocol as a production dependency until its consumers have actually moved.
- **[native/windows-video](../native/windows-video/CMakeLists.txt)** builds portable checks. **[tests](../tests)** brings the Rust test workspace and CTest together. **[tests/replay](../tests/replay/README.md)** adds recorded schedules and isolated probes. These targets do not enter the hardware installer.
- **[tools/first-run-kit](../tools/first-run-kit)** builds and stages helpers. **[windows-packages](../tools/windows-packages)** and **[windows-hardware](../tools/windows-hardware)** package and verify different deliverables. **[production-workspace](../tools/production-workspace/workspace.toml)** stages a Rust workspace. It does not list every native dependency. **[latency-score](../tools/latency-score)** reconciles measurement evidence separately.
- **[Audio](../prototypes/windows-audio)**, **[input](../prototypes/windows-input)**, [gameplay](../crates/session/src/live/gameplay.rs), [account service](../prototypes/account-service) and [synthetic LAN fixtures](../prototypes/lan-video-contract) have their own entry points. Passing those tests cannot establish installed desktop video performance.

## Change impact and verification

Risk here means how far an incorrect change can propagate. This is a static analysis cross-checked against source, build inputs and caller relationships. A symbol index misses process boundaries, generated hashes, command strings and driver behavior.

| Change | Scope and failure mode | Minimum evidence before rollout |
| --- | --- | --- |
| Pair identity, discovery, authorization or stop | **Very high.** Both roles, first run, media, report recovery and optional control paths. Failure can admit the wrong peer or leave capture active. | Negative identity, revoked pairing, timeout, stopped child and stalled TLS tests. Verify both Windows roles and preserve the local approval boundary. |
| Profile, default rate or helper filename | **High.** TS options, Rust selection, profile-specific compiler defines, executable pins, packaging and both peers must agree. Wrong combinations fail before useful media. | Profile matrix, wrong helper/hash and cross-mode rejection, browser setup, installed payload smoke checks. Change one profile at a time. |
| Frame header, size, timestamps or H.264 policy | **Very high.** [Host stream](../prototypes/windows-video/encode/live_stream.hpp), Rust wire parser and [decoder contract](../prototypes/windows-video/decode/live_contract.hpp) independently bound a picture at 1 MiB. [Picture validation](../prototypes/windows-video/decode/live_h264.hpp) is shared by the host and viewer. Relaxing a check changes both sides' accepted inputs. | Valid and rejected fixtures at each boundary, malformed and truncated samples, cross-version tests and real encoder output. Preserve bounds and fail closed. |
| Capture schedule, input credit or drain | **High.** `encode_paced` also serves local and synthetic modes. A lost credit changes receipts. Crossing a deadline can masquerade as a disconnect. | Deadline and stale-image tests, pending output at EOS, stop and revocation, standalone host probe. Verify display capture separately. |
| ACK timing, buffering, retries or transport | **Very high.** Sender, receiver, in-order probes, pipe pressure, latency accounting and shutdown are coupled. Bigger queues can hide overload by increasing picture age. | Two-window ordering, slow decoder, stalled read/write, malformed ACK, bounded memory, cancel, queue age and paired latency at both rates. Do not retry live input automatically. |
| Decoder surface, readback or presentation | **High.** GPU lifetime, window message pumping, receipt timing and ACK flow interact. Removing a copy can free a texture early or suppress receipts. | Synthetic map comparison, real decode, resize, hidden window, cancellation, device loss, unique presentation cadence and rollback to the known path. |
| Trace code, failure vocabulary, report retention | **Medium to high.** [Evidence](../crates/session/src/live/evidence.rs), stderr parsing, JSON, CSV, recovery and UI consumers can diverge. Older strict readers may reject new enum values. | Paired malformed and older reports, bounded traces, ZIP round trip, matching builds and no raw error text. Missing evidence stays missing. |
| Build scripts, hashes, versions or installer | **High.** A passing source build may still ship stale helpers or reject the installed pair. | Verify source and tools revisions, effective profiles, staged inventory, installer hashes and smoke checks. Retain the previous matched pair. |
| Replay fixtures and simulation | **Low runtime risk.** A model can still create misplaced confidence. | Regenerate reduced fixtures from private reports, check stage order and test positive and negative controls. Never use simulated throughput as a release gate. |

## What to fix first

1. **Identify the failing check.** The two rc.4 mismatches ended at the same transmitted tick but different encoder inputs. A failure marker was collapsed to `other`. This change names ten additional mismatch stages without accepting any new media. Confirm the stage with the host probe or a matching installed build. Keep authorization, size and H.264 policy intact until then.
2. **Measure the wait inside readback.** In [the decoder](../prototypes/windows-video/decode/main.cpp), `verify_surface` includes staging allocation, copy, flush and `MappedRead` in one measurement. The latter sleeps for 1 ms after a busy result. The measurement cannot distinguish scheduling from GPU cost. Use the independent [probe](../tests/replay/README.md) to compare waits before investing in a new presenter.
3. **Separate the highest-risk responsibilities when touching them.** Extract the mapping policy from the 1,047-line decoder entry point behind a timing test. Keep presentation and texture lifetime together. In the 786-line encoder header, isolate output validation from Media Foundation orchestration with shared positive and negative samples. In the 665-line setup worker, keep typed selection, lifecycle and evidence export independently testable. Avoid moving whole directories while diagnosing a regression.
4. **Give boundary contracts one test each before changing them.** Start with paired encoder failure labels, the duplicated profile matrix, frame size and decoder credits. Test each real consumer against the same vectors. A shared implementation alone cannot catch a shared bug.
5. **Compare one change at a time.** Keep rc.4 controls, drivers, power, scene and bitrate fixed. Measure encoder input and output, transmitted and ACKed ticks, readback, queue age and actual presentation. A complete run with 934 paints over 15 seconds still misses the 120 fps objective. Use [the physical protocol](measurement/001-capture-to-presentation.md) for final claims.

## Start small

- Run [the portable replay](../tests/replay/README.md) before switching machines.
- For a real interruption, start at [the comparison guide](measurement/live-diagnostics.md#compare-installed-desktop-sessions). Find the last shared tick, then the earliest stage missing its expected successor. Check whether diagnostics were truncated.
- Use [the contribution checks](../CONTRIBUTING.md#verify-the-change) for the layers actually changed. The [Quality workflow](../.github/workflows/quality.yml) runs portable checks. The [Windows lab build](../.github/workflows/stream-lab.yml) checks compilation only. Neither measures the physical LAN.
