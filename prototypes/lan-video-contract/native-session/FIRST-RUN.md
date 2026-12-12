# Pair two Windows devices and test generated motion

Start with the **laptop**. Open `stream-io-first-run.exe` from the reviewed local build on each machine. No developer shell is needed to use it. The separate offline demo can run without credentials.

First run prepares one local approval per device. It cannot grant desktop sharing, audio or remote input. Pairing never opens a listener. The motion test requires a **separate, one-time approval on both devices**.

## Before opening First run

- Follow the [owner-operated handoff](../../../docs/operations/physical-test-handoff.md). Obtain approval for the devices and actions, verify the private route first, and agree on the two private IPv4 addresses and an unused PC port. Only the motion test needs a temporary, narrowly scoped firewall rule. This guide makes no firewall, network or system trust changes.
- Use an unsynchronized local NTFS profile and the same reviewed application revision on both devices. Keep executable folders, dependencies and their parent directories protected from replacement. Verify First run itself independently.
- For new keys, have a reviewed native OpenSSL 3 installation and its executable SHA-256. The guide checks `C:\Program Files\OpenSSL\bin\openssl.exe` first, then `C:\Program Files\OpenSSL-Win64\bin\openssl.exe`. It shows the selected path. If both exist, only the first is used. It neither downloads software nor searches the command path.
- For motion, place `stream-io-setup-window.exe` beside First run, along with `video-encode.exe` on the gaming PC or `video-decode.exe` on the laptop. Obtain the approved adapter index and each executable’s **64 hexadecimal SHA-256 digits** from independent records. Do not approve a file based on a hash supplied by that file or its enclosing folder. A pin covers only that executable.

## Create and compare

1. On the laptop, choose **Laptop → Create or resume**. Enter the PC’s IPv4 address and port together, such as `192.168.10.1:34951`, then the laptop’s IPv4 address. Use the actual approved values. Check the OpenSSL location, enter its independent hash and choose **Create keys**. Leave the public request fingerprint visible.
2. On the PC, choose **Gaming PC → Create or resume**. Leave the address form open. On each device, paste `%LOCALAPPDATA%\StreamIO\Exchange` into File Explorer’s address bar. Copy **only `laptop.csr`** from the laptop’s Exchange folder to the PC’s Exchange folder through the owner’s private channel. Copy files into the folder so they inherit its permissions. Never copy a folder, a private key or the contents of `Pair`.
3. On the PC enter the same endpoints and the approved hash of its own OpenSSL installation. Before signing, compare **all eight SHA-256 groups** for the public request against the laptop’s screen in person or over a separately authenticated channel. Decline any difference.
4. Copy only `pair-root.der`, `gaming-pc.der` and `laptop.der` from the PC’s Exchange folder back to the laptop’s Exchange folder. Continue to certificate review on **both** devices. Compare the PC address and port, the laptop address, and every fingerprint group for **both leaves and the private CA**. Choose **No** on any mismatch. Approve on each device only after both displays agree.
5. **Paired here** means the local credentials and approval passed verification. Remote approval and availability are unchecked. **Review pairing** shows the saved fingerprints again, including when one side has already approved. **Home** closes the guide without connecting.

If a complete dedicated profile was already prepared under `%LOCALAPPDATA%\StreamIO\Pair` using [the Windows lab procedure](WINDOWS-LAB.md), choose **Use local profile** for its role. This route uses the existing local review and requires no key generation. Never transfer profiles between machines.

## Run one motion test

