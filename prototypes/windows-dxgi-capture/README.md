# Desktop Duplication metadata probe

One standalone x64 Windows feasibility probe creates a D3D11 device on the
explicitly selected hardware adapter, duplicates only the selected attached
output, and waits up to 1,500 ms across acquisition calls for one desktop
image update. Setup and teardown calls are outside that acquisition budget.
It reports only texture dimensions and QPC metadata. No texture is mapped,
copied, rendered, encoded, persisted or sent anywhere. It does not read the
mouse shape or desktop pixels, start network activity, or accept an output
file path. Only run it on a dedicated, approved clean interactive output.

[DuplicateOutput](https://learn.microsoft.com/en-us/windows/win32/api/dxgi1_2/nf-dxgi1_2-idxgioutput1-duplicateoutput)
requires a device created on the output's adapter. If
[AcquireNextFrame](https://learn.microsoft.com/en-us/windows/win32/api/dxgi1_2/nf-dxgi1_2-idxgioutputduplication-acquirenextframe)
returns a pointer-only update (zero `LastPresentTime`), release it before
repeating within the same budget.
[Frame metadata](https://learn.microsoft.com/en-us/windows/win32/api/dxgi1_2/ns-dxgi1_2-dxgi_outdupl_frame_info)
and [ReleaseFrame](https://learn.microsoft.com/en-us/windows/win32/api/dxgi1_2/nf-dxgi1_2-idxgioutputduplication-releaseframe)
define the metadata and ownership boundary. The probe does not retry after
access loss; rerun through a fresh process only after rechecking the selected
hardware and desktop. It also fails on a protected-content marker.

## Build and smoke

In an x64 MSVC Developer Command Prompt at the repository root, use Visual
Studio 2022 (MSVC 14.44 family) and the 10.0.26100.0 Windows SDK.

```bat
cl /nologo /Bv /std:c++17 /EHsc /W4 /WX /O2 /MT prototypes\windows-dxgi-capture\main.cpp /Fedxgi-capture-probe.exe /link /MACHINE:X64 dxgi.lib d3d11.lib
```

From the same local prompt, check argument rejection and adapter lookup before
opening a desktop duplication session. Run each command separately and check
its exit code with `echo %ERRORLEVEL%`. The malformed and missing arguments
must print `usage:` and exit 2. The impossible adapter index must print
`stage=adapter-unavailable` and exit 3.

```bat
dxgi-capture-probe.exe
dxgi-capture-probe.exe 0 0
dxgi-capture-probe.exe --confirm-clean-output -1 0
dxgi-capture-probe.exe --confirm-clean-output 0 4294967296
dxgi-capture-probe.exe --confirm-clean-output 4294967295 0
dxgi-capture-probe.exe --check-host-routing 0 0 1234 00000000:00000000
dxgi-capture-probe.exe --check-host-routing 0 0 0x1234 broken
dxgi-capture-probe.exe --check-host-routing 4294967295 0 0x1234 00000000:00000000
dxgi-capture-probe.exe --confirm-clean-nvidia-output 0 0 0x1234 00000000:00000000 DISPLAY02
dxgi-capture-probe.exe --confirm-clean-nvidia-output 0 0 0x1234 00000000:00000000
dxgi-capture-probe.exe --confirm-clean-nvidia-output 4294967295 0 0x1234 00000000:00000000 DISPLAY2
```

## Metadata-only NVIDIA host routing check

From the same boot and desktop session, use the
[API probe inventory](../windows-api-probe/README.md#target-console-checks)
to identify the GPU and attached test output. Match the NVIDIA hardware to
your known target model using independent local inventory; vendor ID
`0x10DE` by itself does not identify an RTX 4080. Supply the inventory's
explicit indices, four-digit PCI device ID, and eight-digit LUID halves:

```text
dxgi-capture-probe --check-host-routing <adapter-index> <output-index> <0xDEVICE> <HIGH8:LOW8>
```

This opt-in path only reads DXGI metadata. It fails on a software or
wrong-vendor adapter, an ID or LUID mismatch, a missing/detached output or
empty bounds, or a stale DXGI factory. On success it prints
`scope=routing-only` with indices, PCI IDs, boot-local LUID and desktop
bounds. It does not create a D3D11 device, request a desktop frame, or
invoke an encoder. Recheck after a topology change or reboot. Use it only
after approved target access; it does not confirm video hardware use,
the RTX model, Media Foundation encode or NVENC.

## Qualified native run

Windows target runs remain separate. Use the existing
[Windows API probe](../windows-api-probe/README.md#target-console-checks) to
identify one hardware adapter and its approved attached output in the current
desktop session. Never guess adapter or output indices, and re-check them
after a topology change. Use a test-only moving pattern on the approved clean
output, as described in the
[feasibility plan](../../docs/research/001-windows-video-feasibility.md).
No test relies on a screenshot. Prefer the strict NVIDIA mode on the RTX
4080 host. Enter the independently inventoried same-boot PCI device ID,
LUID and exact local display (the `DISPLAYn` suffix of the inventory's
Windows device name). Stop if the inventory does not identify the output.

```text
dxgi-capture-probe --confirm-clean-nvidia-output <adapter-index> <output-index> <0xDEVICE> <HIGH8:LOW8> <DISPLAYn>
```

This opt-in path retains the selected adapter and output, checks the
NVIDIA identity and display, and rechecks the output's monitor handle,
desktop bounds, attachment and factory before duplication, before each
acquisition and before success. On failure it emits no success line and
releases any acquired frame. Checks are not atomic with the desktop API;
stop and redo inventory after a topology change. A successful strict
observation includes `scope=approved-output-metadata-only`. Neither mode
maps, copies, stores, renders or sends pixels.

The legacy approved-output mode remains available for other adapters:

```text
dxgi-capture-probe --confirm-clean-output <adapter-index> <output-index>
```

A successful run emits one line with width, height, QPC tick frequency,
acquisition start and return markers, and the original source update marker.
The source update can precede acquisition start. This is a one-image
metadata observation, not a proof of 1080p60, codec use, capture-to-present
latency or pixel correctness. Preserve source/executable hashes separately
when reporting target evidence.

| Exit | Result |
| --- | --- |
| 0 | Desktop image metadata returned and lease released. |
| 2 | Missing opt-in flag or malformed index, device, LUID or display. |
| 3 | Adapter/output absent, detached, software-only or rejected by the strict identity checks. |
| 4 | No updated image before the acquisition deadline. |
| 5 | API, timing, metadata, or release failure. |
