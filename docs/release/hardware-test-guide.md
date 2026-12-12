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

For new keys, separately provision a trusted native OpenSSL 3 on **each**
PC. First Run uses the first existing executable below. Check its path
and SHA-256 against an independent record for that installation.

- `C:\Program Files\OpenSSL\bin\openssl.exe`
- `C:\Program Files\OpenSSL-Win64\bin\openssl.exe`

To check the first path in PowerShell, use the following command.
Substitute the second path only when the first is absent.

```powershell
(Get-FileHash -LiteralPath 'C:\Program Files\OpenSSL\bin\openssl.exe' -Algorithm SHA256).Hash
```

From the same [release](https://github.com/lhajoosten/stream-io/releases),
get SHA256SUMS.txt, INVENTORY.txt and your installer in a fresh folder.

- Gaming PC uses `Stream-IO-Host-<tag>-windows-x64.exe`.
- Laptop uses `Stream-IO-Laptop-<tag>-windows-x64.exe`.

Use the actual release tag in place of `<tag>`. Open ordinary interactive
PowerShell in the download folder. Run one step at a time and stop on
errors, uncertainty, warnings or policy blocks. Never bypass Windows
security or broaden network access.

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
Both owners must agree on the same revision.

Double-click the verified installer. Check the per-user folder shown.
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
your `host/` or `laptop/` list, including the guides, LICENSE.md and
THIRD-PARTY-NOTICES.txt. A clean install also has the inventory and
Inno Setup removal files (unins000.exe and unins000.dat). Stop on
unexpected files. For all prompts below, use the **64 hex digits** from
the independently checked records. Never approve a program based solely
on its own local hash.

## 2. Identify the graphics adapters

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

The laptop panel may use a different GPU. Choose the approved decoder.
On the host, verify the intended GPU model independently of vendor
`0x10DE`. Keep its adapter and attached output rows handy for step 5.

## 3. Pair offline, laptop first

Agree on two distinct private IPv4 addresses and one unused gaming PC
TCP port. With permission to check local network settings, use
`ipconfig` on each machine and read the IPv4 address of the approved
LAN adapter. Keep this output private.

Open **First Run** from the role's Start menu folder or use
the following command, first on the laptop and then when prompted on
the gaming PC.

```powershell
& .\stream-io-first-run.exe
```

1. **Laptop**. Choose **Laptop** then **Create or resume**. Enter the
   gaming PC's `IPv4:port` and the laptop's IPv4. Verify the OpenSSL
   path, enter its approved hash and choose **Create keys**. Leave the
   request fingerprint visible.
2. **Gaming PC**. Choose **Gaming PC** then **Create or resume**. Leave
   the address form open. On each PC open `%LOCALAPPDATA%\StreamIO\Exchange`
   in Explorer. Copy only `laptop.csr` from the laptop into the PC's
   Exchange folder using a private transfer. Never copy folders, private
   keys or anything from Pair. Never install a certificate in Windows.
3. **Gaming PC**. Enter the same endpoints and this PC's OpenSSL hash.
   Compare all eight request fingerprint groups with the laptop before
   signing. Copy only `pair-root.der`, `gaming-pc.der` and `laptop.der`
   back to the laptop's Exchange folder.
4. **Both**. Review the addresses, port and every group of all three
   certificate fingerprints side by side. Decline any difference. Each
   owner approves separately. Confirm **Paired here** on both machines.

Pairing opens no listener. An existing pair can use **Review pairing**.
For interrupted setup, resume only the same endpoints and verified draft.
See [First Run](../../prototypes/lan-video-contract/native-session/FIRST-RUN.md).

## 4. Test generated motion

Before any connection, confirm the approved private route. Have the
network owner limit any temporary inbound exception to the specific
host program, Private profile, gaming PC address and port, and paired
laptop address. Remove it when finished. Do not accept broad prompts or
expose a public port. Use one test at a time with fresh approval.

Choose **Motion test** on both sides. Enter the local adapter index,
the approved hash for `stream-io-setup-window.exe` and the local codec
hash from step 2. Verify and open the controls. Both choose **Balanced**
then **Review test** and confirm. Choose **Start live test** and approve
on the gaming PC first, then on the laptop within 60 seconds. Look for
moving bars and a changing counter. Compare both results. **Stop test**
cancels. Close the setup windows before another test.

For an approved [console test](../../prototypes/lan-video-contract/native-session/LIVE-TEST.md)
instead, run the matching commands in that same order. No desktop,
audio or input is shared.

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
8-bit SDR 1920 x 1080. From step 2 take `device` and `luid` from the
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
private. Repeat step 2 and this check after any reboot or display change.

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
  or retirement, revoke locally on each available machine. Open First
  Run, choose the role, then **Review pairing**, continue to manage
  and confirm revocation. Verify each result. Replacing a pair needs
  fresh keys on both PCs.
- Close all windows. In **Settings > Apps**, uninstall **Stream IO Host**
  or **Stream IO Laptop**. Uninstall leaves the separate
  `%LOCALAPPDATA%\StreamIO` profile, keys and approvals in place.
  Reinstallation cannot revoke them. Protect remaining data.

Record installation and removal separately from each physical test.
Report only the revision, role, Windows and driver versions, approved
operation, result and coarse observations. Keep addresses, fingerprints,
identifiers, private paths, commands, logs, images and sound out of reports.
