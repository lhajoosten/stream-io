# Share one display with the paired laptop

This experimental Windows trial sends an entire approved desktop for up to
15 seconds by default. Both owners can explicitly select a separate session
of up to 65 minutes. Stay present throughout. Use the [native session supervisor](../../../crates/session/SHARE.md)
on both machines. It owns fresh authorization, mutual TLS, the session,
executable pins, process deadlines, Stop and revocation. Neither codec opens
a network connection. Do not start a child by hand or redirect media.

In the installed hardware app, request the display list on the host. A
display number is the local GDI name suffix. It can differ from the DXGI
output index. The final confirmation appears **on the requested screen**.
Check the physical screen even if two monitors have identical resolutions.
Cancel if any detail or the location is unexpected. Listing and selecting
a screen never authorize capture.

Choose the same video resolution, frame rate, bitrate and duration on both
machines.
The default 1920 × 1080 at 60 fps accepts either a 1080p or 1440p host display.
The experimental 2560 × 1440 at 60 fps requires a 2560 × 1440 display.
Both request 8 Mbps by default.

Three experimental view-only profiles target **120 fps** from
a 2560 × 1440 host display only. They default to 60 Mbps, use H.264 Main
and support both durations. The processor preserves the full 16:9 desktop
and centers it with even edges for NV12. It fills any remaining area
with black.

| Video size | Picture size | Padding per side (left/right, top/bottom) | Level | Trial marker | Session marker |
| --- | --- | --- | --- | --- | --- |
| 2560 × 1440 | 2560 × 1440 | 0, 0 | 5.2 | `H1415` | `H1465` |
| 2880 × 1600 | 2816 × 1584 | 32, 8 | 6 | `H1615` | `H1665` |
| 2880 × 1800 | 2880 × 1620 | 0, 90 | 6 | `H1815` | `H1865` |

The installed app offers **Profile default**, **120 Mbps** and **240 Mbps**
for all five view-only profiles. An override changes the requested average
video bitrate. Both peers must agree before the codecs start. Confirm the
target on the host approval prompt. Higher settings can exceed the available
network or codec capacity. An oversized access unit still ends the attempt.
Game, synthetic and local diagnostic modes keep their existing settings.

Neither machine changes display settings. Scaling adds no desktop detail.
The laptop can fit the video to a smaller window. The encoder schedule
does not establish the rate of unique desktop updates, delivered frames
or panel refreshes. Hardware support and sustained performance need testing
on the selected pair. If a codec rejects a profile, the attempt ends.
Make a new explicit choice and approve again.

The [local display experiment](LOCAL-DISPLAY.md) still discards every access
unit. Its executable cannot send video. The [synthetic trial](README.md)
still generates test pictures. A successful run of either grants no sharing
permission.

## Build and software checks

From the repository root in an x64 MSVC 14.44 Developer Command Prompt
with Windows SDK 10.0.26100.0 and Rust 1.100.1, use a fresh, private local
output directory.
Keep the reviewed executables and their parent directories under the
owner's control. Leave `STREAM_IO_SYNTHETIC_KIT` unset for this build.
The first-run kit's decoder excludes both display commands.

```bat
set "src=%CD%\prototypes\windows-video"
set "out=%TEMP%\stream-io-share-%RANDOM%"
mkdir "%out%" || exit /b 1
cargo +1.100.1 run --locked --manifest-path "%src%\decode\Cargo.toml" --bin stream-io-decoder-build -- "%out%\decode" || exit /b 1
pushd "%out%" || exit /b 1
cl /nologo /Bv /std:c++17 /utf-8 /EHsc /O2 /MT /W4 /WX /DUNICODE /D_UNICODE /D_WIN32_WINNT=0x0A00 /Fevideo-share.exe "%src%\encode\share.cpp" "%src%\conversion\synthetic_nv12.cpp" "%src%\pattern\pattern.cpp" /link /MACHINE:X64 d3d11.lib dxgi.lib dxguid.lib mfplat.lib mfuuid.lib ole32.lib user32.lib gdi32.lib dwmapi.lib || exit /b 1
powershell -NoProfile -Command "Get-FileHash -Algorithm SHA256 -LiteralPath 'video-share.exe','decode\video-decode.exe' | Format-List"
popd
```

