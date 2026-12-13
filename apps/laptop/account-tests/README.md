# Optional account checks

Run from `apps/laptop` with the Node version in `.nvmrc` and pnpm
version in `package.json`. These checks need loopback sockets and headless
Chromium. No service configuration, mail account or external delivery is needed.
For the Rust HTTP service suite, follow the [account service test guide](../../../prototypes/account-service/README.md#test-without-sending-mail).

```sh
(cd ../../prototypes/account-service && pnpm install --frozen-lockfile --ignore-scripts)
pnpm install --frozen-lockfile --ignore-scripts
pnpm run build:accounts
pnpm exec playwright install --with-deps --only-shell chromium
PLAYWRIGHT_NO_COPY_PROMPT=1 pnpm run test:accounts
node account-tests/journey.ts
```

If Chromium is already installed, set `PLAYWRIGHT_CHROMIUM_EXECUTABLE` to its
absolute path and skip the browser installation.

The browser suite mocks account service responses. It checks keyboard
and narrow layouts, profile and security actions, and feedback after
invalid codes. Repeated rejection updates one live region and returns
focus to the empty invalid field. The suite inspects the Chromium
accessibility tree to verify the description when focus returns.

The final journey starts the real account service with `dist-accounts`, a
disposable database and a loopback SMTP receiver. It uses a generated
address under `example.test` and verifies mailbox links, name changes,
authenticator setup, recovery-code sign-in, sign-out and password reset
with two-factor authentication still enabled.

Keep `DEBUG` and `PWDEBUG` unset. The journey reports the failing step only.
Do not enable screenshots, traces, video or raw browser logs for these runs.

For a separate speech check, use a disposable browser profile, a screen reader
and synthetic data with mocked service responses. Submit repeated invalid codes
by keyboard, both one digit at a time and as a single edit. Listen for one
complete instruction after each rejection, including the attempt number. Tab
away and back to hear the description again, then edit to clear it. Browser
accessibility assertions alone cannot verify spoken output.
