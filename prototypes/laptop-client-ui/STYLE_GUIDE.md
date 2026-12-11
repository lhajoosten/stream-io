# Laptop client UI style guide

This is the visual and interaction contract for the Stream I/O laptop controls. **Implemented** describes the current offline prototype. **Conventions for new UI** are review rules for future work, not features already shipped. The [React entry point](src/main.tsx) defines behavior and semantics; [the CSS](src/style.css) is the source of truth for visual values. Change the guide and the source together when an implemented convention changes.

## Implemented: stack and structure

React 19 and TypeScript render into one local root under `StrictMode`; Vite builds the client. The app uses one CSS file, inline SVG artwork/icons, and system typography. There is no UI kit, utility framework, icon dependency, downloaded font, or CSS custom-property token layer. Tauri bundles the same controls on Windows. The UI currently renders a **local illustration**, not decoded video. Native video, audio, input, and pairing are separate concerns. See the [control/presentation decision](../../docs/adr/0002-separate-laptop-controls-and-native-video.md).

| Element | Implementation and role |
| --- | --- |
| App shell | `App` renders one `main.shell`, a header with the brand home link and the text-and-dot **Offline demo** pill, then an intro labeled by the page’s `h1`. |
| Host panel | A labeled `section.hosts` contains the heading, derived host count, device buttons, and an explanation. Each button has a stable host key, a device name, an accessible name, and `aria-pressed` for selection. The example offline host can be selected; it disables the connection action. The three fictional host buttons use native `disabled` during pending, preview and error states. |
| Icons and scene | `DisplayIcon` is a decorative 24-unit SVG rendered at 20 × 20 px in the host or standby tile. `PreviewArtwork` is a decorative SVG cropped into the viewport; it is not a stream and uses its own illustration colors. Both are `aria-hidden`. |
| Preview viewport | `section.viewer` takes its accessible name from the preview heading. Standby uses a patterned background plus visible heading and hint; the active scene uses a visually hidden heading. Text tags identify **CLIENT PREVIEW** plus **STANDBY**, **DEMO CONNECTION**, **DEMO ERROR** or **SYNTHETIC SCENE**. |
| Control footer | A `footer` contains a live status (`role="status"`) and device/context line. The primary **Connect to demo** action becomes **Cancel** while pending and **Disconnect** during a preview. **Connection actions** discloses ordinary native buttons for same-host reconnect, switching via the picker and simulated interruption. Escape closes only the disclosure and restores trigger focus. |
| Footnote | Labels the prototype and explains that controls are separate from native media and input. |

`selected` is the current host fixture; `session` is `idle`, `pending`, `preview` or `error`. A pending demo is tagged to one captured host and one attempt; Cancel clears it, and a superseded timer cannot reopen the illustration. Reconnect clears the current illustration before a new same-host demo. Switch clears it and returns to the picker with the previous host still selected and focused; a new Connect requires a separate action.

| State | Visible status | Host controls | Main action |
| --- | --- | --- | --- |
| Idle, available selected | Ready to preview | Enabled; selected device is pressed | Cyan **Connect to demo** and secondary **Simulate timeout** |
| Idle, unavailable selected | Demo host unavailable | Enabled; offline device is pressed | Disabled **Connect to demo**, plus standby hint |
| Pending | Progress and named **demo host**, no illustration | Disabled, current selection retained | Secondary **Cancel** returns to idle |
| Preview active | Demo preview active; explicit local-illustration label | Disabled; current selection retained | **Disconnect** returns to idle; the disclosure offers reconnect, switch and simulated interruption |
| Timeout or interrupted preview | Reason and host, simulated failure label, no illustration | Disabled | Focus **Retry [host]**. **Back to host picker** restores the selected row and focus |
| Retry exhausted | Second timeout and **No retries left** | Disabled | Focus **Back to host picker**, now the sole action |

