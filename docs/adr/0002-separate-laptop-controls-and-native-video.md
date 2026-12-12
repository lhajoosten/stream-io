# 0002 — Keep laptop controls separate from the native video surface

**Status: proposed.** The offline demo references in this ADR describe the retired
prototype. This decision does not authorize hardware access, capture, or a new WebView capability.

## Decision

Keep Tauri/React responsible for controls and session status. Keep decoded frames, graphics ownership, and presentation on the native side; do not send pixels through WebView IPC. The original proposal kept the offline demo embedded and local, with no executable or path selection, shell command, or navigation from preview data. Keep the independent C++ reference from [ADR 0001](0001-rust-engine-cpp-reference.md) for feasibility and comparisons, not as the product renderer.

Do not build a throwaway broker just to launch the same software fixture that [#61](https://github.com/lhajoosten/stream-io/pull/61) already checks directly on hosted Windows. If a separate native fixture control becomes useful before renderer integration, make it an explicit, fixed, argument-free intent from the embedded main view. It must not be the demo “Connect” action, consume a demo host as an adapter, accept WebView-supplied paths or arguments, or start more than one operation at a time. Test changed control and trust boundaries, not merely whether a subprocess launches.

## Evidence and next decision

| Check | What counts | What it does not prove |
| --- | --- | --- |
| Windows shell smoke ([#66](https://github.com/lhajoosten/stream-io/pull/66), [#69](https://github.com/lhajoosten/stream-io/pull/69)) | [#69's bounded run](https://github.com/lhajoosten/stream-io/actions/runs/47131626828/job/144342580388) observed the exact release app start, expose its bundled controls, and close normally on one hosted Windows VM. A build/link result alone is not a startup check. | Visual appearance, control interaction, platform egress, live decode, display scanout, or hardware. |
| Separate reference preview ([#68](https://github.com/lhajoosten/stream-io/issues/68), [#70](https://github.com/lhajoosten/stream-io/pull/70)) | On an approved target, verified completion of all 60 pinned 1080p60 fixture frames, followed by one owned final-frame window and clean exit. Hosted compilation and rejection cases do not count as a successful run. | Continuous playback, same-window composition, GPU presentation, or live transport. |
| Same-window native surface (future decision) | Compare candidate Windows composition paths before choosing one. Show native pixels in the client viewport without exposing frame buffers to the WebView; verify resize, DPI, minimize/restore, repeated start/stop, and termination/device-loss cleanup with a separate bounded fixture. | Real LAN cadence or latency without physical measurement. |

## Physical acceptance

Keep the [Playable LAN spec](../spec/001-playable-lan.md#acceptance) authoritative. Qualify 1080p60 first on the approved physical Windows RTX 4080 host and the intended Windows laptop, with the laptop initiating the session over the approved LAN. Record exact builds, adapters, drivers, display modes and link, corroborate hardware encode and decode, and measure distinct presented frames, drops, stalls, and latency through the [capture-to-presentation protocol](../measurement/001-capture-to-presentation.md). Shell startup and a final-frame blit do not count as this evidence.

Run 1440p60 as a separate matched profile after the baseline, using explicit 2560×1440 capture and presentation geometry; report hardware, cadence, drops and latency separately. The [staged 1440p60 software loopback](https://github.com/lhajoosten/stream-io/issues/49) established synthetic receiver behavior, not physical decode, display or LAN acceptance. The reference decoder’s pinned 1080p fixture is not a 1440p test.
