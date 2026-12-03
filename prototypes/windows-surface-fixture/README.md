# Isolated same-window geometry fixture

This hosted test compares two owned, adjacent child rectangles under one Win32 parent. One child is Wry 0.58.2 `build_as_child` with a literal local control card. The other is a stock native solid-fill child HWND. The fixture recomputes and measures both bounds on initial layout, resize, and restore. It also checks minimize and that all three owned handles are gone after close. The existing separate reference window remains the fallback.

The workflow copies only the fixture into an ephemeral checkout at Wry commit `77a538dbd176c31ea3f354ff0c80d1b698862106` and uses its checked-in Cargo lock. It does not change the laptop app or access its assets, capabilities, or user profile. The WebView is in-private with a disposable profile, local literal HTML, no bridge, and no permitted external navigation. The runner reports **NOT RUN** if its interactive desktop or WebView2 prerequisite is unavailable. Runtime mismatches and timeouts fail rather than becoming skips.

A passing run establishes hosted ownership, geometry, and cleanup, not focus/interaction, pixel visibility, actual scanout, video, GPU path, platform egress, or a production renderer choice. No screenshots, pixel capture, real input injection or user device access.
