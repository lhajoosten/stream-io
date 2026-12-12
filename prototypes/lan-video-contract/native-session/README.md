# Native no-media host

To [pair two PCs](FIRST-RUN.md), open `stream-io-first-run.exe` on the gaming PC and choose **Gaming PC → Show code**. On the laptop, choose **Laptop → Enter code**. Enter the six digits, then compare both screens and approve on each device. You can also choose **Bluetooth** on both devices to find the PC. A private LAN is still required. Pairing needs no OpenSSL installation, hash entry or file transfer. It starts no stream.

Open `stream-io-host.exe` without arguments on the gaming PC to see the status window. **Idle** opens no listener. Screen sharing, audio and input stay off throughout this test. The [Windows lab guide](WINDOWS-LAB.md) covers builds and existing local approvals. The [synthetic setup test](SETUP-TEST.md) is a separate executable.

**Wait for laptop** allows one attempt with the existing approved laptop. The 60-second limit starts when you choose Wait. The host checks the profile again, binds only the approved address and closes the listener after the first socket. **Authenticating** includes the pinned mutual TLS 1.3 handshake, the opening record and current policy checks. **Connected** requires a successful acknowledgment. The window shows the latest state, so fast transitions can pass between updates.

- For a normal end, choose **Disconnect** on the laptop. Its two-minute session limit also starts the normal close exchange.
- For an immediate local stop, choose **Stop** on the PC. Escape, Alt+S and closing the active window also request Stop. Keep the window open through **Stopping**. Once connected, the host attempts to send a session-bound Stop over mutual TLS. A laptop that receives and verifies it reports **The gaming PC ended the test**. If the notice is lost, the laptop can report **Connection lost**. A normal close already completed can still show **Disconnected**.
- After cleanup, choose **Close** or **Wait again**. Each wait checks the current approval and starts a fresh, bounded connection test. Nothing retries automatically. If cleanup is unconfirmed, close the window and check the host. Stop preserves local pairing. Use the separate [revocation procedure](WINDOWS-LAB.md#revoke-recover-and-replace) to remove a pairing.

The [gaming PC controls](../../../docs/operations/native-pairing-guide.md#check-the-gaming-pc) let you name the laptop in this window and optionally confirm a display for one test. Each attempt clears the display choice when it ends. The name stays local and clears if the pairing changes or cannot be verified.

A missing, invalid, revoked or busy policy prevents listening. A port may also be busy briefly after an interruption. Check local pairing, access and port availability before trying again. Never remove the lock or policy files to recover access. The explicit console invocation with profile directory and 1–300 second window keeps its existing behavior.

## Disposable software checks

Follow [disposable verification](WINDOWS-LAB.md#disposable-verification). The Python runner tests the same host controller using fresh identities on 127.0.0.1. It covers immediate cancellation, waiting, a stalled handshake, partial opening record, stalled final close, an unapproved certificate, active Stop, normal disconnect, timeout, lock contention, revocation and reopening. The standard Windows `cargo test --frozen` also creates a hidden User32 dialog and checks control labels and the Stop command with simulated phases. Neither check establishes visible desktop behavior.

## Live synthetic motion

The opt-in [live synthetic trial](LIVE-TEST.md) runs separate, hash-checked encoder and viewer processes after authorization. It needs no clip and leaves the no-media listener and pinned replay modes unchanged.

## Separate owner-operated Windows verification

Require [machine authorization and preflight](../../../docs/operations/physical-test-handoff.md), the reviewed [Windows builds](WINDOWS-LAB.md#windows-builds), approved pair and temporary firewall scope. Use only a designated test pair. Do not enable capture or input.

1. Launch the host with no arguments. Verify the idle explanation, default **Close**, all three capabilities off and no new listener on the approved port. Press Enter. Reopen, Tab to **Wait for laptop** and press Space. Verify **Waiting**, then press Escape. Verify cleanup, a stopped result and no listener.
2. Repeat using mouse controls. Leave one wait unattended for 60 seconds. Verify expiry and no automatic restart. Reopen and check **Idle**. Check control text, keyboard focus and readability at the owner's normal display scale.
3. Start another wait and use **Connect to paired gaming PC** on the laptop. Check both connected indications. Use **Stop** on the PC. Confirm the window remains responsive until cleanup completes, the result says stopped and the laptop reports **The gaming PC ended the test** with Retry disabled. Record an unconfirmed interruption separately. Repeat with Alt+F4 during the connection.
4. In the same window, check that the previous display choice has cleared. Choose **Wait again**, connect and use **Disconnect** on the laptop. Require **Disconnected** on both sides. Repeat with the automatic two-minute end. Close both apps, verify listener cleanup and remove temporary rules as agreed.
5. Record the reviewed revision, Windows builds, display scale, signing status, coarse state transitions and cleanup outcomes only. Omit account and device identifiers, addresses, fingerprints, certificates, session data and application traffic. Record unobserved short transitions as such.