The dot is supplemental, not the only signal. The selected-device state is exposed programmatically; the standby message and live status explain why the current selection cannot connect. See the [demo instructions](README.md#try-recovery-offline) for timings and the [connection specification](../../docs/spec/003-laptop-connection-controls.md) for future inventory and cleanup states.

## Implemented: color reference

These are semantic groupings for existing CSS literals, not names of implemented tokens. Hex values below reflect the offline demo, not video colors.

| Role | Current value(s) |
| --- | --- |
| Canvas and panels | Canvas `#10131b`; host/viewer panels `#171c27`; viewport `#111623`; panel border `#303747`; header divider `#292e3d`; control divider `#2e3748`. |
| Text and labels | Main `#e8edf7`; muted/help `#aab5c9`; eyebrow/footnote accent `#9cdeeb`; viewport tags `#d3dae9` on translucent `#101728eb`, border `#4a587a`. |
| Brand and offline pill | Brand glyph `#91e2ee`; pill fill `#17252e`, text `#ade4ed`, border `#2e4655`, dot `#98e3ed`. |
| Host rows and tile | Fill `#1b2130`, border `#32394a`; hover `#242d40`; pressed `#233344` with `#709eac` border; tile fill `#2a384c`, icon `#b6d2e8`; standby tile border `#415171`. |
| State and focus | Neutral dot `#788497`; available/active dot `#a2edbe`; simulated error dot `#e99f85`; focus outline `#b2ecf6`. |
| Primary action | `#132635` text on `#a0e3ed`; hover fill `#bceff5`. |
| Secondary action | `#eef4fc` text on `#2a3749`; border `#4a5b74`; hover fill `#374760`. |
| Disabled action | `#aeb8ca` text on `#313949`; not-allowed cursor. Host buttons instead keep the selected/default treatment and use the default cursor. |
| Standby decoration | 41 px repeating grid with `#263044` 1 px lines and a radial fade from translucent `#202a3f55` to `#111623`. |

Measured reference color pairs (relative luminance of the listed solid colors): main text on canvas **15.82:1**, muted text on panel **8.25:1**, muted text on selected device **6.24:1**, primary text on action **10.84:1**, secondary text on action **10.90:1**, and focus outline against the panel **13.17:1**. These are spot checks, not a compliance audit. The translucent preview tags need separate evaluation against actual backgrounds.

## Implemented: type, space, and responsiveness

- **Font:** `"Segoe UI", system-ui, sans-serif` for interface text; `ui-monospace, Consolas, monospace` for labels/counters. Compact mono labels use 650 at 11 px / 1.2 with `.12em` tracking (viewport tags are 10 px). The shell opts into the dark color scheme and disables font synthesis. The rendered weights depend on available system fonts.
- **Type hierarchy:** heading `clamp(29px, 4vw, 42px)`, weight 680, tracking `-.04em`; brand 19 px/720; host-panel title 14 px/680; host names 13 px/680; status 13 px/700; actions 13 px/750; helper copy 11 px/1.5, standby title 17 px, standby hint 13 px.
- **Shell:** max width 1160 px. At default widths, reserve 32 px per side until that cap, top bar min-height 76 px, intro padding 35 px top / 25 px bottom. The workspace uses a 210–260 px host column and a flexible viewer, with a 17 px gap.
- **Panels and controls:** panel radius 15 px, 1 px borders, host panel padding 15 px, 8 px gap between host rows. Rows use 10 px radius, padding, and gap; icon tiles are 34 × 34 px with 8 px radius. Status/availability dots are 7 px. The footer has a 75 px min-height, 13 × 15 px padding, and a 15 px gap. Action radius is 8 px with 10 × 15 px padding. The mode pill has a 20 px radius; viewport tags have a 5 px radius, 6 × 8 px padding, and a 16 px viewport inset.
- **Viewer:** 16:9 preferred aspect ratio, 245 px min-height, clipped and isolated to its bounds. At **681 px and wider**, its max-height is `max(245px, calc(100dvh - 380px))` to leave space for controls in shorter windows.
- **At 680 px and narrower:** one column and 12 px gap, 16 px shell gutters, 62 px header, intro padding 24 px top / 18 px bottom, and 12 px host-panel padding.
- **By viewer content width:** at 670 px and narrower, stack status above actions and align disclosed actions left. At 460 px and narrower, each action fills the row. This also covers narrow viewers beside the picker. Body min-width is 280 px; that floor is not the measured mobile target.
- **Keyboard and motion:** anchors and buttons receive a 2 px `#b2ecf6` `:focus-visible` outline offset by 3 px. Host selection and actions use native keyboard behavior. Ignore repeated activation keys through focus changes and prevent a double-click from activating a replacement control or losing focus. No animations or transitions are defined, so there is currently no explicit `prefers-reduced-motion` rule.

## Conventions for new UI

1. **Reuse the visual hierarchy.** Use the canvas for the app, panel fill for durable sections, quieter fills for rows, and cyan for the single primary action. Keep secondary actions subdued. Add shared CSS custom properties when a visual value is genuinely shared across surfaces; use roles such as `--surface-panel` and `--text-muted`, not color names like `--blue-2`. Preserve existing literals during docs-only work.
2. **Design the states before styling them.** Define normal, hover, keyboard focus, selected, disabled, and failure states as applicable. Derive controls and status from authoritative state; a future connection must distinguish connecting, connected, reconnecting, and failure, rather than relabeling the local demo state. Pair an icon or dot with visible text and an appropriate accessible name/state. Make unavailable reasons perceivable without a hover-only tooltip; connect supporting copy with `aria-describedby` when needed.
3. **Use native semantics.** Prefer real headings, links for navigation, and buttons for actions. Keep a visible keyboard outline and logical focus order and verify focus after state changes. Use `aria-pressed` for a toggle’s pressed state, not for a normal action. Use live announcements for meaningful transitions, not every frame or repeated telemetry update. Decorative artwork remains hidden from assistive technology. Target at least 44 px hit areas for new primary controls where practical, and review compact controls explicitly.
4. **Protect the video/control boundary.** The web layer owns navigation and status; native owns decoding, frame buffers, playback timing, and presentation. Standby/loading/error controls should work without video. Never use CSS motion or streaming data as a substitute for verified rendering. Avoid moving the primary action off-screen at the laptop baseline, a fixed-height workaround that clips text, or gaps that depend on the language of a label.
5. **Keep motion and accessibility testable.** Default to no motion unless it communicates a state change. If adding CSS or JavaScript animation, honor `prefers-reduced-motion` without removing the state feedback. Recheck contrast against every affected state and any composited background, and verify 200% zoom, text wrapping, focus, and Windows forced-colors behavior when altering layouts or interaction. These are recommended checks, not claims about existing coverage.

## Verification checklist

- Run `npm ci`, `npm run build`, and `npm test` from this directory using the pinned tool versions and Chromium. See the [demo README](README.md) for installing or selecting the test browser.
- [Existing Playwright coverage](tests/laptop.spec.ts) exercises keyboard host selection, the unavailable state, preview activation, same-button focus retention, disconnect, and no external page requests at **1280 × 720**. The deterministic pending-state test covers cancellation, the old deadline passing, and explicit reconnect/switch. Recovery tests cover interrupted previews, timeouts, retry limits, stale outcomes, held keys and focus. Layout checks include **320 × 750**, nearby breakpoints and reduced motion. Browser loopback coverage is not platform egress evidence.
- For visual or interaction changes, also check both sides of altered breakpoints (680/681 and 360/361 where relevant), short laptop heights, hover/focus/disabled states, zoom and longer labels. Prefer asserting roles, names, focus, and layout bounds over implementation-specific class lists.
- Record evidence from the environment you actually ran. A browser pass does not prove a native window lifecycle, keyboard behavior in Windows WebView2, playback, or LAN readiness. Hardware and rendering claims require separate target-specific evidence.
