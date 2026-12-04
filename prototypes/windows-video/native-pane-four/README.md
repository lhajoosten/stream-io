# Four-frame native pane fixture

This is a standalone native-only test for #79, not the laptop UI and not Wry
composition. It uses the same fixed Microsoft inbox software H.264 round trip
as [the headless probe](../inbox-h264/README.md). That build retains its
existing no-input CLI and receipt and does not compile the private pane ABI.

In the separate fixture, a dedicated MTA worker invokes the one-shot private
C ABI. It copies four luma planes and four actual decoded timestamps into
Rust-owned buffers only after all frame checks and Media Foundation/COM
owners have been released. No allocation, callback, path, media file or
opaque object crosses the ABI. Wrong capacities, null and overlapping or
misaligned pointers, and repeat calls are rejected before creating any
windows. The STA thread also checks the four exact PTS and counter signatures
before building the native DIBs. Paint-state negative checks reject skipped
and failed paints and do not count a repaint twice. A standalone-hosted-build
counter also requires two successful GDI acknowledgements on the same owned
child HWND for the first logical frame while the unique ledger remains one.
The hosted Rust build explicitly enables this check with
`--cfg native_pane_diagnostics` and requires its receipt. Unflagged standalone
builds retain their original four-paint behavior, and the private app does not
compile the extra counter.

The visible fixture has an owned Win32 parent and one native child HWND. The
child paints four distinct decoded CPU buffers in PTS order through
`WM_PAINT` and checks successful software blits. The timestamps schedule this
small exercise but are not a measured presentation cadence. The hosted
runner uses the existing interactive desktop and owned kill-on-close Job
checks. A successful receipt requires four unique acknowledged paints, the extra same-frame GDI
acknowledgement, both windows
destroyed, natural exit, Job empty, and disposable scratch removed. Only
fixed-size, metadata-only phase markers enter scratch; neither pixels nor
media files leave the process. Missing interactive or codec prerequisites
report explicitly, and timeouts do not pass.

No WebView, React, Tauri, existing geometry fixture, device, capture, input
injection, LAN, screenshot, artifact upload, package, or driver is used.
Success means four unique logical frames acknowledged by the owned child,
with one verified repeat acknowledgement, not monitor scanout, hardware decode, low latency, resize/restart acceptance, or a
complete playback milestone. This verifies provenance of a unique marker, not a
five-second cadence sample, diagnostics health signal, or sustained rate.
