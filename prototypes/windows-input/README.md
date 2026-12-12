# Synthetic control window

This standalone Rust fixture exercises local approval and release behavior
for [#204](https://github.com/lhajoosten/stream-io/issues/204). The target
is one number and two simulated buttons inside the dialog. Stream I/O's
transport stays view-only. The fixture has no network connection, input
capture, injection, global shortcuts, event log or persistent state.

## Headless checks

From `prototypes/windows-input` with Rust 1.100.1, use these commands.

```sh
cargo fmt --check
cargo build --locked
cargo clippy --locked --offline --all-targets -- -D warnings
cargo test --locked --offline --bin stream-io-input-fixture
```

On Windows the build fetches the locked Microsoft `windows` 0.62.2 bindings
(MIT or Apache-2.0) for Win32 dialogs and the process module. CI links the
executable and runs only headless tests on `windows-2022`. The test step
logs the Windows version, Rust target, compiler and Cargo versions alongside
the command and individual test results. With the dependency cache and the
Rust MSVC target installed, cross-check from Linux with
`cargo check --locked --offline --all-targets --target x86_64-pc-windows-msvc`.

Tests exercise unpaired and unauthenticated sessions, approval with and
without window focus, simultaneous holds, movement bounds, stale grants,
out-of-order events, counter exhaustion and cleanup. Each simulated event
must match the current session, grant and exact next sequence starting at 1.
The dialog creates events synchronously. There is no queue. Dropping the
grant clears all held buttons. Position persists until the window closes.

### Windows-only coverage

One test checks the dialog template and unique access keys. Another creates
the actual User32 dialog and controls with the same template and callback.
The test reads back the status control, checks rejection of a hidden
window's button command, and verifies release on simulated cancellation,
focus loss, minimization and close. Model actions and notifications are
direct Rust calls. The test ends the modal dialog during
[`WM_INITDIALOG`](https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-enddialog)
before it can appear or receive focus, then checks destruction. There is no
interactive loop or launch of the owner executable.

## Owner-operated exercise on Windows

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

Pairing, authentication and revocation are in-memory assumptions. Local
button notifications and counters provide no security boundary. A visible
run checks only the fixture. Actual Windows interaction, authenticated remote
control, input latency and the physical [#82](https://github.com/lhajoosten/stream-io/issues/82)
gate remain unverified without separate owner evidence.