1. After both approvals and the separate motion-test authorization, choose **Motion test** on each device. Enter the approved local adapter index and independent setup-window and codec hashes. Verify the files and explicitly open the controls. This alone starts no connection.
2. In [the setup window](LIVE-TEST.md#optional-setup-window), choose the same preset on both sides. Review and approve the PC first. Start and approve on the laptop within 60 seconds. Look for moving bars and a changing counter. Compare both final results. A successful software receipt alone cannot establish visible motion.
3. For an approved comparison, repeat with **Balanced**, **Low Latency** and **High Quality**. These request the same generated 1080p60 workload at 8, 5 and 12 Mbps respectively. Each test starts new processes and rechecks the chosen adapter and codec. No 1440p mode or automatic fallback is offered. A missing saved preset leaves all explicit choices available.
4. On the laptop optionally save a choice on success. A failure preserves the prior good choice. **Saved** requires a valid record for this exact pair, and still needs approval. A retry or saved fallback requires another reviewed attempt. Use the one offered retry only after confirmed cleanup.
5. Use **Stop test** to cancel. Decline any pending consent prompt. Stop on the other device and verify that the viewer, children and listener have closed. Keep both sides stopped if cleanup is uncertain. Check the reported stage on timeout or failure. Never infer the remote result from the local one.

## Resume, revoke or replace

Before approval, cancellation can leave a private draft and public exchange files. Reopen **Create or resume** on that device. Resume only if the addresses match. The guide checks draft integrity and prior policy, then validates certificate roles, IPs, time, local key and peer identity again before approval. A stale public response, interrupted draft or changed peer cannot grant access. If the draft cannot be used, agree on fresh keys on both sides and repeat the exchange.

A changed address, expired certificate or lost device requires a new review. Close all setup windows before changing a pairing. The setup controls read the current local approval again at Start. To replace credentials, revoke the existing approvals first. Use **Review pairing** or the [local revocation procedure](WINDOWS-LAB.md#revoke-recover-and-replace). **Forget this PC** revokes only the laptop’s approval. The PC must independently revoke a lost laptop. Reopen First run after revocation and create new keys on each side. Reusing the prior peer key is blocked. Never remove lock or policy files to bypass a failed write.

The guide creates new private directories with an owner-only access list and never repairs existing permissions. It generates per-device P-256 keys locally using ring. The gaming PC issues two seven-day role-specific leaves with a fresh private CA using the pinned OpenSSL 3 executable. The issuer workspace is removed after normal completion or failure. An abrupt process or power interruption can leave private scratch files. Keep them private and stop for local recovery if a profile is incomplete. Only public exchange files belong in `Exchange`. No Windows roots are installed.

## Engineering checks

Build First run with the [native Windows toolchain](WINDOWS-LAB.md#windows-builds) from this directory. Use the [setup window and codec builds](LIVE-TEST.md#optional-setup-window) from the same revision. The companion private kit recipe in `docs/release/first-run-kit.md` stages the role-specific files when included in that revision.

```powershell
cargo build --frozen --release --features live-test --bin stream-io-first-run --target x86_64-pc-windows-msvc
```

With the locked toolchain, Python 3 and native OpenSSL 3 at a supported Windows path or `/usr/bin/openssl` on Linux, run the disposable checks. Use `python3` on Linux.

```sh
cargo fmt --check
cargo clippy --frozen --features live-test --all-targets -- -D warnings
cargo test --frozen --features live-test --lib
cargo test --frozen --lib --features live-test first_run::tests -- --ignored
python -B tests/run_owned_pair.py --first-run
python -B tests/run_owned_pair.py --live-test
python -B tests/run_owned_pair.py
```

The first-run harness substitutes owner decisions, manual copies and codec processes. It exercises real credential generation, the policy, pinned mutual TLS on loopback, all three presets and both supervisor reports. The setup launch check inspects the exact command without starting a GUI. Windows unit tests also instantiate a hidden native form. These checks do not qualify visible behavior, physical LAN service or hardware acceleration.

On an independently authorized pair, record the exact revision and sanitized Windows environment. Repeat with empty profiles, cancellation on either side, changed endpoints, expiry, replacement, Forget and missing preferences. Verify keyboard usability, both displayed fingerprints, no listener before explicit Start, visible motion, both results, timeout, Stop, stage failures, a single approved retry and teardown. Keep addresses, fingerprints, certificates, keys, identifiers and session data out of reports.
