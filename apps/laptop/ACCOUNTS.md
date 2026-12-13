# Optional account screens

The standalone browser build offers a personal profile and two-factor
sign-in on an owner-operated server. Windows device pairing and sharing
approval happen in the Windows app.

Use Node and pnpm versions from `package.json`. From this directory run:

```sh
pnpm install --frozen-lockfile --ignore-scripts
pnpm run build:accounts
pnpm run test:accounts
```

The account build writes `dist-accounts/`. The Playwright suite uses
mock responses on 127.0.0.1 port 4186. Install Playwright Chromium or point
`PLAYWRIGHT_CHROMIUM_EXECUTABLE` at a local Chromium executable.
For the actual API and mail delivery, follow the
[account service guide](../../prototypes/account-service/README.md). Serve
the build through that service on the same origin. Use disposable test data
for reviews.

## Browser behavior

- Sign in to open **Account settings**. Use **Account** to manage your
  profile and **Security** to manage your password and second factor.
- Open **Account settings** from the sign-in screen and choose **Resume a
  session** to explicitly check the browser’s session cookie after a reload.
  Use **Sign out** before leaving a shared device. Closing a tab leaves
  the server session active until its configured expiration.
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
- The account build uses `qrcode.react` 4.2.0 (ISC, React 19 peer, bundled
  MIT QR Code generator) to draw an SVG locally. No remote renderer
  receives the setup key.
