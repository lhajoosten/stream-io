# Optional account screens

The browser build offers a personal profile and two-factor sign-in on an
owner-operated server. The same account can be used on multiple devices.
Pairings, theme, audio and quality choices stay local. Playback and device
approval are still a rehearsal. Signing in never starts a connection or
authorizes sharing.

Use Node and npm versions from `package.json`. From this directory run

```sh
npm ci --ignore-scripts --no-audit --no-fund
npm run build:accounts
npm run test:accounts
```

The account build writes only `dist-accounts/`. The Playwright suite uses
mock responses on 127.0.0.1 port 4186. Install Playwright Chromium or point
`PLAYWRIGHT_CHROMIUM_EXECUTABLE` at a local Chromium executable.
For the actual API and mail delivery, follow the
[account service guide](../../prototypes/account-service/README.md). Serve the account
build through that service on the same origin. Use disposable test data for
reviews. The ordinary `npm run build` still produces the offline `dist/`
used by the desktop demo. Run `npm test` against that build.

## Browser behavior

- **Continue locally** goes directly to Everyday play without checking for
  an account. Open **Preferences** from either role to reach Account,
  Security and all seven local tabs. Reloading starts locally signed out
  of the UI. **Resume a session** explicitly checks the browser's session
  cookie. Use **Sign out** before leaving a shared device. Closing a tab
  or choosing local play leaves an existing server session intact.
- Registration requires email verification. Email links carry a fragment
  that the app clears on entry. Verification and password reset require a
  form submission. Reset preserves the two-factor requirement.
- Set up an authenticator under **Security**. Scan the QR code or choose
  **Enter a setup key**. Cancel before confirming to leave two-factor
  authentication off. Store the recovery codes securely before finishing.
  Each works once. Replacing them invalidates all earlier recovery codes.
  Without a second factor, access to the profile stays blocked.
- The UI keeps profile information, passwords and recovery material out
  of local and session storage. The server owns the HttpOnly cookie.
  Copying codes is explicit. Clear the clipboard after saving. Tabs signal
  session changes without sending profile data.
- The account-only bundle uses `qrcode.react` 4.2.0 (ISC, React 19 peer, bundled MIT QR Code generator)
  to draw an SVG locally. No remote renderer receives the setup key.
