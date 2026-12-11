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
npm run test:accounts
node account-tests/journey.js
```

If Chromium is already installed, set `PLAYWRIGHT_CHROMIUM_EXECUTABLE` to its
absolute path and skip the browser installation.

The offline check serves `dist` with Vite preview. The UI tests in
`npm run test:accounts` simulate service responses. The final journey starts
the real account service with `dist-accounts`, a disposable database and a
loopback SMTP receiver. It uses a generated address under `example.test`.
Both browser journeys check local playback preferences, pairing and sharing
prompts. The account journey also verifies mailbox links, name changes,
authenticator setup, recovery-code sign-in, sign-out and password reset with
two-factor authentication still enabled.

Keep `DEBUG` and `PWDEBUG` unset. The journeys report the failing step only.
Do not enable screenshots, traces, video or raw browser logs for these runs.
