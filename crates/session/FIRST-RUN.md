# Pair two Windows PCs

Start on the **gaming PC**. Keep the laptop beside you. Stream I/O creates the keys on each device. Pairing with a code requires no extra software, hash entry or file transfer. Pairing alone never starts a stream or grants screen, sound or input access.

## Pair with a six-digit code

Use the same reviewed build on both PCs. Follow the [owner-operated handoff](../../docs/operations/physical-test-handoff.md) and check the [network scope](#network-and-storage) before starting. Open the installed **Stream I/O** app on each PC. For a private kit, run `stream-io-first-run.exe` in the reviewed folder. The launcher checks the app and local codec against the embedded hashes and opens the home screen for this role. Stop if the role is wrong or verification fails. To change roles, close the app and open the correct installation. Changing roles does not replace an active pairing. Opening the app makes no connection.

If you see **Paired here** on both devices, you can [review the pairing](#stop-check-or-replace-a-pairing) or go straight to the [motion test](#run-one-motion-test). For a new pair, choose **Pair devices** on both.

1. **Gaming PC** — check the home network and choose **Show code** to invite one laptop for up to three minutes. If several networks appear, use **Next network** to find yours and confirm. Wait for the code to appear once the PC is listening and announcing.
2. **Laptop** — choose **Enter code**. Check the network, type all six digits from the PC, including any leading zero, and choose **Find PC**. Keep the code private.
3. **Both screens** — check the gaming PC address and port and the laptop address. Compare **all eight digits** of the **Safety number** side by side. These are separate from the six digits you typed. If any detail differs or a prompt is unexpected, cancel on both devices.
4. **Both owners** — choose **Approve pairing** on each device only after the checks match. Look for **Paired here** on both. This confirms only the local approval. Close the app to finish or continue to the optional [motion test](#run-one-motion-test).

In the native dialogs, Enter advances navigation and submits a valid six-digit code. Escape cancels. To invite a laptop, opt into Bluetooth, approve a pairing, revoke it or approve a test, select the named button explicitly. Use Tab and Space or the button’s Alt shortcut.

### Find the PC with Bluetooth instead

For this option, both devices need Bluetooth Low Energy (BLE) available. Select **Bluetooth** after **Pair devices** on both devices. Check the notice, then choose **Show code** on the gaming PC and **Enter code** on the laptop. Follow the same six-digit and approval steps above. Nearby receivers may see the PC’s private IPv4 address. The code stays on your screens. Both PCs still need a direct connection over the same private LAN. Stream I/O doesn’t change your radio settings or pair the devices in Windows. Bluetooth carries no pairing credentials or video.

### If the laptop can’t find the PC

**Find PC** looks for a single invitation for up to six seconds. Check that both PCs chose the same method and private subnet and only one gaming PC has a code open. If Bluetooth is unavailable, check that both PCs support Bluetooth LE, both radios are on and the PCs are close together. You can use LAN discovery on both for a [fresh attempt](#stop-check-or-replace-a-pairing).

### If the laptop finds the PC but can’t connect on TCP 49018

With either method, the laptop tries to connect once over the LAN for up to ten seconds. Check that the PC address the laptop found matches the gaming PC’s selected IPv4 address. Ask the network owner to check for guest Wi-Fi or device isolation and review the [pairing firewall rules](#network-and-storage). Leave the firewall on.

With permission, run this read-only PowerShell check on the **gaming PC** while the code is open and **before** choosing **Find PC**.

```powershell
Get-NetTCPConnection -LocalPort 49018 -State Listen
```

Look for the selected address under `LocalAddress`. If it’s missing, stop and recheck the network selection. Neither a local listener nor the countdown confirms the laptop can reach the PC. Never probe the port with `Test-NetConnection` or another client. A connection can use up the attempt.

### Network and storage

- Use two distinct private IPv4 addresses on the same approved Wi-Fi or Ethernet subnet. Check the route, network and clocks with both owners. Use a fixed local NTFS profile outside synced folders. Protect the program, dependencies and parent folders from replacement. Verify the build independently.
- With LAN discovery, **Show code** temporarily announces an invitation to the selected subnet (UDP 49017). Others on that network can see the invitation and source address. With either method the gaming PC waits on its selected address (TCP 49018). The announcement contains no code or device name. The laptop looks for invitations only when asked. Opening Stream I/O alone starts no listener.
- Stream I/O changes neither the firewall nor Windows trust. If necessary, have the network owner limit temporary inbound rules to the pairing program (`stream-io-setup-window.exe` in installed and private kits) on the Private profile, the two selected addresses, TCP 49018 on the gaming PC and, for LAN discovery only, UDP 49017 on the laptop. Remove them when pairing ends. Never forward a port or accept a broad firewall exception. Later tests need their own authorization for the program in use.

## Stop, check or replace a pairing

Cancel on both devices and decline any outstanding prompts. Wait for both attempts to stop. A code is good for one connection only. A mistyped code, timeout or someone connecting first can use up the attempt. Start fresh if the code expired, was rejected or was exposed. Nothing retries automatically.

**Interrupted after approval?** Reopen Stream I/O on each PC. One PC may have saved the pairing even if the other reported a failure. Use **Review pairing** to compare the saved fingerprints. Choose **Keep pairing** to keep an existing approval. If either side is missing, unexpected or uncertain, keep both offline, revoke any saved approval and start with a fresh code. Stop for local recovery if a profile is incomplete or unreadable. Never delete policy or lock files, copy a profile or approve leftover files to force a retry.

**Lost device, changed address or expired certificate?** Close all sessions and setup windows. On each available device choose **Review pairing** and confirm local revocation. An expired profile can still offer local revocation. Verify each local result. **Forget this PC** revokes only the laptop’s approval. Revoke a lost laptop on the gaming PC. See [local recovery](WINDOWS-LAB.md#revoke-recover-and-replace) for failed writes. Replacement requires fresh keys on both devices. Code pairing creates seven-day certificates. It cannot replace an active approval.

**Started setup in an earlier build?** If you already have a valid pairing, check **Paired here** on both. For an unfinished setup, close both old guides, revoke any one-sided approval and reopen the same new build on each PC. Pair with a fresh code. Stream I/O leaves old draft and exchange files alone. Keep them private. Stop for recovery if unapproved credentials or interrupted writes block setup.

## Run one motion test

This optional test sends generated motion only. Use a reviewed kit and keep the installed files together. The launcher checks `stream-io-setup-window.exe` and the local codec (`video-encode.exe` on the gaming PC or `video-decode.exe` on the laptop) against the hashes built into the kit. There are no hashes to type. Stop on any discrepancy.

1. After both approvals and the separate motion-test authorization, check **Adapter** on each device. It starts at 0. In the installed hardware app, open **Advanced** to change it.
2. In [the setup window](LIVE-TEST.md#optional-setup-window), choose the same preset on both sides. Review and choose **Start live test** on the gaming PC first, then on the laptop within 60 seconds. In the installed hardware app this approves just the current generated test. In the private kit also check the resolved preset, adapter and full codec SHA-256 in the native prompt, then choose **Send test once** or **View test once**. Look for moving bars and a changing counter. Compare both final results. A successful software receipt alone cannot establish visible motion.
3. For an approved comparison, repeat with **Balanced**, **Low Latency** and **High Quality**. These request the same generated 1080p60 workload at 8, 5 and 12 Mbps respectively. Each test starts new processes and rechecks the chosen adapter and codec. The generated test has no 1440p mode or automatic fallback. The hardware app offers 1440p only for separately approved [desktop sharing](SHARE.md). A missing saved preset leaves all explicit choices available.
4. On the laptop optionally save a choice on success. A failure preserves the prior good choice. **Saved** requires a valid record for this exact pair, and still needs approval. A retry or saved fallback requires another reviewed attempt. Use the one offered retry only after confirmed cleanup.
5. Use **Stop test** to cancel. Decline any pending consent prompt. Stop on the other device and verify that the viewer, children and listener have closed. Keep both sides stopped if cleanup is uncertain. Check the reported stage on timeout or failure. Never infer the remote result from the local one.

## Engineering checks

Build First Run with the [native Windows toolchain](WINDOWS-LAB.md#windows-builds) from this directory. This standalone build prompts for a role and supports pairing and review only. It uses `stream-io-first-run.exe` for the pairing rules. Without embedded hashes, it cannot launch the home screen or motion test. Use the [private kit recipe](../../docs/release/first-run-kit.md) or [hardware installer build](../../docs/release/windows-hardware.md) to include the verified setup window and codec hashes.

```powershell
cargo build --frozen --release --features live-test --bin stream-io-first-run --target x86_64-pc-windows-msvc
```

Use the locked toolchain for the code pairing and other library checks. The loopback fixture allows only synthetic peers on 127.0.0.1.

```sh
cargo fmt --check
cargo clippy --frozen --features live-test --all-targets -- -D warnings
cargo test --frozen --features live-test --lib
cargo test --frozen --lib --features live-test,loopback-fixture first_run::
```

Run the First Run fixture with the locked runner dependencies fetched.

```sh
cargo run --frozen --manifest-path tests/runner/Cargo.toml -- --first-run
```

The harness substitutes owner decisions and codec processes. It exercises code pairing, credential generation, the policy, pinned mutual TLS on loopback, all three presets and both supervisor reports. The setup launch check inspects the exact command without starting a GUI. Windows unit tests instantiate hidden dialogs to check button positions, safe defaults and masked code entry. These checks do not qualify visible behavior, physical LAN or Bluetooth service or hardware acceleration.

The [other loopback fixtures](WINDOWS-LAB.md#disposable-verification) generate disposable certificates with the locked Rust dependencies.

```sh
cargo run --frozen --manifest-path tests/runner/Cargo.toml -- --live-test
cargo run --frozen --manifest-path tests/runner/Cargo.toml
```

On a separately authorized Windows pair, check both roles with empty profiles, multiple adapters, LAN and Bluetooth invitations, unavailable radios, missed or ambiguous invitations, wrong code, timeout, cancellation, mismatch, interruption during approval, revocation and replacement. Verify keyboard use, listener scope, teardown, local status on restart and review of existing approvals. Check motion, preset handling, Stop, failures, one approved retry and cleanup under separate authorization. Record the revision, sanitized environment and coarse results only. Omit codes, check digits, addresses, fingerprints, certificates, keys, identifiers and session data.
