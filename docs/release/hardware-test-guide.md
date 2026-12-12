# Try Stream I/O on two Windows x64 PCs

Use **Host** on the gaming PC and **Laptop** on the viewer. Start with
generated motion. You can stop there. Whole-display sharing and the optional
audio and test pad are separate experiments. This unsigned preview cannot
control your game. Hardware support, sustained frame rate, physical latency
and audio sync still need independent testing.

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

- Gaming PC uses `Stream-IO-Desktop.exe` to install **Host**.
- Laptop uses `Stream-IO-Laptop.exe` to install **Laptop**.

Installer names stay the same across builds. Keep each build in its own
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
Installation does not start the app, install prerequisites, change trust
or firewall settings, or enable automatic updates. In PowerShell, set the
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

**For Bluetooth discovery**, choose **Bluetooth** after selecting the role
on each PC. Read the notice before choosing **Show code** or **Enter code**.
Both PCs need Bluetooth Low Energy. Nearby receivers may see the gaming
PC’s local IP. Pairing still uses the same private LAN.

Either way, the gaming PC waits on TCP 49018. If needed, have the network
owner limit temporary inbound rules to First Run on the Private profile,
the selected addresses, TCP 49018 on the gaming PC and, for LAN discovery
only, UDP 49017 on the laptop. Never forward a port or accept a broad prompt.

1. Open **First Run** from the gaming PC’s Start menu folder. Choose
   **Gaming PC**. Check the home network and choose **Show code**.
   If several networks appear, use **Next network** to find yours and
   confirm. Wait for the six digits to appear once the PC is listening
   and announcing. Keep them private. You have up to three minutes.
2. On the laptop, open **First Run** and choose **Laptop → Enter code**.
   Check the network, enter all six digits and choose **Find PC**.
   The laptop looks for a single invitation for up to six seconds.
3. On both screens check the PC address and port and laptop address.
   Compare **all eight digits** of the separate **Safety number** side by
   side. Cancel both attempts if anything differs or seems unexpected.
4. Choose **Approve pairing** on each device. Require **Paired here** on
   both. Each result confirms only that device’s approval. Remove any
   temporary pairing rules. You can choose **Home** and stop here.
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
to check for guest Wi-Fi or device isolation and review the First Run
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

On failure, cancel on both devices, wait for cleanup and reopen First Run
on each PC. An interruption can leave only one side paired. Revoke any
uncertain or one-sided approvals before trying a fresh code.

If already paired, choose **Review pairing**. Choose **No** to keep
the approval. If you started setup on an earlier build, close both old
guides. Revoke any one-sided approval
and use a fresh code on both devices. Keep old files private. Stop for
local recovery if a profile is incomplete. Never delete policy or lock files.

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

## 4. Test generated motion

Before a video test, confirm the approved private route. Have the
network owner limit any temporary inbound exception to the specific
host program, Private profile, gaming PC address and port, and paired
laptop address. Remove it when finished. Do not accept broad prompts or
expose a public port. Use one test at a time with fresh approval.

In First Run, choose **Motion test** on both sides. Enter the local
**Adapter index** from step 3 and choose **Verify files**. First Run
checks the setup window and your local codec against hashes built into
the kit. There are no hashes to type. Stop if verification fails.

Confirm opening the controls. Both choose **Balanced** then **Review test**.
On the laptop, leave **Player for this test only** set to **GDI (reference)**
for the first run. **D3D11 (experimental)** is optional for generated motion.

Confirm on both sides. Choose **Start live test** and approve
on the gaming PC first, then on the laptop within 60 seconds. Look for
steady color bars, a moving box and a changing counter. Compare both
results. **Stop test** cancels. Close the setup windows before another test.

After a successful test, check the [connection results](../measurement/d3d11-player.md#check-the-connection)
on both PCs. **Picture exchange latency p95** includes waiting for the
laptop’s reply. **Arrival jitter p95** measures how much the time between
pictures changes during transfer. At least 95% of samples fall at or below
the p95 value. Neither timing measures delay to the screen. Each PC reports
how many bytes it resent over TCP when available. Packet loss percentage
remains unknown even if that count is zero.

To [compare players](../measurement/d3d11-player.md) in RC.5, repeat step 4
with **High Quality** on both PCs for two fresh tests. Use GDI first, then
D3D11. Keep the player visible at the same size. Note any stutter, the
laptop’s full test and active rates, and the **D3D11 misses** breakdown
where available. Active rates cover the time between the first and last
paint or accepted submission. Neither rate measures screen FPS.
For detailed timings, follow the console steps in the comparison guide.

### Console settings for the optional tests

Skip this section if you’re stopping after the First Run motion test.
For the separate [console test](../../prototypes/lan-video-contract/native-session/LIVE-TEST.md)
or steps 5 and 6, set these values in the PowerShell window from step 1.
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

## 5. Share a clean display, view only

**Everything visible on the chosen desktop can be sent**, including
notifications, control windows and device names. Keep private content
off both screens. Prepare a clean moving test scene. Keep Stop visible
and stay present. Stop if anything unexpected could appear.

First require the approved pairing, [hardware encode](../../prototypes/windows-video/encode/README.md#approved-operator-procedure)
and [decode](../research/004-native-decoder-target-check.md) checks
and a Balanced trial with both hardware paths verified per the
[sharing procedure](../../prototypes/lan-video-contract/native-session/SHARE.md).
The installer and visible motion alone cannot establish GPU use.
Use the verified installed `video-encode.exe` and `video-decode.exe`
for these checks. The separate decoder check still needs its two
hash-verified synthetic files and an approved runner as described in
the linked procedure. These test inputs and tools are outside the kit.
Stop here if any evidence is missing.

Use one active physical path on the selected NVIDIA adapter,
HDMI, external DisplayPort or DVI, upright
8-bit SDR 1920 x 1080. From step 3 take `device` and `luid` from the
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

For video in **steps 5 and 6**, launch on the gaming PC first. Check each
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
Run one test at a time with fresh approval. Both test programs are
installed. Use only your own enrolled folder on each PC.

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

**Keep the approved scene moving throughout the test.** The encoder
skips unchanged frames and pointer-only updates. Audio and test input
travel with each video frame and its reply. A still menu can interrupt
both even on a healthy LAN. The audio queue holds eight 10 ms blocks.
Overflow turns audio off. After 250 ms without a completed frame exchange,
both channel permissions can expire. A one-second network read timeout
during streaming can end gameplay.

If video continues, check both controls and have both owners approve
any withdrawn channel again once motion resumes. If the session ends,
verify cleanup on both PCs before a fresh launch, approval and
authentication. A timeout alone cannot tell you what caused the stall.

With new approval, repeat step 5's precautions, selections and prompt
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

- Decline pending prompts. Use **Stop sharing** on the PC or
  **Disconnect** in the viewer or session controls. Ctrl+C also stops
  the synthetic and view-only console tests. Stop on both machines.
- For normal console completion require exit 0 on both. A nonzero
  result or interruption is incomplete. Check the viewer cleared,
  capture and sound stopped, held actions released, child programs
  and listener exited and the game stayed running. If unsure, keep
  both offline. Follow the [share recovery instructions](../../prototypes/lan-video-contract/native-session/SHARE.md)
  before a fresh attempt. Never delete policy or lock files.
- For lost devices, changed addresses, expired seven-day certificates
  or retirement, revoke locally on each available machine. In First
  Run, choose your role. If you see **Paired here**, choose
  **Review pairing**. An expired profile may take you directly to
  revocation. Confirm locally and check the result.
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
