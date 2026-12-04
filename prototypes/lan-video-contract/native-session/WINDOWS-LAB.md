# T051 owned-pair Windows lab recipe

This is a no-media, one-pair experiment. Use the reviewed commit supplied by the coordinator, the owner's private IPv4 addresses and the existing policy-approved firewall procedure. It does not configure Windows policy, discovery, network enrollment or system trust. Stop if the devices, addresses, fingerprints or policy are not confirmed. This recipe requires locally available Rust 1.100.1, MSVC build tools, Node 24.22.3/npm 11.19.1, WebView2, and OpenSSL. Install or provision those under the lab's existing authorization and policy. Do not copy private keys or CA signing key between devices or into the repository, task records, logs, or chat.

## Build and policy evidence

On each device obtain the **exact reviewed revision** through the lab's approved local transfer. In PowerShell from its checkout, record `git rev-parse HEAD` and compare it to the coordinator's candidate. On GameDesktop:

```powershell
cd prototypes/lan-video-contract/native-session
cargo +1.100.1 build --release --locked --bin stream-io-host
$hostExe = (Resolve-Path target/release/stream-io-host.exe).Path
Get-FileHash $hostExe -Algorithm SHA256
Get-AuthenticodeSignature $hostExe | Format-List Status,StatusMessage,SignerCertificate
```

On the laptop:

```powershell
cd prototypes/laptop-client-ui
npm ci
npm run build
cd src-tauri
cargo +1.100.1 build --release --locked --features native-session --bin stream-io-laptop-shell
$clientExe = (Resolve-Path target/release/stream-io-laptop-shell.exe).Path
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

In the native **Session** menu select **Connect to paired GameDesktop**. Read the 32-character hexadecimal ephemeral handle in the window title after it says Connected and compare it to the host console's `connected session` handle. Select **Disconnect**; require laptop Disconnected and host `closed session` with the same handle and a zero exit status. Failure or timeout is not a pass. Restart the host listener and explicitly connect again to demonstrate a fresh handle and clean reconnect. With a separately generated unpaired laptop certificate/profile, require connection failure and no Connected title; preserve the real profile. Also exercise closing the laptop window during connection/session and confirm the host exits and no listener remains. Never paste identities or keys into reports; report only matching/nonmatching handles, statuses, build hashes, signature status and observed outcomes.

The session expires at two minutes even if the user does not disconnect. The listener lasts at most its specified window, and is dropped after one accepted socket. On completion or failure, terminate any remaining lab process, confirm its listener has gone, and have the assigned owner remove the scoped temporary rule by its agreed expiry. No unattended listener is intended. Offline demo remains the default shell build without `--features native-session`.
