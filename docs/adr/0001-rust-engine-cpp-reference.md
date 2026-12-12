# 0001 — Prefer Rust for the streaming engine and retain a C++ reference

**Decision accepted by the Project Owner on 2026-12-01.**

## Context and decision

The Windows feasibility work needs a small native path to establish whether the actual host and laptop can capture, encode, decode and present video using the intended hardware. Rust is preferred for the primary production streaming engine. The owner authorizes C++ for feasibility harnesses, native reference implementations, fixture validation, comparative benchmarks and narrowly scoped interoperability. Keep the C++ feasibility harness independently buildable outside the production engine. Its API choices and process layout are experiment settings. Production choices for capture APIs, codecs, transport and engine architecture require their own decisions. [Playable LAN spec](../spec/001-playable-lan.md), [Windows video feasibility plan](../research/001-windows-video-feasibility.md)

## Options and consequences

- An all-Rust path would give the experiment and engine one toolchain. It would also require qualifying the Rust bindings alongside the Windows APIs and drivers during feasibility, reducing the ability to isolate failures.
- A C++ engine could reuse native experiment code directly. Direct reuse would make it easier for experiment-specific structure to become an engine dependency. Engine code would rely on C++ ownership conventions and review for lifetime safety.
- A separate reference lets the team isolate driver or API behavior and compare it with a Rust path. Maintaining two build paths costs time. Keep reference scope small and reuse workload definitions, fixture formats and measurement tooling so comparisons remain repeatable.

Use maintained Rust bindings where they meet the requirement. Consider a small C++ adapter only for a demonstrated binding or SDK gap or a measured requirement under equivalent conditions. Record the justification, dependency and licensing cost, and surface the smallest necessary ABI. Specify ownership of handles and buffers, lifetimes, thread and error rules, and containment of exceptions and panics. Independently review and test initialization failure, cleanup and repeated start on Windows before adopting the adapter. [Engineering and evidence gates](../../AGENTS.md#engineering-and-evidence)

## Reference and comparison procedure

- Preserve exact source revisions, toolchain and SDK/header versions, clean build and run commands and binary hashes. Record both Windows builds, GPUs and drivers, adapter/output routing, display modes, hardware codec selection, workload and run settings. Retain the approved synthetic fixture and frame-index hashes, stage logs and traces or approved redacted equivalents, with a durable recipe for an independent rerun. [Preflight and handoff](../research/002-windows-feasibility-preflight.md), [Fixture checker and index contract](../../prototypes/windows-video/README.md)
- Compare on the same target machines and drivers using the same synthetic pattern or indexed fixture, API and codec settings, pacing, display path, measurement boundaries and run windows. Record deviations and account for hardware fallback, frame counts, drops, stalls, queue depth and resource use. If the experiment changes a variable other than language or bindings, document the changed configuration when interpreting the result. For a LAN comparison use the same approved topology and the same frame-correlation and clock-uncertainty procedure. [Feasibility reproduction](../research/001-windows-video-feasibility.md#disposition-and-reproduction), [Capture-to-presentation protocol](../measurement/001-capture-to-presentation.md)

## Evidence and reconsideration

The landed fixture checker was verified on WSL with synthetic inputs. The initial DXGI/D3D11/Media Foundation probe has independent source review and mocked checks at draft PR #4 head `25a07073b80dcb94a72fade13e16389e180a7f21`. The probe covers enumeration and initialization. A successful MSVC build, PE/import validation and independent execution on both target Windows devices are pending. [Draft probe PR](https://github.com/lhajoosten/stream-io/pull/4), [Exact probe source and build recipe](https://github.com/lhajoosten/stream-io/tree/25a07073b80dcb94a72fade13e16389e180a7f21/prototypes/windows-api-probe)

Use native probe results and independent capture, hardware encode, decode and presentation evidence to inform API decisions. Qualify comparable Rust and reference paths before revisiting the language preference on performance or operability grounds. Make transport and session choices against the integrated evidence requirements. The playable LAN spec remains authoritative for product acceptance. [Playable LAN acceptance](../spec/001-playable-lan.md#acceptance)
