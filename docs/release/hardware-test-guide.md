# Try Stream I/O on two Windows x64 PCs

Use **Host** on the gaming PC and **Laptop** on the viewer. If you have a
valid pairing, install the same verified build on both PCs, check the
adapters in step 3 and [share a clean desktop from the app](#share-your-desktop-from-the-app)
in step 5. The optional **Motion test** in step 4 sends generated pictures
and keeps the desktop private. This unsigned preview cannot control your
game. Hardware support, sustained frame rate, physical latency and audio
sync still need independent testing.

Only the device owners should run these steps, in person. Agree on each
operation and any results to retain before proceeding. Use the
[physical test handoff](../operations/physical-test-handoff.md).
If reading Hardware-Test-Guide.txt offline, find linked files in the
[project](https://github.com/lhajoosten/stream-io) at the exact Source
commit in INVENTORY.txt. This guide lives in docs/release.

## 1. Check and install one role per machine

Use ordinary accounts on local, unlocked consoles. Both PCs need x64
Windows 10 version 1803 or newer, a private LAN, accurate clocks,
fixed local NTFS storage outside sync, supported GPU
drivers, Direct3D 11, Media Foundation with H.264 support and Microsoft
Edge WebView2 Runtime (Evergreen). Keep the install and dependency paths
protected from replacement, without links or junctions.

Use only a reviewed build with this guide. If a matching
[release](https://github.com/lhajoosten/stream-io/releases) is available,
download SHA256SUMS.txt, INVENTORY.txt and your installer into a fresh folder.

- Gaming PC uses `Stream-IO-Setup.exe` to install **Host**.
- Laptop uses `Stream-IO-Setup.exe` to install **Laptop**.

The installer name stays the same across builds. Keep each build in its own
folder. Open ordinary interactive PowerShell in the download folder.
Run one step at a time and stop on errors, uncertainty, warnings or
policy blocks. Never bypass Windows security or broaden network access.

```powershell
Get-Content .\SHA256SUMS.txt
Get-Content .\INVENTORY.txt
Get-ChildItem -File | Get-FileHash -Algorithm SHA256 | Format-List Path,Hash
Get-ChildItem -File -Filter *.exe | Get-AuthenticodeSignature | Format-List Path,Status
```

Expect **NotSigned**. Compare the installer hash to its exact filename
in SHA256SUMS.txt. Independently confirm the release tag, full 40-character
source commit, installer and inventory hashes with the trusted build
record. Files from the same download alone cannot authenticate a publisher.
Both owners must use the same build. Check that the tag, source commit
and inventory hash match on both PCs.

Double-click the verified installer. In **Stream-IO Installer**, check
the role and the per-user folder before proceeding.
Installation does not pair devices, install prerequisites, change trust
or firewall settings, or enable automatic updates. At **Finish**, leave
**Open Stream I/O** unchecked until you verify the files. In PowerShell, set the
folder for **your role only**. Keep this console for later steps.

```powershell
# Gaming PC only
$app = Join-Path $env:LOCALAPPDATA 'Programs\Stream IO Host'
```

```powershell
# Laptop only
$app = Join-Path $env:LOCALAPPDATA 'Programs\Stream IO Laptop'
```

On each PC, check the installed files before launching anything.

```powershell
Set-Location -LiteralPath $app
Get-ChildItem -Force
Get-ChildItem -File | Get-FileHash -Algorithm SHA256 | Format-List Path,Hash
```

Check INVENTORY.txt against the verified download. Match every file in
your `host/` or `laptop/` list, including the guides, LICENSE.md,
THIRD-PARTY-NOTICES.txt and `Stream-IO Uninstaller.exe`. A clean install
also has the inventory and the Inno Setup removal files (unins000.exe
and unins000.dat). Stop on unexpected files.

After verifying the files, you can check **Open Stream I/O** for your role
and choose **Finish**. The option appears only on interactive, non-elevated
installs. To open the app later, choose **Stream-IO Host** or **Stream-IO
Laptop** in the Start menu. This replaces the old First Run shortcut.

Check the role. The app verifies the local window and codec against
embedded hashes before showing the controls. Stop on any failure. Opening
the app grants no permission. If both PCs show a current pairing, compare
the saved pairing on both devices via **Review pairing**, choose **Keep
pairing** and continue to step 3.

## 2. Pair with a six-digit code

Start with the gaming PC. Keep both screens in view. You don’t need
OpenSSL, a hash or a file transfer for code pairing.

Use the same approved Wi-Fi or Ethernet subnet. Check the private route
first. To check the addresses, get permission to run `ipconfig` on each
PC. Read the IPv4 address for the selected adapter and keep the output
private.

**By default**, the gaming PC announces an invitation to the selected
subnet on UDP 49017. Other devices can see the invitation and its source
address. The code stays private.

**For Bluetooth discovery**, choose **Bluetooth** after **Pair devices**
on each PC. Read the notice before choosing **Show code** or **Enter code**.
Both PCs need Bluetooth Low Energy. Nearby receivers may see the gaming
PC’s local IP. Pairing still uses the same private LAN.

Either way, the gaming PC waits on TCP 49018. If needed, have the network
owner limit temporary inbound rules to `stream-io-setup-window.exe` on the
Private profile, the selected addresses, TCP 49018 on the gaming PC and,
for LAN discovery only, UDP 49017 on the laptop. Never forward a port or
accept a broad prompt.

1. In **Stream-IO Host**, choose **Pair devices**. Check the home network
   and choose **Show code**.
   If several networks appear, use **Next network** to find yours and
   confirm. Wait for the six digits to appear once the PC is listening
   and announcing. Keep them private. You have up to three minutes.
2. In **Stream-IO Laptop**, choose **Pair devices** and **Enter code**.
   Check the network, enter all six digits and choose **Find PC**.
   The laptop looks for a single invitation for up to six seconds.
3. On both screens check the PC address and port and laptop address.
   Compare **all eight digits** of the separate **Safety number** side by
   side. Cancel both attempts if anything differs or seems unexpected.
4. Choose **Approve pairing** on each device. Check that both apps show
   **Paired here** and the home screen. Each result confirms only that device’s
   approval. Remove any temporary pairing rules. You can stop here.
   Pairing grants no access to the display, sound or controls.

### If pairing stops

**No invitation or Bluetooth unavailable?** Match the discovery method
and private subnet on both PCs. Keep one gaming PC nearby with a code
open. For Bluetooth, check that both devices support Bluetooth LE and
both radios are on. You can try LAN discovery on both with a fresh code.

**PC found but TCP 49018 failed?** Even with Bluetooth, the laptop makes
one LAN connection attempt lasting up to ten seconds. Check that the PC
address the laptop found matches the gaming PC’s selected IPv4 address.
A running timer can’t confirm the laptop can reach it. Ask the network owner
to check for guest Wi-Fi or device isolation and review the pairing
firewall rules above. Leave the firewall on.

With permission, run this read-only PowerShell check on the **gaming PC**
while the code is open and **before** choosing **Find PC**.

```powershell
Get-NetTCPConnection -LocalPort 49018 -State Listen
```

Look for the selected address under `LocalAddress`. This checks only
for a local listener. If there’s no match, stop and recheck the selected
network. Never probe the port with `Test-NetConnection` or another client.
A connection can consume the single attempt.

On failure, cancel on both devices, wait for cleanup and reopen the app
on each PC. An interruption can leave only one side paired. Revoke any
uncertain or one-sided approvals before trying a fresh code.

If already paired, choose **Review pairing**. Choose **Keep pairing** to
retain a known approval or **Revoke pairing** for a one-sided approval.
If the app reports **Pairing status unavailable**, finish any open pairing
steps and choose **Check again**. Close any older guides before using a new
code on both devices. Keep old files private. Stop for local recovery if a
profile is incomplete. Never delete policy or lock files.

## 3. Identify the graphics adapters for video

After approval for local inventory, run on both machines.

```powershell
& .\windows_preflight.exe --probe --list
$LASTEXITCODE
```

Require exit 0. Match the [adapter and display listing](../../prototypes/windows-api-probe/README.md#target-console-checks)
to the local GPU inventory, desktop arrangement and Windows Advanced
display settings. Keep the results private. Use decimal indices without
leading zeros. Never guess or substitute the Settings screen number.
Stop if ambiguous. Repeat after any reboot or display change.

The laptop panel may use a different GPU. Choose the approved decoder.
On the host, verify the intended GPU model independently of vendor
`0x10DE`. Keep its adapter and attached output rows handy for step 5.

Before a video test, confirm the approved private route. Run one test at
a time. Only the view-only tests described in [Test series](#run-consecutive-tests-from-the-laptop)
can reuse the host grant. Keep the firewall on and remove any temporary
rules after the test. Decline broad firewall prompts and keep router port
forwarding off for Stream I/O.

- For **desktop sharing** in the installed app, follow the
  [desktop connection and firewall steps](#prepare-the-desktop-connection)
  in **step 5**.
- For **Motion test** in the installed app, the gaming PC's listener uses
  the address and TCP port in the approved pairing. If an inbound rule is
  needed, have the network owner scope it to the installed
  `stream-io-setup-window.exe`, the Private profile, the paired gaming PC
  address and TCP port, and the paired laptop address.
- For **separate console tests**, follow their configured endpoint and
  scope any exception to the console executable for that test.

## Run consecutive tests from the laptop

1. Open **Test series** on the paired gaming PC. Choose **Find displays**, select a clean 2560 × 1440 display and choose **Allow laptop tests**. Keep the app open. The entire display including notifications can be seen during each run.
2. Open **Test series** on the paired laptop. Choose **Run at 60 Mbps** or **Run at 120 Mbps**. Each run targets 1440p120 for 15 seconds with automatic diagnostics. Repeat or switch rates from the result. Export the ZIP on the laptop and check runs.csv for missing reports.
3. End the grant with **Stop allowing tests** on the gaming PC or close the host app. A failed or interrupted host run also ends the grant. After a failure or restart, check the pairing, display and cleanup on the gaming PC before granting permission again. This mode grants no audio, input or extended session.

## 4. Test generated motion

Open **Advanced** in each app. Check **Adapter** against the approved
local index from step 3. Leave it at 0 only if that is the right adapter.
If the correct index is outside the offered range (0–15), stop.

Both choose **Balanced** then **Review test**.
On the laptop, leave **Player for this test only** set to **GDI (reference)**
for the first run. **D3D11 (experimental)** is optional for generated motion.

Before starting, check the preset, adapter and paired devices on both
sides. Confirm the local files against step 1, including `video-encode.exe`
on the gaming PC and `video-decode.exe` on the laptop. Get both owners’
permission first.

1. Choose **Start live test** on the gaming PC. This is the final local
   approval for **one generated motion test** in the installed app. The PC
   can start listening immediately. There is no second approval popup.
2. Within 60 seconds choose **Start live test** on the laptop to approve
   receiving this test. Look for color bars, a moving box and a changing
   counter. Compare both results. **Stop test** cancels.
3. Before trying again, verify both codecs, the player and listener have
   closed. Each **Start retry** gives fresh permission for just that
   attempt. Desktop sharing keeps its own native prompts. The private
   kit and console tests still require separate local approval.

After a successful test, check the [connection results](../measurement/d3d11-player.md#check-the-connection)
on both PCs. Compare **Send gap p95** with **Arrival gap p95**. A long
**Decoder handoff p95** can point to delays feeding the laptop decoder.
**Arrival jitter p95** measures changes in spacing for consecutive pictures.
**Picture exchange latency p95** includes waiting for the reply. None of
these isolates LAN delay. The local TCP round-trip estimate is a snapshot
at the end. Packet loss remains unknown even with zero retransmitted bytes.
At least 95% of samples fall at or below the p95 value.

Record active GPU video engine samples out of valid samples on both PCs.
Look for encode activity on the gaming PC and decode activity on the laptop.
Unavailable counters leave acceleration unknown. Even positive samples
cannot prove hardware processing for every picture.

To [compare players](../measurement/d3d11-player.md) in RC.7, repeat step 4
with **High Quality** on both PCs for two fresh tests. Use GDI first, then
D3D11. Keep the player visible at the same size. Note stutter, full test
and active rates, and gaps between paints or accepted submissions. For
D3D11, record slot waits, the **D3D11 misses** breakdown and matched video
presents out of accepted pictures. Include valid gaps with the refresh gap
p95. A missing match needn’t mean a dropped picture. Neither player’s rate
measures screen FPS.
For detailed timings, follow the console steps in the comparison guide.

## 5. Share a clean display, view only

**Everything visible on the chosen desktop can be sent**, including
notifications, control windows and device names. Keep private content
off both screens. Prepare a clean moving test scene. Keep Stop visible
and stay present. Stop if anything unexpected could appear.

Use one active physical output on the selected NVIDIA adapter, connected
via HDMI, external DisplayPort or DVI, upright in 8-bit SDR. The source
must be 1920 × 1080 or 2560 × 1440. You can choose one of two eligible
monitors. Leave Windows resolution and scaling alone.

Match **resolution, frame rate, bitrate and duration** on both PCs.
Check the corresponding files against the verified INVENTORY.txt from
step 1. Changing bitrate uses the same helpers for that stream target.

| Stream target | Eligible desktop | Gaming PC | Laptop |
| --- | --- | --- | --- |
| **1080p** (default), 60 fps | 1920 × 1080 or 2560 × 1440 | `video-share.exe` | `video-decode.exe` |
| **1440p · Experimental**, 60 fps | 2560 × 1440 only | `video-share-1440.exe` | `video-decode-1440.exe` |
| 2560 × 1440, 120 fps | 2560 × 1440 only | `video-share-1440-120.exe` | `video-decode-1440-120.exe` |
| 2880 × 1600, 120 fps | 2560 × 1440 only | `video-share-1600-120.exe` | `video-decode-1600-120.exe` |
| 2880 × 1800, 120 fps | 2560 × 1440 only | `video-share-1800-120.exe` | `video-decode-1800-120.exe` |

At 1080p the host reduces a 2560 × 1440 desktop to 1920 × 1080. At
1440p it sends the full desktop. For both 2880-wide options, the host
scales the whole desktop to fit, with black padding where needed.
Neither option adds source detail or changes a display mode. The
1800-line picture uses 1808 coded rows with eight padding rows cropped
by the codec.

### Choose a desktop bitrate

The **Bitrate** control applies to all five view-only profiles in the
installed app, for both durations. **Profile default** requests 8 Mbps
at 60 fps and 60 Mbps at 120 fps. To try a higher video bitrate, choose
**120 Mbps** or **240 Mbps** on both PCs. These are targets. Actual
traffic varies with the encoder and scene. Allow extra LAN capacity
for bursts and protocol overhead. Higher bitrates can reduce compression
artifacts, but a congested connection may skip pictures or disconnect.

Both devices need H.264 Main support at the selected size, frame rate
and bitrate. At 1080p either bitrate override requires Level 5.1.
At 2560 × 1440 the stream needs Level 5.1 for 60 fps or 5.2 for 120 fps.
Both 2880 options need Level 6.0, which some Windows codecs and GPUs
cannot handle. Even with the required level, a codec may reject a high
bitrate. A single encoded picture over 1 MiB also stops the attempt.
There is no automatic fallback.

### Prepare the desktop connection

Install both roles from the same verified build so both apps use the same
desktop discovery ports. Keep the existing pairing if it is valid and both
devices still use their enrolled LAN addresses. Use **Review pairing** on
both devices if you need to check. A new TCP port for sharing needs no new
pairing. If a device or paired address has changed or the pairing has
expired, follow [the pairing recovery steps](#stop-recover-or-uninstall).

After the gaming PC owner approves a share, Windows assigns a free TCP
port on the paired gaming PC address for that attempt. Host listens for
desktop discovery on the first available UDP port on that address from
**49017, 40491, 30491, 20491, 60491**. After laptop approval, the app tries
those ports on the paired gaming PC and verifies the signed reply using
the saved pairing. Both apps still authenticate the TCP connection and
require matching stream settings. There is no port to enter on either PC.
The gaming PC owner must still confirm the monitor before capture starts.
If Host reports that none of the discovery ports are available, close any
other Stream I/O pairing or sharing sessions on the gaming PC and try again.

If the firewall blocks the connection, ask the network owner to review
temporary custom inbound rules on the **gaming PC**. Scope both rules
to the full path of the installed `stream-io-setup-window.exe`, the
**Private** profile, the paired gaming PC IPv4 address as the local
address, and the paired laptop IPv4 address as the remote address.
Use UDP local ports **49017, 40491, 30491, 20491, 60491** for discovery and
a separate TCP rule for the Windows-assigned local port. The TCP port can
change every attempt.
If specifying the assigned port is impractical, keep the same program,
profile and address restrictions and allow any local port for **TCP only**.
Remove the temporary rules when finished. [Microsoft's custom Windows Firewall rules guide](https://learn.microsoft.com/en-us/windows/security/operating-system-security/network-security/windows-firewall/configure).

### Share your desktop from the app

1. If you just tested motion, choose **Back to desktop**. On both paired
   home screens, open **Advanced** to check **Adapter** against step 3.
   Leave the default 0 when confirmed locally, for example NVIDIA on the
   gaming PC and Intel on the laptop.
2. On the gaming PC choose **Find displays**. This checks local display
   information without capturing a picture. Choose the intended **Display**
   by its DISPLAY number and size. If two displays have the same size,
   use the exact output from step 3. Stop if the list is empty or unclear.
   Refresh the list after a restart or hardware change.
3. Choose **1 minute** on both sides (the default). For longer sharing, both
   devices must select the same **5 minutes**, **15 minutes**, or **60 minutes**.
   Start with **1080p** and
   **Profile default**. For later trials with a 2560 × 1440 display,
   choose **1440p · Experimental** for 60 fps or matching dimensions
   in the experimental 120 fps row. Match **Bitrate** on both PCs.
   On the gaming PC choose **Share desktop**. In the native window
   check the addresses, paired peer fingerprint, codec hash, action,
   resolution, fps, Mbps and duration against the approved records.
   Choose **Approve once** within 60 seconds only if
   correct. Enter alone on opening does not approve the request. Choose
   **Cancel** or press Esc to decline.
4. The gaming PC now waits up to 60 seconds. On the laptop choose
   **Watch desktop** and check its native prompt the same way. Approve
   only the expected gaming PC. The laptop then discovers the assigned
   port through the approved pairing. After authentication the host has a
   separate 30-second confirmation. Verify the physical monitor, source
   and stream dimensions and laptop fingerprint prefix before choosing
   **Share display once**. Decline any unexpected or ambiguous prompt.
5. Check that the laptop shows the moving scene on that monitor. Keep
   native controls accessible. Use **Stop sharing** or Esc in the host
   sharing window, **Disconnect** in the viewer or **Stop** in the app
   to end the attempt.
   Stop on both PCs and [check cleanup](#stop-recover-or-uninstall).
   A local stop cannot recall pictures already sent.
6. On normal completion, compare the picture and skipped tick counts
   on both PCs. When the desktop is still, the gaming PC keeps checking
   for changes and sending refreshes. Those pictures count toward video
   delivery, but each refresh uses the same desktop image. A stall or
   disconnect can end the session early. A resolution, frame rate,
   bitrate or duration mismatch prevents sharing. If either side fails,
   check cleanup, matching builds, the paired addresses, the private route,
   scoped firewall rules and the display before trying again.
   To return to the original settings, choose **1080p** and **Profile
   default** on both PCs and start a fresh attempt.
7. For a longer attended session, return **Back to home** and repeat
   with the same **5 minutes**, **15 minutes**, or **60 minutes** selected
   on both sides. Check the duration at each prompt and approve the display
   on the gaming PC. Stay present. Each attempt needs fresh local approvals.
   A running session cannot be extended.

To compare bitrates, hold the scene, resolution and frame rate fixed.
Run a fresh 1-minute trial with **Profile default** and then one for
each higher target supported by both devices and the LAN. Confirm the
requested Mbps in both native approvals each time. Compare fine detail
during motion, received pictures and skips. The approval confirms the
requested bitrate. Task Manager includes protocol overhead and other
applications. Use the measured video payload rate below for comparisons.

On builds with desktop diagnostics, compare **H.264 payload (bytes)** and
**Longest skip between pictures** on both completion screens. Both values
should match across the pair. Payload sums compressed picture bytes,
including refreshes, without transport overhead. Local time includes
approval, so dividing by it cannot establish active bitrate.

For source ticks 0, 4 and 5, the longest skip is three ticks. A single
picture or a contiguous run gives zero. Unused ticks after the last
picture count toward **Skipped source ticks** only. Neither count
establishes packet loss, a display stall or its cause. Review **Frame timings**
on a successful run. Enable **Collect diagnostics** on both machines before
testing and choose **Export diagnostics ZIP** on the laptop after the trials.
If a report is missing, choose **Sync saved reports** on the gaming PC,
then on the laptop within 30 seconds. Export the ZIP again. If the peer
is unreachable, select **Save host ZIP** locally on the gaming PC.
If collection is off, preserve **Local frame history** manually on both
devices before leaving each result, including after an interruption. See the
[desktop timing comparison](../measurement/live-diagnostics.md#compare-installed-desktop-sessions)
to locate delays and interpret the worst ticks.

To check a quiet desktop, start a fresh approved trial with a clean,
still scene. Leave it untouched for six seconds, move only the pointer,
then move an approved window. The picture should stay visible without
flashing black and show the window moving. The pointer itself may be
absent. Repeat separately for each supported profile. Check Stop
while the scene is still. If video delivery stalls, the viewer should
still clear the picture after half a second.

All profiles use H.264 video only and the GDI reference player.
Motion presets and D3D11 settings do not change desktop sharing.
For each 120 fps trial record the source and viewer refresh rates,
Windows and driver versions, adapter models, selected profile, elapsed
time, received pictures and skips. Use a moving scene with distinct
corners. Check for missing edges, distortion, stutter and proper Stop
behavior. Compare against a fresh 60 fps run under the same conditions.
A 1-minute trial has 7,200 scheduled ticks at 120 fps. A full
60-minute attempt has 432,000. These counts do not measure unique
pictures or screen refreshes. Successful viewing alone cannot establish
sustained frame rate, hardware acceleration or latency. Keep the
experiments separate from the 1080p hardware qualification below.

### Size the picture on the laptop

Use **Fit / 1:1 (F8)** in the viewer or press **F8** with the player in
focus. This changes only the local presentation. At 200% Windows scaling,
a 2880 × 1800 panel can have a logical size of 1440 × 900. Use physical
pixels when checking fullscreen sizing on that panel.

- **Fit** starts each session with the largest centered stream frame.
  At 1080p or 1440p expect 2880 × 1620 with 90 black pixels above
  and below. A 2880 × 1800 stream fills the panel with the same
  90-pixel bars inside the video. A 2880 × 1600 stream leaves 100
  pixels above and below, plus narrow black bars inside the video
  at the sides.
- **1:1** centers one physical pixel per decoded pixel. For a 1920 × 1080
  stream expect 480 black pixels on each side and 360 above and below.
  For 2560 × 1440 expect 160 on each side and 180 above and below.
  Both 2880-wide streams already fit this panel pixel for pixel.
  A smaller window uses Fit until there is room for 1:1.

### Console settings for the optional tests

Skip this section if you’re using only the app.
For the separate [console test](../../crates/session/LIVE-TEST.md)
or the console procedures below, use the PowerShell window from step 1.
Use the approved adapter from step 3 and all 64 hexadecimal digits
from the independent build records for each hash. Never approve a
program based solely on its own local hash.

```powershell
# Gaming PC only
$hostAdapter = Read-Host 'Approved NVIDIA adapter index'
$encoder = Join-Path $app 'video-encode.exe'
$encoderPin = Read-Host 'Approved host/video-encode.exe SHA-256'
```

```powershell
# Laptop only
$laptopAdapter = Read-Host 'Approved decoder adapter index'
$decoder = Join-Path $app 'video-decode.exe'
$decoderPin = Read-Host 'Approved laptop/video-decode.exe SHA-256'
```

Only for a separately approved console motion test, run the matching
commands below, gaming PC first. No desktop, audio or input is shared.

```powershell
# Gaming PC
& .\stream-io-live-test.exe host $hostAdapter Balanced $encoder $encoderPin
$LASTEXITCODE
```

```powershell
# Laptop
& .\stream-io-live-test.exe laptop $laptopAdapter Balanced $decoder $decoderPin
$LASTEXITCODE
```

### Console display test and hardware qualification

Keep the original 1080p helpers for these console steps and gameplay.
All dedicated desktop helpers are for supervised sharing in the
installed app only.

First require the approved pairing, [hardware encode](../../prototypes/windows-video/encode/README.md#approved-operator-procedure)
and [decode](../research/004-native-decoder-target-check.md) checks
and a Balanced trial with both hardware paths verified per the
[sharing procedure](../../crates/session/SHARE.md).
The installer and visible motion alone cannot establish GPU use.
Use the verified installed `video-encode.exe` and `video-decode.exe`
for these checks. The separate decoder check still needs its two
hash-verified synthetic files and an approved runner as described in
the linked procedure. These test inputs and tools are outside the kit.
Stop here if any evidence is missing.

Use the display requirements at the start of step 5.
From step 3 take `device` and `luid` from the
adapter row and `index` and `display` from its intended output row.
For `\\.\DISPLAY1`, enter only `DISPLAY1`.

```powershell
# Gaming PC only
$outputIndex = Read-Host 'Attached output index on this adapter'
$pci = Read-Host 'device including 0x and four hex digits'
$luid = Read-Host 'luid including both eight-digit halves and colon'
$display = Read-Host 'DISPLAY followed by its number'
$shareEncoder = Join-Path $app 'video-share.exe'
$sharePin = Read-Host 'Approved host/video-share.exe SHA-256'
```

After approval for local inventory, run the
[same-boot routing check](../../prototypes/windows-dxgi-capture/README.md#metadata-only-nvidia-host-routing-check)
on the gaming PC. The installed helper only reads DXGI metadata.

```powershell
# Gaming PC only
& .\dxgi-routing.exe --check-host-routing $hostAdapter $outputIndex $pci $luid
$LASTEXITCODE
```

Require exit 0 and `ok scope=routing-only`. Match the adapter, output,
device, LUID and desktop bounds to the intended display. Keep the results
private. Repeat step 3 and this check after any reboot or display change.

For console video in **steps 5 and 6**, launch on the gaming PC first.
Check each
prompt's mode, duration, addresses, full peer certificate fingerprint
and local codec hash. Approve each within 60 seconds only if correct.
Start the laptop during the PC's 60-second wait. After authentication,
the gaming PC owner must also check the laptop fingerprint prefix and
exact display details, then choose **Share display once** within 30
seconds. Expect up to 15 seconds of video, requesting 1080p60 at 8 Mbps.

For a separately approved longer video session in step 5 or 6, append
`--up-to-65-minutes` to **both** video commands for the same mode. Verify
the longer duration on both sides and choose **Share up to 65 minutes**
on the PC. Stay present throughout. An existing run cannot be extended.

```powershell
# Gaming PC
& .\stream-io-share.exe host $hostAdapter $outputIndex $pci $luid $display $shareEncoder $sharePin
$LASTEXITCODE
```

```powershell
# Laptop
& .\stream-io-share.exe laptop $laptopAdapter $decoder $decoderPin
$LASTEXITCODE
```

Check the intended picture on the laptop and compare both reports.
Expect matching picture and skipped-tick counts and `live_display=complete`
for a normal short run. For long runs check `live_display_session=complete`
and matching `observations_sha256`. Confirm cleanup below.

## 6. Try attended gameplay controls

Complete the separate [audio](../../prototypes/windows-audio/README.md#paired-audio-trial)
and [input](../../prototypes/windows-input/README.md#paired-trial) checks in the
[gameplay procedure](../../prototypes/windows-audio/PLAY.md) first.
End any active Test series first. Its permission covers view-only video.
Run one test at a time and obtain fresh approval for each audio or input trial.
Both test programs are installed. Use only your own enrolled folder on each PC.

```powershell
$pairFolder = Join-Path $env:LOCALAPPDATA 'StreamIO\Pair'
```

For the audio procedure, replace `cargo run --locked --offline --` with
`& .\stream-io-audio-output.exe` and the profile placeholder with `$pairFolder`.
Start with the generated tone and muted receiver. Only try system
playback with separate permission to share all sound on that output.
Close the audio trial on both PCs before checking input.

For the paired input trial, open each role's test window.

```powershell
# Gaming PC
& .\stream-io-input-fixture.exe --trial-host $pairFolder
```

```powershell
# Laptop
& .\stream-io-input-fixture.exe --trial-laptop $pairFolder
```

Check **Control OFF** on both. Keep both windows in the foreground.
Choose **Listen** on the gaming PC, then **Connect** on the laptop
within 30 seconds. Verify both windows report a paired peer with control
still off. If expected, choose **Approve locally** on the PC. Focus the
laptop pad and check movement and button holds on the built-in target.
Follow the paired trial checks for **Stop** and focus loss. Verify
**Control OFF** and no held buttons. Close both windows before
starting another test.

**Keep the approved scene moving throughout the test.** Audio and test
input travel with each video frame and its reply. Even with refreshes
during quiet scenes, a video stall can interrupt both on a healthy LAN.
The audio queue holds eight 10 ms blocks.
Overflow turns audio off. After 250 ms without a completed frame exchange,
both channel permissions can expire. A one-second network read timeout
during streaming can end gameplay.

If video continues, check both controls and have both owners approve
any withdrawn channel again once motion resumes. If the session ends,
verify cleanup on both PCs before a fresh launch, approval and
authentication. A timeout alone cannot tell you what caused the stall.

With new approval, repeat step 5's console precautions, selections and prompt
checks using **only** the following commands. Use an interactive console
without redirection. This starts view only. Neither optional channel is
required. Each needs its own explicit permission from both owners.

```powershell
# Gaming PC
& .\stream-io-audio-output.exe --owner-approved --play host $hostAdapter $outputIndex $pci $luid $display $shareEncoder $sharePin
$LASTEXITCODE
```

```powershell
# Laptop
& .\stream-io-audio-output.exe --owner-approved --play laptop $laptopAdapter $decoder $decoderPin
$LASTEXITCODE
```

Once **Live**, verify both channels are off. Use the laptop's
**Show controls / diagnostics** if needed.

- **Sound**. Protect hearing and close calls and alerts first. Choose
  **List outputs** and pick one unambiguous output per PC. The gaming PC's
  **Share all playback** sends everything playing on that output, even
  when muted on the laptop. No microphone is opened, but monitored inputs
  may be audible in the mix. Choose **Receive muted** on
  the laptop, check silence, then **Unmute** at a safe low level only
  when ready. **Mute** is local. Use **Stop audio** to end sharing or
  before choosing another output.
- **Test input**. Choose **Grant test input** on the PC and
  **Use test input** on the laptop. Tab or click to focus the test pad.
  Try Left/Right, Space and left mouse against the built-in host target
  only. Tab away and check held actions release. Use **Revoke input**.
  Nothing is injected into Windows or a game.

Compare both console results, including audio failures and drops.
A clean video close alone cannot prove sound or input worked.

## Stop, recover or uninstall

- Decline pending prompts. For desktop sharing use **Stop** in either app,
  **Stop sharing** on the PC or
  **Disconnect** in the viewer or session controls. Ctrl+C also stops
  the synthetic and view-only console tests. Stop on both machines.
- For normal console completion require exit 0 on both. A nonzero
  result or interruption is incomplete. Check the viewer cleared,
  capture and sound stopped, held actions released, child programs
  and listener exited and the game stayed running. If unsure, keep
  both offline. Follow the [share recovery instructions](../../crates/session/SHARE.md)
  before a fresh attempt. Never delete policy or lock files.
- For lost devices, changed addresses, expired seven-day certificates
  or retirement, revoke locally on each available machine. In the app,
  choose **Review pairing**, then **Revoke pairing**. Check the result.
  Replacing a pair needs fresh keys on both PCs.
- Close all windows. Choose **Stream-IO Uninstaller** in your role’s Start
  menu or remove **Stream-IO Host** or **Stream-IO Laptop** in
  **Settings > Apps**. The Start menu opens `Stream-IO Uninstaller.exe`,
  which uses the registered Inno Setup uninstaller. Check the role
  in **Stream-IO Uninstaller** before confirming. Removal leaves the
  `%LOCALAPPDATA%\StreamIO` profile, keys and approvals in place.
  Reinstallation cannot revoke them. Protect remaining data.

Record installation and removal separately from each physical test.
Report only the revision, role, Windows and driver versions, approved
operation, result and coarse observations. Keep codes, check digits, addresses,
fingerprints, identifiers, private paths, commands, logs, images and
sound out of reports.
