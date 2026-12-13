# Synthetic control window

The target is one number and two simulated buttons inside a Windows dialog.
The [#204](https://github.com/lhajoosten/stream-io/issues/204) local simulation
uses no network. A separate [paired trial](#paired-trial) for
[#82](https://github.com/lhajoosten/stream-io/issues/82) uses the existing
native session library. Both modes start with control off. The paired
laptop accepts a few ordinary key and mouse messages only in its focused
test pad. There is no global hook, input injection, clipboard, key log or
game target. Ordinary connections, video and setup stay view-only.

## Headless checks

From `prototypes/windows-input` with Rust 1.100.1, use these commands.

```sh
cargo fmt --check
cargo build --locked
cargo clippy --locked --offline --all-targets -- -D warnings
cargo test --locked --offline --bin stream-io-input-fixture
```

On Windows the build fetches the locked Microsoft `windows` 0.62.2 bindings
(MIT or Apache-2.0) for Win32 dialogs, the process module and the test
pad's child control, focus and mouse-leave handling. On Windows MSVC,
`build.rs` embeds the Common Controls v6 dependency in the executable
and test harness. The loader needs that dependency to resolve the named
subclass functions before either program starts. The local native-session
dependency reuses the repository's pinned rustls, webpki and ring stack
for mutual TLS. CI links the executable and runs only headless tests on
`windows-2022`. The test step
logs the Windows version, Rust target, compiler and Cargo versions alongside
the command and individual test results. With the dependency cache and the
Rust MSVC target installed, a Linux host can lint the Rust portion
without linking ring's native code. This does not produce a runnable binary.

```sh
cargo clippy --frozen --all-targets --target x86_64-pc-windows-msvc \
  --config 'target.x86_64-pc-windows-msvc.ring_core_0_17_14_.rustc-link-lib=[]' -- -D warnings
```

Local simulation tests exercise unpaired and unauthenticated sessions, approval with and
without window focus, simultaneous holds, movement bounds, stale grants,
out-of-order events, counter exhaustion and cleanup. Each simulated event
must match the current session, grant and exact next sequence starting at 1.
The dialog creates events synchronously. There is no queue. Dropping the
grant clears all held buttons. Position persists until the window closes.

### Windows-only coverage

One test checks the dialog template and unique access keys. Another creates
the actual User32 dialog and controls with the same template and callback.
The test reads back the status control, checks rejection of a hidden
window's button command and verifies release on simulated cancellation,
focus loss, menus, minimization and close. A hidden laptop probe checks the
pad's disabled state, callback ownership and rejection of an inactive click.
Key mapping checks cover repeat suppression, modifiers and local navigation.
Model actions and notifications are direct Rust calls. The test ends the
modal dialog during
[`WM_INITDIALOG`](https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-enddialog)
before it can appear or receive focus, then checks destruction. There is no
interactive loop or launch of the owner executable.

## Owner-operated local simulation on Windows

**Manual verification remains open.** The hidden test cannot verify visible
rendering, actual foreground changes, keyboard navigation or pointer clicks.
For the desktop review, record the candidate SHA, Windows version, display
scaling and pass or fail for each step without collecting user input or
identifying data.

After building on an approved Windows desktop, run
`cargo run --locked --offline -- --synthetic-window`. Use the labeled
buttons or Tab and Space. Escape operates Stop inside this dialog. The
executable refuses to open the dialog when the `CI` variable is set.

1. Check for **Control OFF**, no session, position 0 and no held buttons.
   **Move right** and **Approve locally** should have no effect on the target.
2. Select **Pair new session**. This creates a fresh simulated paired and
   authenticated session. Check that control stays off. Select **Approve
   locally** and verify **Control ON** with a new grant and event 0.
3. Select **Move right**, **Press A** and **Press B**. Check position 1,
   both buttons held and event 3. **Release A** should leave B held.
4. Select **Stop**. Check control is off and both buttons are released.
   Confirm that moving has no effect until you approve again.
5. Approve and hold both buttons again before each of these trials. Switch
   windows and return, minimize and restore, use Escape, replace the session
   with **Pair new session**, disconnect, then revoke. Each trial should
   leave control off and no buttons held. Disconnect and revoke also clear
   the session, requiring pairing before a new approval.
6. Close the window and relaunch. Check that the initial state is restored.

In this mode, pairing, authentication and revocation are in-memory assumptions. Local
button notifications and counters provide no security boundary. A visible
run checks only the fixture. Actual Windows interaction, authenticated remote
control, input latency and the physical [#82](https://github.com/lhajoosten/stream-io/issues/82)
gate remain unverified without separate owner evidence.

## Paired trial

### Disposable checks

Use the [disposable runner prerequisites](../../crates/session/WINDOWS-LAB.md#disposable-verification).
Run from `crates/session` with dependencies cached.
Run these commands sequentially because Cargo feature variants can replace
the host executable in a shared target directory.

```sh
cargo test --frozen --features loopback-fixture --lib
cargo run --frozen --manifest-path tests/runner/Cargo.toml -- --control
cargo run --frozen --manifest-path tests/runner/Cargo.toml
```

The Rust runner generates temporary identities for 127.0.0.1 only and
removes them on exit. The control runner exercises real TLS, host and laptop
workers and synthetic targets without a window. Cases include delayed
approval, loss of pad focus or a pointer hold, replay, incomplete responses,
revocation during a round, disconnect, reconnect, wrong pins and rejection
in both directions between the ordinary and trial protocols. The other
runner checks existing session behavior.

### Manual check on a separately approved Windows pair

Use dedicated, already enrolled [native test profiles](../../crates/session/README.md)
and an approved private LAN. Close other test listeners first. From
`prototypes/windows-input`, after the locked build, launch the matching role
on each machine. The executable refuses interactive runs when CI is set.

```powershell
# On the host
cargo run --frozen -- --trial-host PATH_TO_HOST_TEST_PROFILE
# On the laptop
cargo run --frozen -- --trial-laptop PATH_TO_LAPTOP_TEST_PROFILE
```

1. Both windows should show **Control OFF**. On the host choose **Listen**.
   Within 30 seconds choose **Connect** on the laptop. Both windows must
   remain in the foreground on their respective desktops. Check that the host
   reports a verified laptop, with control still off. The laptop test pad
   should be disabled. Click it and verify zero events after approval.
2. On the host, only if expecting that connection, select **Approve locally**.
   Verify **Control ON** on both machines and zero events. On the laptop
   click the test pad once or Tab to it. Verify **Test pad active** and
   still zero events. Press Right once, hold Space and hold the left mouse
   button over the pad. Expect position 1, event 3 and both buttons held
   on the host. Release Space. Only B should remain held.
3. Select **Stop** or press Escape inside the host dialog. Check immediately
   for **Control OFF** and no held buttons. Further commands and approval
   must have no effect. Close and reopen both dialogs for a fresh attempt.
4. Repeat with both buttons held. In separate trials Tab away from the pad,
   drag outside it, click Stop, switch away from either window, minimize
   it, close the laptop dialog or interrupt the test connection. Confirm
   release on the host and no automatic restart. Verify that local
   navigation never increments the host event count. Stop withdraws this
   grant only. Enrollment changes use the separate native pair tools. The
   disposable tests cover permanent revocation.

Record revision, Windows versions, scaling and pass/fail per step without
recording identities or input. Visible Windows verification, real device
control and latency remain open.

### Safety and bounds

The trial requires a fresh pinned TLS 1.3 session and the isolated `CTL1`
opening. A single worker owns one connection for up to 120 seconds. Approval
belongs only to that connection. Each request includes the session, exact
next round, authorization bit and fresh random challenge. The response echoes
the request and adds one of six fixture actions or idle. No action may answer
a pre-approval challenge. Both peers recheck enrollment on every round.
The host holds its policy lock across the target update and serializes
local stop and application under a short state lock, with no I/O under it.

Host approval enables the pad. The laptop also requires fresh focus in
that child of its visible foreground dialog. Left and Right move one step
per press. Space and the left mouse button hold A and B respectively.
Modified presses and keyboard repeats are ignored. Releases match only
holds from this grant. Only the six fixed actions cross the wire. Text,
key codes, pointer coordinates and local UI commands stay out of the
protocol. Moving focus to local controls, losing the foreground or leaving
the pad during a mouse hold ends the grant and clears the queue.

The laptop queues at most 16 actions and terminates on overflow or if
the next action has waited 750 ms. The host waits 40 ms between rounds.
An invalid reply, a missing or incomplete response (750 ms round budget),
policy failure or loss ends the grant and clears both holds.
The UI refreshes every 50 ms. A stale UI (two-second
budget) also ends the trial. These are software limits, without real-time
guarantees. Local host stop clears the target's holds synchronously. Both
ends use cancellable nonblocking I/O during control rounds, requesting
up to 10 ms of sleep between retries. A laptop stop may leave an action
already in flight until the host detects disconnect. Shutdown joins the
worker after the dialog closes. Laptop startup may still be completing a
bounded network operation at that point.
