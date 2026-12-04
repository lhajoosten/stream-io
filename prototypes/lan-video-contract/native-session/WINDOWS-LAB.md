# T051 owned-pair Windows lab recipe

This is a no-media, one-pair experiment. Use the reviewed commit supplied by the coordinator, the owner's private IPv4 addresses and the existing policy-approved firewall procedure. It does not configure Windows policy, discovery, network enrollment or system trust. Stop if the devices, addresses, fingerprints or policy are not confirmed. This recipe requires locally available Rust 1.100.1, x64 MSVC 14.44 and Windows SDK 10.0.26100.0 developer PowerShell, Node 24.22.3/npm 11.19.1, WebView2, and OpenSSL. Install or provision those under the lab's existing authorization and policy. Do not copy private keys or CA signing key between devices or into the repository, task records, logs, or chat.

## Build and policy evidence

On each device obtain the **exact reviewed revision** through the lab's approved local transfer. In PowerShell from its checkout, record `git rev-parse HEAD` and compare it to the coordinator's candidate. On GameDesktop:

```powershell
cd prototypes/lan-video-contract/native-session
cargo +1.100.1 build --release --locked --target-dir target --target x86_64-pc-windows-msvc --bin stream-io-host
if ($LASTEXITCODE -ne 0) { throw "Host build failed; do not hash or run an older artifact" }
$hostExe = (Resolve-Path target/x86_64-pc-windows-msvc/release/stream-io-host.exe).Path
Get-FileHash $hostExe -Algorithm SHA256
Get-AuthenticodeSignature $hostExe | Format-List Status,StatusMessage,SignerCertificate
```

On the laptop:

```powershell
cd prototypes/laptop-client-ui
npm ci
if ($LASTEXITCODE -ne 0) { throw "Dependency installation failed" }
npm run build
if ($LASTEXITCODE -ne 0) { throw "Frontend build failed" }
cd src-tauri
Remove-Item Env:TAURI_CONFIG -ErrorAction SilentlyContinue
cargo +1.100.1 build --release --locked --target-dir target --target x86_64-pc-windows-msvc --features native-session --bin stream-io-laptop-shell
if ($LASTEXITCODE -ne 0) { throw "Laptop build failed; do not hash or run an older artifact" }
$clientExe = (Resolve-Path target/x86_64-pc-windows-msvc/release/stream-io-laptop-shell.exe).Path
Get-FileHash $clientExe -Algorithm SHA256
Get-AuthenticodeSignature $clientExe | Format-List Status,StatusMessage,SignerCertificate
```

No artifacts were built or signed on Windows in the implementation session. `cargo build` does not itself sign: if current enforcement requires a signed binary, have the authorized signer sign using the lab's existing policy-approved process before execution. Record hashes and signature status **after** signing on each device, along with Windows version and hardware. Do not weaken enforcement or assume unsigned binaries are permitted.

## Owner-managed enrollment

Use a new owner-only working folder on each machine outside the checkout. The following is a concrete OpenSSL example; run in PowerShell with a locally approved `openssl` available. Set variables to the **confirmed actual** host and laptop private IPv4 addresses and a coordinated unused port on both devices. These addresses must match certificates and routing. Each device's private key is generated and remains there. The host generates and retains the short-lived CA signing key. Transfer only the indicated public files over a trusted out-of-band channel; check the hashes verbally or through the owner's already-authenticated channel before use. Do not send certificate material or private addresses to the coordination records.

On **both** machines, separately:

```powershell
$hostIP = 'REPLACE_HOST_IPV4'
$clientIP = 'REPLACE_LAPTOP_IPV4'
$port = 34951 # choose an owner-approved unused port
$pair = Join-Path $env:USERPROFILE 'stream-io-t051-pair'
New-Item -ItemType Directory -Path $pair -ErrorAction Stop | Out-Null
# Only the current owner is authorized. Review the resulting ACL before generating keys.
icacls $pair /inheritance:r /grant:r "$($env:USERDOMAIN)\$($env:USERNAME):(OI)(CI)F"
icacls $pair
Set-Location $pair
"${hostIP}:$port" | Set-Content -Encoding ascii host-address.txt
$clientIP | Set-Content -Encoding ascii client-ip.txt
```

Verify the directory has no unexpected inherited or explicit read/write principals, including service accounts, and is not shared or synchronized. Stop and use an owner-managed secure directory if it does. Generate the laptop key and public CSR **on the laptop**:

```powershell
openssl req -new -newkey rsa:3072 -nodes -subj '/CN=T051 laptop' -keyout laptop-key.pem -out laptop.csr
openssl pkcs8 -topk8 -nocrypt -in laptop-key.pem -outform DER -out identity-key.der
if ($LASTEXITCODE -ne 0 -or !(Test-Path identity-key.der)) { throw "Key conversion failed; stop" }
Remove-Item laptop-key.pem
Get-FileHash laptop.csr -Algorithm SHA256
```

Transfer only `laptop.csr` to GameDesktop and verify its SHA-256 out of band. On **GameDesktop**, generate the CA and host identity and sign both public CSRs. Replace the extension IP variables above with actual values; OpenSSL commands must succeed. The host's CA key must remain protected in this directory and never be transferred.

