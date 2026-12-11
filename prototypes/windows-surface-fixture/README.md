# Isolated same-window geometry fixture

This hosted test compares two owned, adjacent child rectangles under one Win32 parent. One child is Wry 0.58.2 `build_as_child` with a literal local control card. The other is a stock native solid-fill child HWND. The fixture recomputes and measures both bounds on initial layout, resize, and restore. It also checks minimize and that all three owned handles are gone after close. The existing separate reference window remains the fallback.

The workflow copies only the fixture into an ephemeral checkout at Wry commit `77a538dbd176c31ea3f354ff0c80d1b698862106` and uses its checked-in Cargo lock. It does not change the laptop app or access its assets, capabilities, or user profile. The WebView is in-private with a disposable profile, local literal HTML, no bridge, and no permitted external navigation. The runner reuses the hosted startup smoke's desktop gate and kill-on-close Job. It accepts a bounded receipt only after the child and owned browser processes exit naturally and removes only its disposable profile. It reports **NOT RUN** when the active desktop or Evergreen runtime is unavailable or existing browser overrides make the run ambiguous. Runtime mismatches and timeouts fail rather than becoming skips.

The runner allows one launch with a 60-second watchdog through child exit. It reports total child time and checks the receipt after Job drain. Only the measured Wry `build_as_child` duration can extend the original 20-second budget. The two-second window predicate deadlines still apply.

A passing run establishes hosted ownership, geometry, and cleanup, not focus/interaction, pixel visibility, actual scanout, video, GPU path, platform egress, or a production renderer choice. No screenshots, pixel capture, real input injection or user device access.

Failed launches may report the last completed fixed child phase and the next expected phase, not a diagnosis of the cause. The runner reads the bounded journal in its own scratch directory only after all owned Job processes stop. If it cannot prove the Job drained, it withholds the journal. Diagnostic output never turns a timeout or mismatch into a skip or pass.
