# Owner-approved native connection test

This [#141](https://github.com/lhajoosten/stream-io/issues/141) prototype checks a single gaming PC and laptop. No capture, media, input, discovery, network enrollment or firewall changes. It implements the [local enrollment policy](../../../docs/spec/003-lan-device-enrollment.md) in a separate opt-in shell mode. The default shell still runs the offline demo. The private fixed preview is a separate build and takes precedence if enabled.

## Disposable verification

Run from this directory with Rust 1.100.1, a native compiler, Python 3.10+ and OpenSSL 3. The [dedicated Windows workflow](../../../.github/workflows/native-session.yml) uses the pinned x64 MSVC 14.44 and SDK 10.0.26100.0 environment. Choose the local Rust host target for the fetch. The example uses native Windows.

```powershell
$env:RUSTUP_TOOLCHAIN = '1.100.1'
cargo fetch --locked --target x86_64-pc-windows-msvc
cargo fmt --check
cargo clippy --frozen --all-targets -- -D warnings
cargo clippy --frozen --features loopback-fixture --all-targets -- -D warnings
cargo test --frozen
python -E -B tests/run_owned_pair.py
```

The Python entry point runs the otherwise ignored tests with fresh short-lived synthetic certificates under a disposable private directory. It starts only the test host executable and Rust client on 127.0.0.1. The fixture build rejects LAN addresses and scripts the two owner choices in place of Windows dialogs. It checks read-only progress on both roles, cancellation at either step, missing credentials, unreadable records and a replacement saved while progress is open. The standard build rejects loopback, and neither build installs trust. The fixture exercises full TLS 1.3, both exact pins, missing credentials, mismatched profiles, disconnect, reconnect, revocation from either side, failed persistence, stale approval and key rotation. It checks listener expiry and process cleanup. Delete no user profiles. Keep only the test revision and coarse outcomes.

### Optional synthetic video on loopback

The [#144](https://github.com/lhajoosten/stream-io/issues/144) experiment is separate from the Windows device test. From the repository root, follow the [1080p60 fixture recipe](../../windows-video/fixture-gen/README.md#build-generate-and-verify) through generation and verification of `$build/first`. Use the same Bash session, with local FFmpeg and FFprobe 7.1.5, OpenSSL 3 and the frozen Cargo dependencies available for your local target. The runner refuses a different compressed stream or v1 index, even if a different encoder build produced a valid clip.

```sh
cd prototypes/lan-video-contract/native-session
cargo test --frozen --lib --features loopback-fixture
python3 -E -B tests/run_owned_pair.py --synthetic-video "$build/first"
```

This runs the no-media tests and adds a disposable host process and Rust client on 127.0.0.1. Only the fixture build includes the extra host flag and client subscription function. Without explicit opt-in on **both** ends the video opening fails. The standard host and laptop builds have no video protocol. No generated media, keys or frame hashes belong in source control.

After a fresh pinned mutual TLS 1.3 handshake, the opening tag `V601` replaces `OPEN` for exactly one synthetic clip. It carries the same fresh 16-byte session ID and requires the normal authorized acknowledgment. Requests contain `NEXT`, that ID and a one-based u32 picture number. Responses contain `AU01`, the ID, picture number, u64 synthetic PTS in 100 ns units, u32 byte count and one Annex B access unit. Integers are big endian. Both sides independently pin all 21,243 bytes and derive each picture boundary from the access unit delimiters. The client also checks the wire bytes against its local copy before exposing the **received** buffer. Each request and response write checks current enrollment under the policy lock. The client rechecks local approval and cancellation before delivery.

The client pulls one picture at a time into a 4,096-byte buffer. The next request waits for the bounded test sink. A stale, skipped, truncated or malformed picture aborts the dependent sequence without retry. Each socket operation has a five-second cap within one 15-second transfer deadline. After 60 pictures the peers use the normal authenticated close exchange. A cancelled or failed transfer drops the socket.

The test compares IDs, offsets, lengths and timestamps with the canonical CSV. It feeds FFmpeg in software, keeping stdin open and withholding picture 31 until the first decoded SHA-256 matches the offline reference. All 60 decoded hashes must match. The decoder has a 20-second watchdog and a 32 KiB receipt cap. A second session verifies fresh delivery. The harness also exercises cancellation, revocation on either side, interruption and stalled consumption. These are software checks only. Physical LAN delivery, live capture, hardware codecs, native presentation, cadence and latency remain unverified.

### Separate paired synthetic setup test

After enrollment and separate approval, follow the
[Windows setup procedure](../setup-test/README.md) for a one-shot transfer
of 600 synthetic pictures. Use its dedicated `setup-test` build and both
local prompts. The optional laptop launcher flag `--windowed` enables
local resize, fullscreen and exit on the received sequence. The fixed
popup remains the default. Neither the loopback build nor a local replay
can substitute for the paired test. Record visible behavior and cleanup
separately from software counters. Physical acceptance remains open.

## Windows builds

Device work requires [separate authorization and preflight](../../../docs/operations/physical-test-handoff.md). Use the exact reviewed revision and the pinned developer environment above, plus the Node and npm versions in the [laptop manifest](../../laptop-client-ui/package.json). Check every exit code and stop on failure. From the checkout root in developer PowerShell, with WebView2 available for subsequent GUI use:

```powershell
git rev-parse HEAD
$env:RUSTUP_TOOLCHAIN = '1.100.1-x86_64-pc-windows-msvc'
Remove-Item Env:TAURI_CONFIG -ErrorAction SilentlyContinue
Push-Location prototypes/lan-video-contract/native-session
cargo build --release --locked --target-dir target --target x86_64-pc-windows-msvc --bins
if ($LASTEXITCODE -ne 0) { throw 'Host build failed' }
$hostExe = (Resolve-Path target/x86_64-pc-windows-msvc/release/stream-io-host.exe).Path
$pairExe = (Resolve-Path target/x86_64-pc-windows-msvc/release/stream-io-pair.exe).Path
Pop-Location
Push-Location prototypes/laptop-client-ui
if ((node --version) -ne "v$(Get-Content .nvmrc)") { throw 'Unexpected Node version' }
if ((npm --version) -ne (node -p 'require("./package.json").engines.npm')) { throw 'Unexpected npm version' }
npm ci --ignore-scripts --no-audit --no-fund
if ($LASTEXITCODE -ne 0) { throw 'Dependency install failed' }
npm run build:native
if ($LASTEXITCODE -ne 0) { throw 'Native page build failed' }
Set-Location src-tauri
cargo test --release --locked --target-dir target --target x86_64-pc-windows-msvc --features native-session
if ($LASTEXITCODE -ne 0) { throw 'Shell tests failed' }
cargo build --release --locked --target-dir target --target x86_64-pc-windows-msvc --features native-session --bin stream-io-laptop-shell
if ($LASTEXITCODE -ne 0) { throw 'Laptop build failed' }
$clientExe = (Resolve-Path target/x86_64-pc-windows-msvc/release/stream-io-laptop-shell.exe).Path
Pop-Location
foreach ($image in $pairExe, $hostExe, $clientExe) {
    Get-FileHash $image -Algorithm SHA256
    (Get-AuthenticodeSignature $image).Status
}
```

The native feature serves only local HTML and CSS through the existing Tauri origin and CSP. The native menu updates one polite status region with fixed text. No saved name, address or error detail is sent to the page. The WebView cannot approve, connect, supply paths or transmit data. Rebuild `dist-native` with `npm run build:native` before compiling the shell after page or build changes. Cargo embeds only the static page and generated Tailwind stylesheet. Node is only needed at build time. The [Windows shell workflow](../../../.github/workflows/laptop-client-windows-shell.yml) covers the demo and private preview separately.

The session library pins rustls and webpki with the ring provider. They supply TLS, certificate checks, randomness and SHA-256 without system roots. The existing locked windows-sys release supplies Windows owner dialogs, access checks and certificate Key Usage inspection. The application adds no new protocol downgrade or system trust path. A build does not sign the binaries. Follow existing execution policy, including any required signing and verification. Record the final revision, binary hashes, signing status, Windows version and authorized environment separately from connection outcomes.

## Owner-managed enrollment

Provision the fixed owner-only NTFS folder once per device outside the checkout. For an existing profile, see revocation below. Never clear a profile to repair a failed update. The following is a concrete OpenSSL example; run in PowerShell with a locally approved `openssl` available. Set variables to the **confirmed actual** host and laptop private IPv4 addresses and a coordinated unused port on both devices. These addresses must match certificates and routing. Each device's private key is generated and remains there. The host generates and retains the short-lived CA signing key. Transfer only the indicated public files over a trusted out-of-band channel; check the hashes verbally or through the owner's already-authenticated channel before use. Do not send certificate material or private addresses to the coordination records.

On **both** machines, separately:

```powershell
$hostIP = 'REPLACE_HOST_IPV4'
$clientIP = 'REPLACE_LAPTOP_IPV4'
$port = 34951 # choose an owner-approved unused port
$pair = Join-Path $env:LOCALAPPDATA 'StreamIO\Pair'
New-Item -ItemType Directory -Path $pair -ErrorAction Stop | Out-Null
# Only the current owner is authorized. Review the resulting ACL before generating keys.
icacls $pair /inheritance:r /grant:r "$($env:USERDOMAIN)\$($env:USERNAME):(OI)(CI)F"
if ($LASTEXITCODE -ne 0) { throw "Cannot restrict profile access" }
icacls $pair
Set-Location $pair
"${hostIP}:$port" | Set-Content -Encoding ascii host-address.txt
$clientIP | Set-Content -Encoding ascii client-ip.txt
```

Verify the directory has no unexpected inherited or explicit read/write principals, including service accounts, and is not shared or synchronized. Stop and use an owner-managed secure directory if it does. Generate the laptop key and public CSR **on the laptop**:

```powershell
openssl req -new -newkey rsa:3072 -nodes -subj '/CN=Stream IO laptop' -keyout laptop-key.pem -out laptop.csr
openssl pkcs8 -topk8 -nocrypt -in laptop-key.pem -outform DER -out identity-key.der
if ($LASTEXITCODE -ne 0 -or !(Test-Path identity-key.der)) { throw "Key conversion failed; stop" }
Remove-Item laptop-key.pem
Get-FileHash laptop.csr -Algorithm SHA256
```

Transfer only `laptop.csr` to the gaming PC and verify its SHA-256 out of band. On **the gaming PC**, generate the CA and host identity and sign both public CSRs. Replace the extension IP variables above with actual values; OpenSSL commands must succeed. The host's CA key must remain protected in this directory and never be transferred.

```powershell
openssl req -x509 -newkey rsa:3072 -nodes -days 7 -subj '/CN=Stream IO pair CA' -keyout ca-key.pem -out ca.pem
openssl req -new -newkey rsa:3072 -nodes -subj '/CN=Stream IO gaming PC' -keyout host-key.pem -out host.csr
@("basicConstraints=critical,CA:FALSE", "keyUsage=critical,digitalSignature", "extendedKeyUsage=serverAuth", "subjectAltName=IP:$hostIP") | Set-Content -Encoding ascii host.ext
@("basicConstraints=critical,CA:FALSE", "keyUsage=critical,digitalSignature", "extendedKeyUsage=clientAuth", "subjectAltName=IP:$clientIP") | Set-Content -Encoding ascii laptop.ext
openssl x509 -req -in host.csr -CA ca.pem -CAkey ca-key.pem -CAcreateserial -days 7 -extfile host.ext -out host.pem
openssl x509 -req -in laptop.csr -CA ca.pem -CAkey ca-key.pem -CAcreateserial -days 7 -extfile laptop.ext -out laptop.pem
openssl x509 -in ca.pem -outform DER -out root.der
openssl x509 -in host.pem -outform DER -out identity.der
openssl x509 -in laptop.pem -outform DER -out peer.der
openssl pkcs8 -topk8 -nocrypt -in host-key.pem -outform DER -out identity-key.der
if ($LASTEXITCODE -ne 0 -or !(Test-Path identity-key.der)) { throw "Key conversion failed; stop" }
Remove-Item host-key.pem
Get-FileHash root.der,identity.der,peer.der -Algorithm SHA256
```

Transfer **only** `root.der`, host `identity.der`, and `laptop.pem` to laptop through the trusted channel; on the laptop save host `identity.der` as `peer.der`, convert `laptop.pem` to `identity.der`, and compare all three hashes with the host's corresponding public certificates:

```powershell
# With public files received in an owner-protected transfer folder:
Copy-Item 'REPLACE_TRANSFER_FOLDER\root.der' .\root.der
Copy-Item 'REPLACE_TRANSFER_FOLDER\identity.der' .\peer.der
openssl x509 -in 'REPLACE_TRANSFER_FOLDER\laptop.pem' -outform DER -out identity.der
Get-FileHash root.der,peer.der,identity.der -Algorithm SHA256
```

Both machines must independently compare host `root.der` to laptop `root.der`, host `identity.der` to laptop `peer.der`, and host `peer.der` to laptop `identity.der`. Verify the SAN IP, EKU and validity as well with `openssl x509 -inform DER -in identity.der -text -noout` and likewise `peer.der`. Confirm the owner-only ACLs and contents before use. This process trusts only these exact enrolled public certificates and the private CA, not system roots. Expiry requires a new owner-managed enrollment. No remote rotation or revocation mechanism exists.

## Check local progress

Open **Native session (no media)** on the laptop. The first menu row shows the last local check. **Refresh local pairing** repeats it without writing files or contacting the PC. The menu also updates after pairing review, on a Connect request and when a test ends.

Only **Saved here — PC availability unchecked** allows a connection attempt while idle. This checks the saved policy and permit on this laptop. Choose **Test setup (no media)** to check local credentials. On the gaming PC choose **Recheck** in **Stream I/O Host**. The PC may still be offline or have revoked access. Connect rechecks local approval, validates the profile and requires fresh mutual authentication. A missing pairing, revocation or unreadable state keeps Connect disabled. If a change is in progress, refresh after it finishes. If the status remains unreadable, keep both apps offline and follow the recovery instructions below.

On the gaming PC open **Stream I/O Pair** (`stream-io-pair.exe`). On the laptop open `stream-io-laptop-shell.exe` and choose **Native session (no media) → Approve or recover pairing · Pair a PC** when no usable approval is shown. The first window shows the role and saved local policy only. It never writes the profile, opens a listener or contacts the other device. The separate **Test setup** step checks local credentials and approval. Neither step confirms reachability or approval on the other device.

| Local status | Next step |
| --- | --- |
| No approval saved | Prepare both profiles and review approval below. |
| Approval saved | Check the other device separately. Choose **No** here to keep this approval. |
| Pairing revoked | Prepare a replacement with a new peer key before reviewing a fresh approval. |
| Cannot read local pairing status | Keep both apps offline. Check the owner-only profile and follow the recovery instructions below. No change is offered. |

**No** is the default at both steps. **Yes** on the first window only continues to review. If the policy changes while the window is open, close it and start again. A saved approval can still appear after an interrupted write, even if admission is blocked. Always follow the recovery instructions after a failed change.

## Recognize the saved PC

The approved row starts with **Gaming PC**. While idle, choose **Rename this PC** to give it a name on this laptop only. Use 1–24 English letters, digits, internal spaces or hyphens, including at least one letter or digit. Choose **Save**, or **Cancel** to keep the previous name. Reopen the laptop app and check that the name is still there and availability remains unchecked. The name is visible to anyone looking at this menu. Use a non-sensitive label.

The optional local `pc.name` file contains a format version, the current approval binding, the validated label and a checksum. Writes use `pc.name.next` and replace the old name under the existing policy lock. A missing, stale or damaged name falls back to **Gaming PC**. A staged name is never displayed. The name cannot supply a path, address or credential. A changed approval during a menu action requires a fresh review.

## Approve, connect and stop

1. On each device needing approval, continue from local progress to the separate approval question. Compare the exact two addresses, port and every group of all three SHA-256 fingerprints through the authorized channel. If one device already approved, compare against that device’s original verified addresses and public certificate hashes as above. Stop if you cannot verify them. Select **No** on any discrepancy. Only **Yes** on the approval question saves this pair locally. Check both local approvals before continuing.
2. With the approved private route and temporary firewall scope confirmed, open `stream-io-host.exe` on the PC. It opens idle. Choose **Wait for laptop** to start the 60-second wait. The console alternative is `& $hostExe $pair 60` with an explicit 1–300 second window. The listener drops after one accepted socket, including a rejected peer. A wrong source, expired wait or failed authentication ends the attempt. The host checks both the source IP and the approved laptop certificate.
3. On the laptop choose **Connect to paired gaming PC** within that wait. Require **Connected (no media)** below the laptop heading and a TLS 1.3 connected indication on the host. Hold idle at least two seconds. Select **Disconnect**. Require Disconnected on both sides. Close and reopen the host, choose **Wait for laptop** again and explicitly reconnect. Choose **Stop** on the PC and check the laptop result below. Test closing the laptop window both while connecting and during a session. The session expires after two minutes. Stop all owned processes, check listener cleanup, and remove temporary rules by the agreed expiry.
4. Record only coarse outcomes, including whether the states matched. Never export private addresses, peer names, fingerprints, session identifiers, credentials or application traffic. Hardware and Windows GUI evidence must be collected independently. The hosted no-media test cannot establish either.

For a separate visible Windows check, use a disposable authorized test account offline. Check keyboard access and readability at the normal display scale. Verify Connect starts disabled before approval. After approval, reopen the laptop without starting the PC and verify availability stays unchecked. Cancel a rename with Escape. Save a new name, relaunch and check the label. Choose **Forget this PC** and press Enter to verify the default **No**. During a test check the disconnect reminder and verify that removal from a second window is blocked. After disconnecting, forget in a second laptop window, then try the stale Connect action in the first. Reopen the menu and verify revoked status, disabled Connect and accessible pairing review. Use a separate disposable unreadable profile to check the error state. Never damage a real profile for a test.

## Retry the same PC once

Use **Alt+N** for **Native session**, then the arrow keys and Enter. The laptop reports progress below the heading. **Cancel connection** requests a stop during either attempt. **Disconnect** replaces it after authentication. An outstanding socket operation may take until its deadline to return. Connection actions stay disabled through local cleanup. Closing the window requests a stop and waits for that cleanup too.

| Laptop result | What to do |
| --- | --- |
| Connection timed out | A local operation reported a timeout. Check both devices and the host wait. |
| Could not connect | The laptop could not confirm a connection. Check both approvals, credentials and the host wait. |
| The gaming PC ended the test | The authenticated host signalled Stop. Retry is unavailable. Ask the owner to start a new wait before choosing Connect again. |
| Connection lost | An established test ended without a confirmed reason. Check the host and both approvals. A missed Stop, remote revocation or transport failure can look alike. |
| No pairing, approval revoked here, unreadable approval or changed pairing or name | Review the local menu. Refresh and verify both approvals before starting a new test. For a revoked or unreadable record, use the recovery instructions below. |
| Connection cancelled, disconnected or stopped here | No retry is offered. If a normal close was unconfirmed, check the host separately before starting another test. |

After the authenticated no-media opening, a desktop host Stop attempts one nonblocking TLS write under the current approval. The laptop requires the exact `STOP` record with the fresh 16-byte identifier from this session. The host never waits for delivery or a response. An older host, contention, a lost notification or an incomplete record can leave the reason unknown. A local cancel or disconnect keeps its own result. Normal disconnect still uses `CLOS` and `DONE`. Local revocation takes priority over a peer notice and disables both Connect and Retry.

After a timeout, connection failure or unexplained loss on the first attempt, **Retry this PC once** replaces Connect as the enabled action only for the same saved approval and name. It never runs automatically. Close and reopen the host, choose **Wait for laptop** again and explicitly choose Retry within 60 seconds. Retry reserves the saved PC again, rereads the profile and requires a fresh authenticated session. It uses the same five-second I/O phase limits and two-minute test limit. A failed retry ends the sequence. Start a new test explicitly only after resolving the problem.

On an authorized Windows test pair, interrupt an established test with **Stop** on the PC. Confirm the laptop reports **The gaming PC ended the test** when the message arrives. Check that Retry stays disabled and there is no automatic reconnection. In a separate authorized loss test, interrupt the established connection without using Stop. Require **Connection lost** before testing Retry. With keyboard and a screen reader, check that each visible transition updates one status, leaves focus in place and keeps the menu reachable. Retry after a fresh wait, then repeat and cancel while connecting. Try duplicate activation during cancellation. Require just one attempt and no early Connect. In a separate run, change the saved name or revoke the disposable pairing from another idle window before choosing Retry. Require the stale action to refresh the menu without starting a connection. Keep host observations separate from what the laptop can infer.

## Revoke, recover and replace

On the laptop, choose **Disconnect** first and wait for all laptop windows to finish connecting or disconnecting. Choose **Forget this PC** while idle. The default **No** keeps the approval. **Yes** revokes approval on this laptop and clears the local name, including any interrupted name write. It preserves the key history, local credentials and the other device’s approval. The existing PC key can no longer be approved here. Use **Approve or recover pairing · Pair a PC** for a fresh enrollment or to retry an interrupted revocation. A separate local `laptop.lock` protects the native menu’s connection attempt through teardown across laptop windows. No policy lock is held over an owner dialog.

On the gaming PC reopen **Stream I/O Pair** to revoke a lost laptop. From **Approval saved**, continue to the separate revocation question. Confirm locally even if certificates have expired or credentials are missing. Disconnect alone preserves pairing. Revoking on the PC can interrupt an active test without a clean disconnect result.

The directory must remain local, unsynchronized and restricted to the owner. The Windows checks require a single allow entry for the current user, inherited by files and folders. Never edit, restore or transfer the policy files. A checksummed versioned policy binds the local role, exact certificates, root and endpoint. It contains no private key. A cross-process lock serializes changes with each control write. Idle workers poll for revoked authorization every 50 ms. Authentication and close phases each have a five-second I/O deadline. Revocation invalidates the permit before replacing the policy. Bytes already queued cannot be recalled.

On any failed change, stop both apps and avoid reconnecting. Do not claim durable revocation. Check free space and owner permissions. Retry revocation after resolving the storage fault. If a staged `pair.next` remains after a crash or the committed records are unreadable, keep the pair offline for supervised recovery. Removing a failed write's staging file requires separate owner authorization and stopped processes. There is no automatic rollback, recovery from lost policy files, or guarantee against power loss or a hostile local owner. An interrupted or damaged record fails closed. A failure before the permit can be invalidated may leave the previous authorization intact.

For replacement, retain the policy and revoke first. Provision a new peer key and corresponding certificate, update both owner-managed profiles as required, then repeat the full confirmation flow. Reusing an old key under another certificate is denied. The prototype retains up to 128 distinct peer keys as hashes and refuses more rotations. No grant survives into a different pair. A changed address or certificate also requires explicit replacement. No installer, background service or media authorization is included.