Record the exact revision, build tools and reviewed SHA-256 values.
Pin the host and laptop binaries independently. A rebuild requires fresh
review and pins. Keep command lines, peer hints and private paths out of
the results.

The commands above build the default helpers. Use the hardware kit build
for the experimental modes. It compiles `video-share-1440.exe` and
`video-decode-1440.exe` for 60 fps with `/DSTREAM_IO_DESKTOP_1440=1`.
For 120 fps it compiles `video-share-H-120.exe` and `video-decode-H-120.exe`
with `/DSTREAM_IO_DESKTOP_120=H`, substituting 1440, 1600 or 1800 for H
across all translation units. Each has a separate executable pin. Keep
both defines off for the local diagnostic, synthetic tools and default
binaries. Never pass both together.

- The [portable checks](../../../CONTRIBUTING.md#verify-the-change) exercise
  dual-display selection, bounded metadata, source and encoded profiles, cross-profile rejection,
  mock approvals, expiration, route rejection, idle refreshes, transitions
  back to motion, stale updates, cancellation during a partial write,
  default and override wire bytes, invalid options and units, and viewer
  policy. A fake clock and generated records cover the full 234,000- and
  468,000-tick schedules, skips, high-frequency QPC arithmetic, bounded
  queues, overrun and drain.
- Build and inspect the sharing executable from the [local Windows checks](../../../CONTRIBUTING.md#windows-kits-shells-and-probes).
  The separate Windows test uses generated DXGI and D3D11 descriptors and
  control messages on private anonymous pipes. The [viewer smoke tests](../decode/README.md#hosted-windows-player-smoke-test)
  use generated BGRA frames for the three window titles, fullscreen,
  resizing, clearing and recovery.

## Owner-only trial

Follow the [physical handoff](../../../docs/operations/physical-test-handoff.md)
and [session procedure](../../../crates/session/SHARE.md).
Require #141, #142 and #143 evidence on the approved pair, then repeat the
synthetic trial with verified hardware encoding and decoding. Keep audio
and input off throughout this view-only milestone. Obtain specific consent
for whole-display sharing, the receiving laptop and any retained metrics.

1. Prepare an interactive local x64 Windows 10 1803 or newer desktop and
   the approved moving test scene. Remove private windows, notifications
   and credentials. Confirm the paired laptop independently. Inventory
   the intended output in this boot using the
   [routing check](../../windows-dxgi-capture/README.md#metadata-only-nvidia-host-routing-check).
   Require a single active physical path per selected source on the NVIDIA
   adapter, HDMI, external DisplayPort or DVI, upright 8-bit SDR at
   1920 × 1080 or 2560 × 1440. Extended desktops are supported. Cloned
   paths are rejected. Leave display settings unchanged.
2. Select that exact adapter, output, PCI device ID, boot-local LUID and
   display in the supervisor. After both sides authorize and authenticate,
   compare the duration, laptop certificate prefix, all five display
   fields, source resolution and selected video size in the host
   prompt. For experimental profiles, confirm the 2560 × 1440 source
   and correct output size. Verify the fps and Mbps targets for every profile.
   Cancel is initially focused. For the trial,
   choose **Share display once** within 30 seconds to allow the encoder
   to activate and start duplication. Never approve an unexpected prompt.
3. Keep the top-left sharing control visible. **Stop sharing**, Esc with
   control focus, or closing the control ends this trial. On the laptop,
   use **Disconnect** or Esc. Check the shared display title, overlay,
   F11 and windowed scaling, minimize, restore and recovery after a stall.
   The host control may itself appear in the shared desktop.
4. Under separate approval test refusal, timeout, Stop, loss of the selected
   path, local and peer revocation, disconnect and repeated fresh starts.
   Require both children and the session to finish cleanup before another
   attempt. Verify the game is still running. A broken pipe does not
   identify the reason for an interruption.
5. On dual displays use distinct, approved moving scenes with corner
   markers. Under separate approval for each screen, verify that the
   laptop receives all four corners of only the selected scene, including
   when that screen has negative desktop coordinates. Check that the host
   Stop control stays on the selected display throughout.

## Explicit longer session

For an independently approved longer run, both owners select the longer
session in the app. In the 1080p CLI, both owners append
`--up-to-65-minutes` to their respective supervisor command. Check
**up to 65 minutes** in both approval flows, the host display prompt and
the viewer title. The host must explicitly choose **Share up to 65 minutes**.
A trial cannot be extended in place. Keep the same
operator safeguards and use Stop or Disconnect to finish early.

The longer host child uses `--share-display-session` with the same five
selection values. Its 1080p local pipe requires `PLAY1` in place of `VIEW1`.
The laptop child uses `--live-display-session` with its selected adapter.
The 30-second confirmation deadline and 45-second initial media wait stay
fixed. Neither packets nor continued activity can renew the grant.

The session schedule admits ticks 0 through 233999 at 60 fps or 0 through
467999 at 120 fps. Capture ends after the 3,900-second acquisition window.
The schedule keeps only the next tick and submitted count alongside the
existing fixed queues. The trial's cadence bins and turnaround arrays are disabled for
this mode. Both codecs reject a span of acquisition timestamps over 3,900
seconds. The event loop allows five additional seconds for drain. The
host approval budget includes setup and shutdown and ends after 3,915
seconds. The viewer has 3,915 seconds from first data, with an unchanged
five-second limit on gaps in video delivery, even during a still scene.
Hardware endurance and the 60-minute reproduction gate require independent
evidence on the approved pair.

## Child contract and bounds

The host supervisor may first invoke `video-share.exe --list-share-displays <adapter>`
on the local interactive desktop. This metadata-only command uses DXGI
and display configuration queries without duplication, media devices or
prompts. It accepts a decimal adapter index from 0 to 15 and writes only to
the supervisor's stdout pipe. For each eligible output in ascending order
(indices 0 through 15), it writes one ASCII line with single spaces and LF
termination, at most 80 bytes per record and 1,280 bytes in total.

`DISPLAYn <output> 0x<device4> <HIGH8>:<LOW8> <width> <height>`

Display numbers have one to five decimal digits starting at 1. Indices
and dimensions use canonical decimal. Hex digits are uppercase. An empty
successful response means there are no eligible outputs. Discard all
bytes on failure. Never log this inventory or treat it as a stable route.
The host resolves the selection again and asks for fresh approval before
creating any media device.

The default host command is `video-share.exe --share-display-once <adapter> <output> <0xDEVICE> <HIGH8:LOW8> <DISPLAYn>`.
For an override the installed supervisors append exactly `--mbps 120` or
`--mbps 240` as the final two arguments to both host and viewer sharing
commands. Omit the option for Profile default. Both trial and session
commands use this syntax. The inventory command takes no bitrate option.
Supervisors authenticate the requested bitrate separately, so the local
control markers remain unchanged.

The private stdin byte pipe must deliver `VIEW1 `, the first eight bytes of
the peer certificate SHA-256 as 16 uppercase hex characters, and one LF
within five seconds. The trusted supervisor keeps its writer open. Extra
traffic or loss of the writer terminates the child. This is a local display
hint and liveness channel. The child cannot authenticate a parent or a
remote peer from these bytes. Use only a trusted local session, reviewed
supervisor and its private pipes.

The experimental helpers accept the same two sharing commands and no inventory
command. The 1440p60 local control markers are `QHD15` for the trial and `QHD65`
for the longer session. The table above lists the 120 fps markers. Each
marker requires the same space, hint and LF. The supervisor separately
authenticates the profile and duration with the peer before
starting either codec. The default helper remains the sole inventory source.

One UI thread owns the topmost prompt and Stop control. It publishes the
one-shot decision to the encoder thread. A remote or inactive console,
hidden or cloaked controls, display or device change, suspend or failed
route check invalidates the run. The same retained adapter and output are
rechecked during acquisition, before submission and before each encoded
unit leaves the host. Checks cannot be atomic with Windows topology changes
or an in-progress write. A blocked driver can delay teardown. The supervisor
must enforce the outer deadline.

The shared capture path retains one duplication lease, copies only a fresh
image to a private GPU texture at the verified source resolution and converts
it to BT.709 NV12. The default helper scales a 2560 × 1440 desktop to
1920 × 1080 during this D3D11 video processor operation. The 1440p60
helper keeps native 2560 × 1440 and requests H.264 Main Level 5.1.
The default 1080p60 helper leaves level selection to the encoder at 8 Mbps.
It requires Level 5.1 for either override. Other profiles retain their
levels when the bitrate changes. At 120 fps or with any override the helper
verifies the negotiated size, rate, square pixels, bitrate, profile and level.
For every fixed-level share, the helper applies the viewer's bounded checks
to actual encoded pictures before writing them.
For 2880 × 1800 the SPS must specify 1808 coded rows with eight alignment
rows removed at the bottom. All other experimental profiles require the
full coded area. An unexpected size, level, interlace or crop ends the
attempt. There is no CPU readback or fallback to another output.

After duplication starts, the host updates the visible Stop window's status
once to prompt a new presentation even on a still desktop. Only an unmasked,
post-start desktop update within 100 ms can initialize the private texture.
At each due tick with capacity, the host polls DXGI. A timeout or pointer-only
update allows one more conversion of that texture to a new NV12 input.
The host checks the route and permission again before submission and
rejects polls older than 100 ms. A pre-start, duplicate or obsolete image
invalidates the previous texture until a fresh update arrives. Protected
content, capture failure or lost approval aborts sharing.

The hardware MFT requests H.264 Main at 60/1 or 120/1 with the selected
average bitrate in bits per second. It uses four slots and at most 64
outstanding input credits. The trial covers 900 or 1,800 ticks respectively
including warm-up, starting at zero and skipping obsolete work. The trial
has a 20-second encoder deadline and a 25-second budget from approval
including setup and drain.

If conversion or sample preparation reaches the approved end time, the
host discards the unsubmitted picture and drains previously accepted inputs.
No new frame enters the encoder after the final deadline check. A stale
picture before that deadline still fails the share. Route and owner checks
remain mandatory, including during drain.

The binary stdout pipe carries the [live SIO1 records](README.md) and
`END1` count after matched drain and encoder shutdown. Each SIO1 record
includes the selected bitrate in bps. A mismatch ends the run. One validated unit
is bounded to 1 MiB. Each record has a one-second write deadline and the
owner and supervisor are rechecked before each nonblocking write. A partial
record is terminal. Only explicit local Cancel, Stop, Esc or close requests
can produce exit 5. Treat other nonzero exits as incomplete.

The [laptop child](../decode/README.md#live-display-player-for-one-approved-share)
uses `video-decode.exe --live-display <adapter>` by default. It limits pending pictures
to 16, decodes references in order, discards obsolete presentation work,
and clears a stalled picture after 500 ms. Its `FRAME` and `DONE` reports use
the existing supervisor format. A zero paint time earns no paint credit.
No media files or replay buffers are created.

## Measurement limits

The sharing header's source time is host QPC immediately before the
successful image `AcquireNextFrame` call, normalized to microseconds.
Refreshes retain this source time while their encode ticks advance.
Count these as delivered pictures only, excluding them from unique
acquisition and capture latency samples. The local-only diagnostic
still reports DXGI `LastPresentTime` and skips unchanged images. Encode time
marks validated output. Viewer reports use laptop QPC for decoder output
and completed GDI painting. These clocks require calibration.

Follow the [measurement protocol](../../../docs/measurement/001-capture-to-presentation.md)
before attempting a verdict. The pipe describes transmitted pictures only.
It lacks the complete acquisition ledger, coalesced-update counts,
independent display events and calibrated uncertainty required for the
all-capture latency gate. A software paint is distinct from observed output.
Keep hardware attribution, actual cadence, physical behavior and the
50 ms p95 gate unverified until independently reproduced. Keep #146 gated.

### Installed desktop duration modes

The supervisor can select `--share-display-1m`, `--share-display-5m`,
`--share-display-15m`, or `--share-display-60m` with the same display selection
and optional bitrate arguments as the existing host commands. The viewer selects
the matching `--live-display-1m`, `--live-display-5m`, `--live-display-15m`,
or `--live-display-60m` command. The owner prompt and viewer title show the
selected limit. The source tick count and acquisition span are bounded by that
limit; the existing drain and transfer grace periods remain in effect.

The local supervisor greeting uses `M` followed by the profile letter and a
three-digit minute count, then a space and the existing peer hint. Profiles
`A`, `B`, `C`, `D`, and `E` select 1080p60, 1440p60, 1440p120, 1600p120,
and 1800p120 respectively. For example, `MC015` selects 1440p120 for 15
minutes. A greeting for another duration or profile is rejected.
