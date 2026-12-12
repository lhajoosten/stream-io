# Laptop client UI style guide

All pages use Tailwind utilities, including the offline demo, accounts,
setup, native session and hosted status pages. Keep the guide in sync with
the [React entry point](src/main.tsx), [palette](src/ThemePicker.tsx) and
[Tailwind configuration](tailwind.config.ts).

## Tailwind only

- Compose complete, static utility strings in TSX or HTML. Use typed variant
  maps for choices made at runtime. Select complete classes such as
  `bg-panel` and `bg-surface` so the scanner can discover both options.
- Prefer built-in spacing, sizing, grid, container, focus and forced-color
  utilities. Share repeated patterns through React components and slots.
  Reserve arbitrary values and variants for cases such as a fluid clamp,
  exact breakpoint or artwork gradient.
- Keep generated CSS in ignored build output. Never commit stylesheets,
  style elements, inline styles, CSS-in-JS, `@apply`, custom rules or
  runtime style injection. This also applies to static HTML, SVG and
  scripts embedded in Rust. SVG geometry and presentation attributes
  can describe illustrations and data marks.
- [Vite](vite.config.ts) loads Tailwind at build time with Preflight.
  The virtual entry contains only compiler directives. The
  [native build](vite.native.config.ts) resolves the native page’s
  `session.css` link to Tailwind output. [Setup](src/setup/main.tsx)
  imports Tailwind directly. No runtime loader or CDN is needed.

## Structure and interaction

React 19 and TypeScript render into one local root under `StrictMode`. Vite
builds the same controls for the browser and the Tauri bundle. The client
uses system type and original inline SVGs. No runtime font, image or theme
downloads are needed. See the [control/presentation decision](../../docs/adr/0002-separate-laptop-controls-and-native-video.md).

- The header contains the Stream I/O home link, client label, **Offline demo**
  indicator and [theme picker](src/ThemePicker.tsx). The single page heading
  **Connect to a host** introduces the workspace.
- The **Demo hosts** section shows the available count. Each native host
  button exposes a stable name, an availability description and
  `aria-pressed`. A check marks the selection. **Available** and **Offline**
  appear beside filled and hollow dots. Hosts remain visible when disabled.
- The viewer takes its accessible name from the preview heading.
  [Landscape](src/Landscape.tsx) draws a decorative sky, hills and lake.
  Standby, waiting and error copy sit over a shaded area. The active state
  reveals the lighthouse and displays **SYNTHETIC SCENE** with a visually
  hidden heading. Both the scene and [icons](src/Icon.tsx) are decorative.
- The viewer footer pairs a live status with the current device or simulation
  context. The primary action precedes optional simulation controls in DOM
  and visual order. **Connection actions** reveals ordinary buttons. Escape
  closes the disclosure and restores trigger focus.

The [demo reducer](src/demo/session.ts) keeps the selected fixture on every
session as `session.host`. Its phase is `idle`, `pending`, `preview` or
`error`. [useDemoSession](src/demo/useDemoSession.ts) owns the pending timer,
its cleanup and focus transfers. [Demo](src/demo/Demo.tsx) composes the
host picker with the [viewer](src/demo/Viewer.tsx).

Each pending demo belongs to one host and one attempt. Cancel clears it,
and a superseded timer cannot reopen the illustration. Reconnect clears the
current illustration before a new same-host demo. Switch clears it and
returns to the picker with the previous host still selected and focused.
A new Connect requires a separate action.

| State | Visible status | Host controls | Main action |
| --- | --- | --- | --- |
| Idle, available selected | Ready to preview | Enabled, selected device is pressed | Accented **Connect to demo** and secondary **Simulate timeout** |
| Idle, unavailable selected | Demo host unavailable | Enabled, offline device is pressed | Disabled **Connect to demo**, plus standby hint |
| Pending | Progress and named **demo host**, no active scene | Disabled, current selection retained | Secondary **Cancel** returns to idle |
| Preview active | Demo preview active, explicit local-illustration label | Disabled, current selection retained | **Disconnect** returns to idle. The disclosure offers reconnect, switch and simulated interruption |
| Timeout or interrupted preview | Reason and host, simulated failure label, no active scene | Disabled | Focus **Retry [host]**. **Back to host picker** restores the selected row and focus |
| Retry exhausted | Second timeout and **No retries left** | Disabled | Focus **Back to host picker**, now the sole action |

