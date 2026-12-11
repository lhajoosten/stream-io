# Combined hosted Wry and native clip fixture

This fixture is not the laptop app. It places the existing local literal,
non-interactive Wry card beside an owned Win32 child that paints four
real decoded software H.264 frames. It does not expose a WebView bridge,
media paths, renderer commands, user input, or access to the private Tauri app.
The Windows job uses the existing pinned Wry source/Cargo lock, MSVC 14.44,
SDK 10.0.26100.0, and a confined temporary child; no packages or artifacts
are distributed.

The existing private ABI stages the fixed luma planes and observed 100 ns
timestamps on a worker MTA. Both transforms and that thread finish before
visible work begins; the STA only receives immutable verified pixels in memory.
Tests reject invalid ABI arguments, reordered timestamps, and invalid paint
progression before creating the window. After card load and initial measured
bounds, the pane acknowledges paint 0. Both children are resized and
remeasured before paint 333333. The ledger stays at two on minimize and
while both child bounds are deliberately perturbed and reapplied after
restore. Only then may 666666 and 1000000 advance the ledger to four.
Repeated paint messages do not advance it.

With the offline card still owned and visible, the fixture explicitly drops
the first playback ledger and destroys the child HWND. It creates a new
child and ledger, remeasures both panes, and independently acknowledges four
fresh native blits. The bounded immutable clip source is retained natively
between fixture sessions; the private process-once decoder ABI is not
re-entered. The restart consumes that source and teardown releases it.
Restart does not claim a new decode or expose a WebView control.
The restart also drives the laptop shell’s shared preview policy using
synthetic clock values and acknowledges permits only after real GDI paints.
This is deterministic policy-to-painter coverage, not measured playback.

The job checks an interactive input desktop and existing Evergreen runtime
without altering either. Only a fixed prefix journal and bounded receipt
may be read after the owned Job has stopped; no media or pixel data are
serialized. Natural exit, both child HWNDs and parent released, empty Job,
and removed disposable profile are required. Missing runner prerequisites
are labeled NOT RUN, not a successful combined check. A timeout is a
failure with bounded phase evidence when the Job drains, without retries.

The runner allows one launch with a 60-second watchdog through child exit.
It reports total child time and checks the receipt after Job drain. Only the
measured Wry `build_as_child` duration can extend the original 20-second
budget. The two-second window predicate deadlines still apply.

This tests native software GDI submission alongside the offline fixture
card, not physical scanout, measured cadence, actual application UI,
user-driven start/stop/restart, native GPU paths, LAN, or completion of #79.
The separate headless, native-only and geometry fixtures retain their own
contracts.