```powershell
openssl req -x509 -newkey rsa:3072 -nodes -days 7 -subj '/CN=T051 pair CA' -keyout ca-key.pem -out ca.pem
openssl req -new -newkey rsa:3072 -nodes -subj '/CN=T051 GameDesktop' -keyout host-key.pem -out host.csr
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

Both machines must independently compare host `root.der` to laptop `root.der`, host `identity.der` to laptop `peer.der`, and host `peer.der` to laptop `identity.der`. Verify the SAN IP, EKU and validity as well with `openssl x509 -inform DER -in identity.der -text -noout` and likewise `peer.der`. Confirm the owner-only ACLs and contents before use. This process trusts only these exact enrolled public certificates and the private CA, not system roots. Key and certificate expiry requires a new owner-managed enrollment; there is no remote rotation or revocation mechanism.

## Listener and session

Agree a short listener start time and expiry with the lab owner and confirm the previously authorized scoped temporary Windows rule and its cleanup owner. Start GameDesktop console just before the laptop attempt, for example:

```powershell
& $hostExe $pair 60
```

The listener accepts at most one socket, then closes; a wrong source, failed authentication or timeout ends the process. On the laptop in a separate PowerShell, with `$clientExe` and `$pair` set as above:

```powershell
$env:STREAM_IO_PAIR_DIR = $pair
& $clientExe
```

In the native **Session** menu select **Connect to paired GameDesktop**. Read the 32-character hexadecimal ephemeral handle in the window title after it says Connected and compare it to the host console's `connected session` handle. Hold the connection idle for at least 2 seconds, confirm the title remains Connected, then select **Disconnect**; require laptop Disconnected and host `closed session` with the same handle and a zero exit status. Failure or timeout is not a pass. Restart the host listener and explicitly connect again to demonstrate a fresh handle and clean reconnect. Perform the unpaired-client admission check below; preserve the real profile. Also exercise closing the laptop window during connection/session and confirm the host exits and no listener remains. For a local observation record, manually transcribe the title handle and both host console events to a small lab log outside the pair directory immediately after each session; record whether they match and whether the app showed Disconnected. The handle is an ephemeral correlation identifier, not a credential. Never paste identities or keys into reports; report only matching/nonmatching handles, statuses, build hashes, signature status and observed outcomes.

## Unpaired-client admission check

Use a new owner-only disposable profile on the same laptop, with the **same real source IP and endpoint** and the **correct pinned host certificate and root**. Do not edit the enrolled host profile or its `peer.der`. The host must receive a correctly CA-signed, client-authentication certificate whose leaf differs from that enrolled pin; an invalid local profile or bad host pin does not establish host rejection.

On the laptop, create and inspect a separate ACL-protected directory as above. Copy only the enrolled public `root.der`, `peer.der`, `host-address.txt` and `client-ip.txt` into it, preserving the original profile. Generate a new private key and CSR locally:

```powershell
$unpaired = Join-Path $env:USERPROFILE 'stream-io-t051-unpaired'
New-Item -ItemType Directory -Path $unpaired -ErrorAction Stop | Out-Null
icacls $unpaired /inheritance:r /grant:r "$($env:USERDOMAIN)\$($env:USERNAME):(OI)(CI)F"
icacls $unpaired
Copy-Item "$pair\root.der", "$pair\peer.der", "$pair\host-address.txt", "$pair\client-ip.txt" $unpaired
Set-Location $unpaired
openssl req -new -newkey rsa:3072 -nodes -subj '/CN=T051 unpaired test' -keyout unpaired-key.pem -out unpaired.csr
openssl pkcs8 -topk8 -nocrypt -in unpaired-key.pem -outform DER -out identity-key.der
if ($LASTEXITCODE -ne 0 -or !(Test-Path identity-key.der)) { throw "Key conversion failed; stop" }
Remove-Item unpaired-key.pem
Get-FileHash unpaired.csr -Algorithm SHA256
```

Transfer only the CSR to GameDesktop and verify its hash out of band. On GameDesktop, in its protected `$pair` directory, sign the new CSR using the same CA and `laptop.ext` (which includes the same laptop IP SAN and clientAuth EKU):

```powershell
openssl x509 -req -in 'REPLACE_TRANSFER_FOLDER\unpaired.csr' -CA ca.pem -CAkey ca-key.pem -CAcreateserial -days 7 -extfile laptop.ext -out unpaired.pem
openssl x509 -in unpaired.pem -outform DER -out unpaired-public.der
Get-FileHash unpaired-public.der,peer.der -Algorithm SHA256
```

Verify the two leaf hashes differ. Transfer only `unpaired-public.der` to the laptop as `$unpaired\identity.der`, verify its hash matches, and inspect its IP SAN, clientAuth EKU and validity with `openssl x509 -inform DER -in identity.der -text -noout`. Confirm the copied host pin and root hashes still match the enrolled profile, and the unpaired directory ACL has no unauthorized access. The unpaired key remains on the laptop. For the actual test, start a fresh host listener, wait for `listener open`, set `$env:STREAM_IO_PAIR_DIR = $unpaired` in the laptop launch shell, start the app and select Connect. Require host `connection received; authenticating` followed by `connection refused or session failed`, nonzero host exit, and laptop connection failure without Connected. `listener expired`, no received event, or local setup failure is inconclusive; investigate rather than count it as a pass. Restore `$env:STREAM_IO_PAIR_DIR = $pair` before subsequent enrolled tests. Remove the disposable profile under the owner's established local key-disposal procedure after the run.

The session expires at two minutes even if the user does not disconnect. The listener lasts at most its specified window, and is dropped after one accepted socket. On completion or failure, terminate any remaining lab process, confirm its listener has gone, and have the assigned owner remove the scoped temporary rule by its agreed expiry. No unattended listener is intended. Offline demo remains the default shell build without `--features native-session`.