The standby message and live status explain why an offline host cannot connect. See the [demo instructions](README.md#try-recovery-offline) for timings and the [connection specification](../../docs/spec/003-laptop-connection-controls.md) for future inventory and cleanup states.

## Everyday play rehearsal

The [rehearsal](src/everyday/index.tsx) shares the shell, theme picker,
buttons, icons and focus conventions. Keep the simulation label in the header
and the limits in visible text. The paired
device artwork uses palette tokens and is decorative. Never substitute a
screen capture or preview for this illustration.

- **Laptop** and **Host center** switch roles in the same window. The
  idle role owns Preferences and its theme. The setup step names the role
  and next device. A paired bookmark stays separate from availability,
  the current session and host approval. Only preset device names appear.
- Setup, picking and approval each have a single heading and one most
  prominent next action. Focus the new heading after navigation, Cancel
  while connecting, Stop sharing after approval, and Retry cleanup when
  shutdown is uncertain. Confirmation dialogs start on Cancel and support
  Escape. Preserve the existing demo’s keyboard path during pending actions.
- Show selected display, audio and input independently. Simulation controls
  live in a disclosure apart from approval. Never let a saved setting grant
  a permission. Clear the active scene before offering a reconnect.
- At narrow widths, stack the role controls and panels. Keep the main
  action ahead of secondary and simulation controls in each panel. Use a
  real select, checkbox, summary or button as appropriate. Never rely on
  animation or color alone for a state transition.

See the [walkthrough](README.md#rehearse-everyday-play) for storage,
failure cases and the boundary with native enrollment. The [browser checks](tests/everyday.spec.ts)
cover setup resumption, role transitions, approval and removal, cleanup,
forced colors and keyboard focus.

## Shared components

Use native semantics and import each component from its own module. React 19
passes refs as props. Keep focus targets, accessible names, form attributes
and keyboard handling on the native element.

- [Screen](src/ui/Screen.tsx) renders a main landmark. Use `header` and
  `footer` to place navigation and status around the screen contents. The
  default shell guards repeated Enter and Space activations across focus
  changes. The full-page variant allows spaces in text fields.
  `Brand` supplies the common wordmark. Wrap it in a link when it navigates.
- [Panel](src/ui/Panel.tsx) is a section with optional `header` and `footer`
  slots. Supply a heading and connect it with `aria-labelledby` when the
  section needs an accessible name. `PanelPair` uses the common equal tracks.
  The containing screen chooses the gap and stacking breakpoint.
- [Field](src/ui/Field.tsx) associates `label` with a control using
  `htmlFor`. Pass the control as children, an optional sibling `action` and
  optional `hint` text. When the hint is present, reference its generated
  `<control-id>-hint` identifier from the control’s `aria-describedby`.
- [Actions](src/ui/Actions.tsx) lays controls out in a wrapping row or a
  single-column `stack`. Keep the intended reading and tab order in the DOM.
  [Button](src/ui/Button.tsx) defaults to `type="button"` and the primary
  variant. Use `secondary`, `link` or `quiet` for lower emphasis. Pass
  `type="submit"` explicitly to submit a form. Supply icons in `leading` and
  `trailing` slots and a visible label as children. A link-styled button
  still performs an action. Use an anchor for a destination. Choose
  `size="compact"` for settings rows or `size="account"` for full-width
  authentication actions.

Tailwind v4 and its Vite plugin compile local TSX utility classes into both
builds. The [shared build config](vite.config.ts) keeps React, React DOM,
Scheduler and Tailwind CSS license notices in the served JavaScript and
preserves the CSS banner. Only the [accounts build](vite.accounts.config.ts)
adds the qrcode.react and Project Nayuki notices. The [bundle tests](unit/notices.test.ts)
check the minified output of each configuration.

Keep render functions pure. Declare components at module scope, call hooks
unconditionally and describe each effect’s reactive inputs. Derive labels
and other presentation from state during render. Use event handlers for
interactions and effect cleanup for external resources such as timers.

## Color and appearance

[Theme classes](src/ThemePicker.tsx) define the canvas, panel, raised surface,
borders, text, muted copy, accent, foreground on accent, focus, availability
and shadow. Each palette also supplies the picker swatch and the sky, light,
water and terrain colors. [Root utilities](index.html) mix
shared hover and selection colors from the active tokens. Use semantic
utilities such as `bg-panel`, `text-muted`, `border-line` and `text-on-accent`
to follow the current palette. Use the darker accent shades
in light themes to keep white labels legible.

| Theme | Scheme | Gradient stops | Accent | Main / canvas | Muted / panel | Label / primary |
| --- | --- | --- | --- | --- | --- | --- |
| Ocean Depths | Dark | `#D7F9EE` `#56D9C6` `#007F8B` `#06244A` | `#56D9C6` | 17.71:1 | 8.30:1 | 9.49:1 |
| Arctic Bloom | Light | `#E6FBFF` `#7EE6FF` `#2861FF` `#C9A6FF` | `#2355DF` | 13.97:1 | 6.25:1 | 6.11:1 |
| Sunset Drift | Dark | `#FFD8B4` `#E76A3C` `#C0809B` `#4B2145` | `#FFA978` | 17.32:1 | 8.48:1 | 8.46:1 |
| Mint Breeze | Light | `#E8FFF1` `#B8F2D6` `#3ED3A4` `#0E8F6E` | `#087456` | 11.59:1 | 6.32:1 | 5.76:1 |

Ratios use relative luminance of the listed solid token pairs. Check text
over gradients and focus states separately. These spot checks cover only
the specified pairs.

The theme button opens a native popover containing a radio group. The browser
focuses the checked choice. Arrow keys change it immediately, Escape returns
to the trigger and Tab moves on. The trigger is disabled during timed
attempts to preserve the direct keyboard path from Cancel back to Home.
CSS anchor positioning places the picker under its button in supporting
browsers. Otherwise the native popover uses its centered placement.

Only a recognized theme ID is restored from local storage. The laptop uses
`stream-io.theme` and the simulated gaming PC uses `stream-io.host-theme`. Missing or invalid values default to Ocean Depths. If storage is
unavailable, changes stay in memory. System maps the light media query to
Arctic Bloom and dark to Ocean Depths. Only System subscribes to changes.

## Typography and responsive layout

- Use Segoe UI with system sans-serif fallbacks. The main heading scales
  from 30 to 42 px. The standby title scales from 22 to 36 px. Device names
  use 14–15 px, actions 14 px, and supporting copy 12–16 px. Reserve tracked
  uppercase type for phase labels.
- Center the shell up to 1240 px. Use an 80 px header and two equal
  columns for the host picker and viewer. Use the same `--panel-pair`
  tracks for setup, saved PC, host center, preferences and the test scene.
  Let the taller panel size the row so both top and bottom edges line up.
  Keep simulation disclosures below the paired cards. Tighten gutters and
  rows at 1120 px. The viewer can grow for wrapped copy.
- At 780 px and below, stack hosts and viewer, reduce the header to 64 px
  and omit secondary context. Below 521 px show the current swatch and
  chevron with the full accessible button name. At 360 px and below use
  12 px gutters.
- The player test scene stacks with its stage report at 900 px and below.
  Stack demo status above the actions. At viewer widths of 500 px and
  below use full-width actions at least 44 px tall. The
  primary action fits at 1280 × 720 and 375 × 812. Secondary controls can
  scroll into view on short screens.
- Use a 3 px keyboard focus outline offset by 3 px. Forced colors use system
  borders, highlight and focus colors. Keep swatches and the active scene
  in their original colors, hide the standby background and retain all text.
  No animation is required. Ignore held activation keys and repeated clicks
  across state changes. A pointer press on Cancel must never activate the
  replacement button.

## Conventions for new UI

1. **Reuse the visual hierarchy.** Use the canvas for the app, panel fill for durable sections, quieter fills for rows, and the theme accent for the single primary action. Keep secondary actions subdued. For a role shared across surfaces, extend the palette classes and expose the corresponding utility through the Tailwind configuration.
2. **Design the states before styling them.** Define normal, hover, keyboard focus, selected, disabled, and failure states as applicable. Derive controls and status from authoritative state. A future connection must distinguish connecting, connected, reconnecting, and failure, rather than relabeling the local demo state. Pair an icon or dot with visible text and an appropriate accessible name/state. Make unavailable reasons perceivable without a hover-only tooltip. Connect supporting copy with `aria-describedby` when needed.
3. **Use native semantics.** Prefer real headings, links for navigation, and buttons for actions. Keep a visible keyboard outline and logical focus order and verify focus after state changes. Use `aria-pressed` for a toggle’s pressed state, not for a normal action. Use live announcements for meaningful transitions, not every frame or repeated telemetry update. Decorative artwork remains hidden from assistive technology. Target at least 44 px hit areas for new primary controls where practical, and review compact controls explicitly.
4. **Protect the video/control boundary.** The web layer owns navigation and status. Native code owns decoding, frame buffers, playback timing, and presentation. Standby/loading/error controls should work without video. Never use CSS motion or streaming data as a substitute for verified rendering. Avoid moving the primary action off-screen at the laptop baseline, a fixed-height workaround that clips text, or gaps that depend on the language of a label.
5. **Keep motion and accessibility testable.** Default to no motion unless it communicates a state change. If adding motion, use `motion-safe:` or `motion-reduce:` to respect `prefers-reduced-motion` without removing the state feedback. Recheck contrast against every affected state and any composited background, and verify 200% zoom, text wrapping, focus, and Windows forced-colors behavior when altering layouts or interaction. These are recommended checks, not claims about existing coverage.

## Verification checklist

Use the pinned Node and npm versions from this directory. See the
[demo README](README.md) for installing or selecting Chromium.

```sh
npm ci --ignore-scripts --no-audit --no-fund
npm run lint
npm run fmt:check
npm run test:unit
npm run build
npm run build:accounts
npm run build:setup
npm run build:native
npm test
npm run test:setup
npm run test:accounts
```

`npm run lint` uses Oxlint to reject JSX style props, style elements and
stylesheet imports outside the Tailwind entry points. A small
[file check](scripts/lint-tailwind.ts) also flags tracked and new nonignored
stylesheets, inline markup and common DOM style writes, including in native
pages. See the [examples](unit/tailwind.test.ts). Review dynamic styles and
generated markup manually. Oxlint also checks correctness, hook ordering,
dependencies and component identity. Run `npm run fmt` to apply Oxfmt to the
frontend code, tests and tool configs. Vitest runs only the tests in
[unit](unit). Playwright exercises the built entry points. The optional
[account journey](account-tests/README.md) also requires the local service
and disposable fixtures.

- [Existing Playwright coverage](tests/laptop.spec.ts) exercises keyboard host selection, the unavailable state, preview activation, same-button focus retention, disconnect, and no external page requests at **1280 × 720**. The deterministic pending-state test covers cancellation, the old deadline passing, and explicit reconnect/switch. Recovery tests cover interrupted previews, timeouts, retry limits, stale outcomes, held keys and focus. Layout checks include **320 × 750**, nearby breakpoints and reduced motion. Theme checks cover switching, storage failure, persistence, system changes, layout and forced-color focus. Browser loopback coverage is not platform egress evidence.
- [Panel checks](tests/everyday.spec.ts) compare widths, top and bottom
  edges at desktop sizes and verify stacked panels on narrow screens.
- For visual or interaction changes, also check both sides of altered breakpoints (780/781, 520/521 and 360/361 where relevant), short laptop heights, hover/focus/disabled states, zoom and longer labels. Prefer asserting roles, names, focus, and layout bounds over implementation-specific class lists.
- Record evidence from the environment you actually ran. A browser pass does not prove a native window lifecycle, keyboard behavior in Windows WebView2, playback, or LAN readiness. Hardware and rendering claims require separate target-specific evidence.
