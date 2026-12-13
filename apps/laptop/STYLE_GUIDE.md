# Laptop controls style guide

The Windows connection shell, setup window and optional account pages use
static Tailwind utilities. Use native HTML controls and React components
with slots or variants for the browser and setup pages.

## Tailwind

- Keep complete utility names in the markup or a static map. Use literal
  alternatives for state and themes.
- Use Tailwind utilities for layout, appearance and focus. The build configs
  load Tailwind and its Preflight at build time.
- Each build scans its own sources. The setup page uses fixed local tokens.
  The account pages share the palette and local selection in
  [ThemePicker](src/ThemePicker.tsx).
- Keep styles out of JavaScript and inline attributes. The repository lint
  covers HTML, React and markup embedded in Rust.

## Controls

- Give each view a clear heading and put the primary action near the state
  it operates on. Keep Stop available while the setup window has an active
  operation.
- Keep labels visible on narrow screens. Use text for status and errors in
  addition to color. Use native button, form and disabled semantics.
- Move focus to a stable heading when replacing a view. Keep focus in place
  for updates to controls that remain mounted. Use polite announcements
  for progress and associate feedback with the relevant field.
- Use visible focus indicators. Check keyboard navigation, forced colors
  and a narrow viewport. Verify long account names and errors wrap without
  clipping.
- Reuse the account [Button](src/ui/Button.tsx), [Field](src/ui/Field.tsx)
  and [Screen](src/ui/Screen.tsx) slots. The setup window uses its own
  [controls](src/setup/Controls.tsx) and native IPC boundary.
- Keep account tokens and profile details out of browser storage. The
  account build ships the QR renderer and its notices. The setup and
  connection builds have their own notice requirements.

## Verify

Use the pinned Node and pnpm versions. From this directory run these checks,
with Playwright Chromium installed for the browser suites.

```sh
pnpm run lint
pnpm run fmt:check
pnpm run test:unit
pnpm run build
pnpm run test:setup
pnpm run build:accounts
pnpm run test:accounts
```

See the [Windows shell checks](README.md#windows-shell-checks) and
[account journey](account-tests/README.md) for the corresponding native and
service-backed checks.
