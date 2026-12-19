# How Stream I/O works and what a change can break

This guide follows the installed Windows apps built from this revision. For older packages, use the guide from the source commit in `INVENTORY.txt`. The [playable LAN spec](spec/001-playable-lan.md) defines acceptance criteria. The [hardware test guide](release/hardware-test-guide.md) walks through an installed pair.

## From setup to the first share

[Stream-IO-Setup.exe](../tools/windows-hardware/setup.cpp) runs the embedded installer for the selected role. Each role keeps its own [per-user installation and shortcuts](../tools/windows-hardware/installer.iss). Both shortcuts open the same application with different roles.

```mermaid
flowchart TD
  H[Stream-IO Host shortcut] --> L[stream-io-first-run.exe]
  P[Stream-IO Laptop shortcut] --> L
  L -->|Verify window and local codec| W[stream-io-setup-window.exe --home]
  W --> R[React home for this role]
  R -->|Local command| C[Tauri controller]
  C --> M[Manual share]
  C --> S[Test series]
  M -->|Approve each run| A[One supervised session]
  S -->|Authenticate each request| A
  A -->|Pinned helper| V[Native capture or playback]
```

The [launcher](../crates/session/src/first_run.rs) opens the [setup window](../apps/laptop/src-tauri/src/bin/setup_window.rs). Both roles use [the React setup frontend](../apps/laptop/src/setup/main.tsx) under `apps/laptop`. The [bridge](../apps/laptop/src/setup/bridge.ts) sends action names from the local page. [Rust](../apps/laptop/src-tauri/src/bin/setup_window/home.rs) checks which actions the role can perform and controls worker lifetime. Pixels stay in the native media path.

### Who can start another run?

Pairing establishes the peer's identity. Each share also requires permission. Follow [Job::execute](../apps/laptop/src-tauri/src/bin/setup_window/desktop.rs) into the [desktop worker](../apps/laptop/src-tauri/src/bin/setup_window/desktop_worker.rs) to see where the paths diverge.

| Mode | Owner action | Code path |
| --- | --- | --- |
| [Manual sharing](../apps/laptop/src/setup/DesktopHome.tsx) | Both users approve each session. The host confirms the monitor. | `attempt` → [Share::run_selected_traced](../crates/session/src/live/share.rs) |
| [Test series](../apps/laptop/src/setup/TestSeries.tsx) | The host grants one paired laptop access to one selected display while the app stays open. The laptop chooses 60 or 120 Mbps for each view-only 15-second 1440p120 test. | `series` → [authenticated request](../crates/session/src/live/series.rs) → host display check → `attempt` → `Share::run_test` |

The host worker holds the grant in memory. Each request creates a single-use ticket. [Approval checks](../crates/session/src/live/approval.rs) bind it to the pair, role, trial and installed helper. Only a completed host attempt can return to waiting. Stop, closing the host app, revocation, display mismatch or a failed host run ends permission. Audio and input require separate approval.

## Follow one picture

The gaming PC turns a desktop image into compressed video. The laptop turns the video back into pixels. Each end has a Rust process that manages the session and a C++ process that talks to Windows video APIs. The laptop tells the PC when it has handed a picture to its decoder. That message does not tell the PC when the user saw the picture.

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
| Can these machines communicate? | [First run](../crates/session/src/first_run.rs), [discovery](../crates/session/src/discovery.rs), [policy](../crates/session/src/policy.rs) | Enrollment establishes trust. Discovery finds the current endpoint. Each connection must authenticate. A saved enrollment alone never approves capture. |
| Who stops a stuck helper? | [Supervisor](../crates/session/src/live/supervisor.rs) and [transfer worker](../crates/session/src/live.rs) | The supervisor owns child lifetime, cancellation, progress deadlines and teardown. The worker performs the transfer. A failure at one end may appear as EOF on the other. |
| Where do pixels originate? | [Share helper](../prototypes/windows-video/encode/share.cpp) → [display capture](../prototypes/windows-video/encode/display_capture.hpp) → [encoder](../prototypes/windows-video/encode/encoder.hpp) | DXGI acquires an approved surface. D3D11 converts it to NV12. Media Foundation produces H.264. Follow `encode_paced` → `read_output` → `ShareSource::frame`. |
| Why can the host stop sending? | [Pipe framing](../crates/session/src/live/wire.rs), [120 fps pipeline](../crates/session/src/live/pipeline.rs), [timing](../crates/session/src/live/timing.rs) | Two outstanding pictures at 120 fps. At capacity the sender waits for the oldest ACK before another read. A blocked reader can back up the encoder pipe. The 60 fps path exchanges one picture at a time. |
| Why can the laptop stop accepting pictures? | [Decoder credits](../crates/session/src/live/decoder.rs), [decoder](../prototypes/windows-video/decode/main.cpp), [window](../prototypes/windows-video/decode/player_window.hpp) | A 16-picture limit bounds unreported work. The receiver reserves capacity and writes to the decoder before ACK. Decoder receipts release capacity. The installed software path copies an NV12 texture, maps it, converts to BGRA and paints through GDI. |
| Where did the evidence come from? | [Native markers](../prototypes/windows-video/desktop_trace.hpp) → [Rust trace](../crates/session/src/live/trace.rs) → [reports](../apps/laptop/src-tauri/src/bin/setup_window/reports.rs) → [archive](../apps/laptop/src-tauri/src/bin/setup_window/archive.rs) | The worker collects local observations. [Collection](../crates/session/src/live/collection.rs) transfers retained reports separately after sharing. Match run key and tick, never subtract device clocks. |

