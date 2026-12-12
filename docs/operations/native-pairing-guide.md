# Pair one laptop and check the connection

Use the [physical test handoff](physical-test-handoff.md) before touching either Windows device. Use a private LAN and the same reviewed build on both machines. For practice without profiles, open the separate offline demo.

- **New pair with First Run** — [show a six-digit code on the gaming PC](../../prototypes/lan-video-contract/native-session/FIRST-RUN.md), enter it on the laptop, compare both screens and approve on each. LAN discovery is the default. To use Bluetooth discovery, select **Bluetooth** on both. Both choices require a private LAN. Once both show **Paired here**, go to [Check the gaming PC](#check-the-gaming-pc) for a separately approved connection test. There’s no need to make another profile.
- **Existing local profiles** — the steps below recheck saved approvals as described in the [Windows lab](../../prototypes/lan-video-contract/native-session/WINDOWS-LAB.md). Keep the keys on their respective devices. The standalone Pair utility and native laptop pairing controls let you review or revoke local approvals. For a missing or revoked pair they direct you to First Run.

## Confirm on both devices

1. On the gaming PC, open **Stream I/O Pair**. On the laptop, use **Alt+N** in the native client and open the pairing controls.
2. Review the saved status on each device. For a new pair, close the local controls and use First Run on both machines. Never approve leftover credentials from an incomplete attempt.
3. Reopen the same controls to resume. On an already approved laptop, use **Refresh local pairing** to read the saved decision and **Resume · Test setup** to check local credentials. On an approved PC, **Stream I/O Pair** rechecks local approval and credentials. At **Review revocation?**, **Cancel** returns home by default, **No** keeps approval and resumes setup and **Yes** opens a separate revocation confirmation. You can also use **Recheck** in **Stream I/O Host**. A saved decision says nothing about reachability or the other device’s decision. If approval is incomplete, a credential expired or an address changed, stop and follow [recovery and replacement](../../prototypes/lan-video-contract/native-session/WINDOWS-LAB.md#revoke-recover-and-replace). Keep the policy and lock files.
4. When offered, choose **Yes** to see **Test setup** or **No** to return home. The PC pairing utility closes after the choice. Neither choice opens a connection. Setup checks local credentials and approval before and after the prompts. The separate [synthetic video trial](../../prototypes/lan-video-contract/native-session/SETUP-TEST.md) requires its own trusted files and owner approval.

## Check the gaming PC

**Stream I/O Host** opens idle. Screen sharing, audio and remote input stay off. There is no live thumbnail.

- **Laptop name** starts as **Laptop** for a saved approval. You can enter a nickname for this window only. Use 1–24 characters with at least one letter or number. A–Z, a–z, digits, hyphens and internal spaces are allowed. The name stays on this PC and cannot grant access. It clears when pairing changes, verification fails or the window closes.
- The display check is optional. Choose a monitor from **Display on this PC**, then **Approve display**. This confirms your choice for one connection test only. It grants no capture permission. Unavailable, ambiguous or cloned outputs can be absent.
- Changing the selection, changing display topology or removing the monitor clears confirmation. The host checks Windows display notifications and polls the monitor list every two seconds. **Recheck** also checks local pairing and credentials. If these cannot be verified, repeat the check before approving a display.
- Choose **Wait for laptop**. Name and display controls lock while the connection worker runs. An observed display change clears the choice without switching monitors. The connection carries no picture and can continue.
- After cleanup, review the pairing and choose a display again if desired. **Wait again** starts a fresh 60-second wait. If pairing or displays change before you click, review the updated choices first. If cleanup is unconfirmed, close the window and check the host.

## Connect or stop

On the laptop, choose **Connect to paired gaming PC** within 60 seconds. A failed attempt can offer one manual retry after a new host wait. No action retries automatically. Use **Cancel connection** while connecting or **Disconnect** when connected. The test ends within two minutes.

On the PC, **Stop**, **Alt+S**, **Esc** or closing the active window interrupts the test. Wait for cleanup to finish. If the laptop verifies the Stop message for this connection, it reports **The gaming PC ended the test** and disables Retry. Ask the owner to start a new wait before connecting again. If the message never arrives, **Connection lost** means the cause is unknown. Stopping clears display approval and preserves pairing.

## Recognize the saved PC

On the laptop, open **Native session** with **Alt+N**. **Rename this PC** changes only the laptop’s local name. **Last saved playback request** shows the preset and requested resolution, frame rate and bitrate from the last successful [synthetic trial](../../prototypes/lan-video-contract/native-session/LIVE-TEST.md) that you explicitly chose to save for this pairing. These are historical settings. They say nothing about current availability, measured performance or permissions. This connection test sends no media.

Use **Refresh local pairing** after saving in a separate process. A missing, damaged or stale preference shows no available request. The laptop reads only the committed record for the saved approval. **Test setup** checks current credentials separately. Opening the menu, refreshing or resuming never starts playback or contacts the PC.

To remove the pairing, disconnect first and confirm **Forget this PC**. This revokes local trust and removes the name and any saved playback preference. It does not revoke the PC’s own approval or restore older keys. Recovery requires a fresh peer key and certificate.

## Reproduce the local checks

From `prototypes/lan-video-contract/native-session` use the [disposable runner prerequisites](../../prototypes/lan-video-contract/native-session/WINDOWS-LAB.md#disposable-verification). The following Linux commands exercise simulated monitor lists and disposable profiles. The final runner binds only loopback.

```sh
cargo test --frozen
mkdir -p ./target
rustc --edition 2024 --test src/bin/stream-io-host/window/displays.rs -o ./target/display-tests
./target/display-tests
python3 -E -B - <<'PY'
import os, subprocess, sys, tempfile
from pathlib import Path
sys.path.insert(0, "tests")
import run_owned_pair
os.umask(0o077)
with tempfile.TemporaryDirectory() as root:
    run_owned_pair.prepare(Path(root))
    os.environ["STREAM_IO_FIXTURE_ROOT"] = root
    subprocess.run(["cargo", "test", "--frozen", "--features", "loopback-fixture",
                    "--lib", "setup_handoff", "--", "--ignored"], check=True)
PY
python3 -E -B tests/run_owned_pair.py
```

The handoff test exercises both roles, cancellation, resuming, changed endpoints, expired credentials and revocation without starting a session. The disposable pairing runner checks playback history on reload, invalid records, interrupted writes, cancelled and confirmed removal and replacement. Run `python3 -E -B tests/run_owned_pair.py --live-test` separately to compare all three saved requests against completed loopback trials with stand-in codec processes. The monitor tests cover identity replacement, removal, reordering and stale selection. Windows `cargo test --frozen` additionally exercises hidden dialog controls with simulated phases. None of these checks verifies visible Windows behavior.

On an approved Windows pair, check keyboard focus, default **No** on confirmations, default **Cancel** on the PC resume prompt, both cancellation paths, relaunch, mismatch, deliberate connection, repeated Stop, removal of a selected monitor and restarting after Forget. Record only coarse outcomes, OS and build versions and display scaling. Keep addresses, fingerprints, device identifiers, names, credentials and session data out of evidence.
