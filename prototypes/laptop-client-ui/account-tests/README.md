# Optional account checks

Run from `prototypes/laptop-client-ui` with the Node version in `.nvmrc` and npm
version in `package.json`. These checks need loopback sockets and headless
Chromium. No service configuration, mail account or external delivery is needed.

```sh
(cd ../account-service && npm ci --ignore-scripts --no-audit --no-fund && npm test)
npm ci --ignore-scripts --no-audit --no-fund
npm run build
npm run build:accounts
npx --no-install playwright install --with-deps --only-shell chromium
node account-tests/journey.js --offline
PLAYWRIGHT_NO_COPY_PROMPT=1 npm run test:accounts
node account-tests/journey.js
```

If Chromium is already installed, set `PLAYWRIGHT_CHROMIUM_EXECUTABLE` to its
absolute path and skip the browser installation.

The offline check serves `dist` with Vite preview. The UI tests in
`npm run test:accounts` simulate service responses. They check that each
rejected sign-in, setup or recovery code updates the same live region, returns
focus to an empty invalid field and clears the error on edit. The message is
linked as details on initial focus and as a description when returning to
the field. The latter is checked in Chromium’s accessibility tree.
Set `PLAYWRIGHT_NO_COPY_PROMPT=1` to suppress page snapshots
on test failure. The final journey starts
the real account service with `dist-accounts`, a disposable database and a
loopback SMTP receiver. It uses a generated address under `example.test`.
Both browser journeys check local playback preferences, pairing and sharing
prompts. The account journey also verifies mailbox links, name changes,
authenticator setup, recovery-code sign-in, sign-out and password reset with
two-factor authentication still enabled.

Keep `DEBUG` and `PWDEBUG` unset. The journeys report the failing step only.
Do not enable screenshots, traces, video or raw browser logs for these runs.

For a separate speech check, use a disposable browser profile, a screen reader
and synthetic data with mocked service responses. Submit repeated invalid codes
by keyboard, both one digit at a time and as a single edit. Listen for one
complete instruction after each rejection, including the attempt number. Tab
away and back to hear the description again, then edit to clear it. Browser
accessibility assertions alone cannot verify spoken output.