### Why the folders are confusing

The [source ownership guide](source-ownership.md) maps prototype targets, shared dependencies and gates for a future move.

Use the [role inventory](../tools/windows-hardware/src/lib.rs) to check which programs ship. Use the shortcut and worker paths above to determine which ones run during a desktop share.

- [crates/session](../crates/session/Cargo.toml) builds the Rust session library and the separate [host](../apps/host/src/bin/stream-io-host.rs) and [pairing](../apps/host/src/bin/stream-io-pair.rs) utilities. The installed home runs the session library in its own process. There is no separate host server to start first.
- [apps/laptop/src-tauri](../apps/laptop/src-tauri/Cargo.toml) also builds a [standalone laptop shell](../apps/laptop/src-tauri/src/main.rs). For the installed home, select the `setup-window` feature and `stream-io-setup-window` binary.
- [prototypes/windows-video](../prototypes/windows-video) supplies shipping capture and playback helpers as well as experiments. [Hardware packaging](../tools/windows-hardware/src/build.rs) builds profile-specific binaries. Check the [helper hashes](../tools/first-run-kit/src/build.rs) before changing names or build flags. [ADR 1](adr/0001-rust-engine-cpp-reference.md) records the original language decision.
- **[native/windows-video](../native/windows-video/CMakeLists.txt)** builds portable checks. **[tests](../tests)** brings the Rust test workspace and CTest together. **[tests/replay](../tests/replay/README.md)** adds recorded schedules and isolated probes. These targets do not enter the hardware installer.
- **[tools/first-run-kit](../tools/first-run-kit)** builds and stages helpers. **[windows-packages](../tools/windows-packages)** and **[windows-hardware](../tools/windows-hardware)** package and verify different deliverables. **[production-workspace](../tools/production-workspace/workspace.toml)** stages a Rust workspace. It does not list every native dependency. **[latency-score](../tools/latency-score)** reconciles measurement evidence separately.
- The installed [audio](../prototypes/windows-audio) and [input](../prototypes/windows-input) fixtures support separate attended checks. [Gameplay](../crates/session/src/live/gameplay.rs) has its own channel approvals. The [account service](../prototypes/account-service) and [synthetic LAN fixtures](../prototypes/lan-video-contract) are separate from installed LAN playback.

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

1. **Identify the failing check.** The two rc.4 mismatches ended at the same transmitted tick but different encoder inputs. A failure marker was collapsed to `other`. The [failure classifier](../crates/session/src/live/evidence.rs) distinguishes additional mismatch stages. Confirm the stage with the host probe or a matching installed build. Keep authorization, size and H.264 policy intact until then.
2. **Measure the wait inside readback.** In [the decoder](../prototypes/windows-video/decode/main.cpp), `verify_surface` includes staging allocation, copy, flush and `MappedRead` in one measurement. The latter sleeps for 1 ms after a busy result. The measurement cannot distinguish scheduling from GPU cost. Use the independent [probe](../tests/replay/README.md) to compare waits before investing in a new presenter.
3. **Separate the highest-risk responsibilities when touching them.** Extract the mapping policy from the decoder entry point behind a timing test. Keep presentation and texture lifetime together. In the encoder header, isolate output validation from Media Foundation orchestration with shared positive and negative samples. In the setup worker, keep typed selection, lifecycle and evidence export independently testable. Avoid moving whole directories while diagnosing a regression.
4. **Give boundary contracts one test each before changing them.** Start with paired encoder failure labels, the duplicated profile matrix, frame size and decoder credits. Test each real consumer against the same vectors. A shared implementation alone cannot catch a shared bug.
5. **Compare one change at a time.** Keep rc.4 controls, drivers, power, scene and bitrate fixed. Measure encoder input and output, transmitted and ACKed ticks, readback, queue age and actual presentation. A complete run with 934 paints over 15 seconds still misses the 120 fps objective. Use [the physical protocol](measurement/001-capture-to-presentation.md) for final claims.

## Start small

- Run [the portable replay](../tests/replay/README.md) before switching machines.
- For a real interruption, start at [the comparison guide](measurement/live-diagnostics.md#compare-installed-desktop-sessions). Find the last shared tick, then the earliest stage missing its expected successor. Check whether diagnostics were truncated.
- Use [the contribution checks](../CONTRIBUTING.md#verify-the-change) for the layers actually changed. The [Quality workflow](../.github/workflows/quality.yml) runs portable checks. The [Windows lab build](../.github/workflows/stream-lab.yml) checks compilation only. Neither measures the physical LAN.
