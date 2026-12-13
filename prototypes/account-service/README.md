# Optional player accounts

The optional account service gives players a verified profile and account security settings on a server their household operates. The owner controls the HTTPS origin, SQLite file, backups and email delivery. A profile follows the player between browsers on that service.

The service hosts the standalone account build and its same-origin JSON API. See the [account UI guide](../../apps/laptop/ACCOUNTS.md).

View-only desktop sharing requires device pairing and approval in the installed Stream I/O apps. Those steps work without an account server. See [Windows First Run](../../crates/session/FIRST-RUN.md#pair-with-a-six-digit-code) and the [desktop sharing guide](../../docs/release/hardware-test-guide.md#share-your-desktop-from-the-app).

## Test without sending mail

Use Rust 1.100.1, Node 26.15.0 and pnpm 12.14.0 from the worktree root. Node runs the TypeScript service and fixture with built-in type stripping.

```sh
(cd prototypes/account-service && pnpm install --frozen-lockfile --ignore-scripts)
cargo +1.100.1 fetch --locked --manifest-path tests/Cargo.toml
cargo +1.100.1 test --frozen --manifest-path tests/Cargo.toml -p stream-io-browser-tests --test accounts -- --ignored --nocapture
```

The Rust tests send HTTP requests to the real service with Better Auth, SQLite, Nodemailer and a disposable SMTP receiver on random IPv4 loopback ports. Synthetic mail stays in memory, and the restart test removes its temporary database. The Cargo target also runs `pnpm test` for direct configuration assertions and in-process clock and warning checks. No external SMTP host, credentials, real recipients, Chromium or account build are required.

For a browser check, run the same install command and `pnpm run build:accounts` in `../../apps/laptop`. Import `startFixture` and `currentCode` from `test/fixture.ts` in the test process. Use a separate fixture per test.

```ts
const service = await startFixture()
try {
  await page.goto(service.origin)
  // After registering a generated identity at example.invalid
  await page.goto(await service.nextMail('verify'))
  // After explicitly requesting a reset
  await page.goto(await service.nextMail('reset'))
} finally {
  await service.close()
}
```

`await currentCode(totpURI)` computes the first code from the generated setup URI. Use offset `1` for another code immediately afterward within the clock-skew allowance. Keep links, codes, cookies and setup URIs out of traces, screenshots, command arguments and logs. The test mailbox has no HTTP endpoint.

## Owner configuration

`pnpm start` is the separate, persistent entry point. Use it only with an authorized private service and the built `dist-accounts` directory. It binds to `127.0.0.1` and expects a TLS reverse proxy on the same machine. Run one instance as a dedicated OS user. Use a fresh, private database directory outside the web root and repository. Supply settings through a service manager backed by a secret store. Never check them in or put them in the browser build.

| Environment variable | Owner supplies |
| --- | --- |
| `ACCOUNT_ORIGIN` | Exact public HTTPS origin such as `https://accounts.example.org`, with no path or trailing slash |
| `ACCOUNT_PORT` | Internal listener port, default 8787 |
| `ACCOUNT_DATABASE` | Absolute private SQLite path |
| `ACCOUNT_SECRET` | Standard Base64 encoding of at least 32 cryptographically random bytes, stable across restarts |
| `SMTP_HOST` | DNS name of the owner's trusted Stalwart submission server |
| `SMTP_USER`, `SMTP_PASSWORD` | Dedicated sender login and submission credential |
| `SMTP_FROM` | Single sender address authorized for that login |

1. Configure the open-source [Stalwart mail server](https://github.com/stalwartlabs/stalwart) separately using its [administration documentation](https://stalw.art/docs/). Add the sender domain, create a dedicated sender mailbox with submission permission, and enable authenticated SMTP submission over **implicit TLS on port 465**. Restrict relaying. The certificate must match `SMTP_HOST` and chain to a trusted CA. For a private CA configure Node's trust store at startup. Never disable certificate validation.
2. Arrange routing to the intended mailboxes. For internet delivery, the owner manages DNS, DKIM signing, SPF, DMARC, deliverability and mail retention. For a private mail system, restrict delivery and access to its intended users. Nodemailer uses TLS 1.2 or newer. There is no plaintext fallback or third-party email API in the persistent entry point.
3. Build the account UI, install this package, set the environment and run `pnpm start`. Startup applies the pinned Better Auth SQLite migrations. Back up the database and associated secret securely before upgrades.
4. Configure the reverse proxy to terminate trusted HTTPS for `ACCOUNT_ORIGIN`, forward the entire site to the loopback port and preserve the original Host and Origin. Restrict access to the intended household or private network. Apply per-client rate limits at the proxy. Do not cache responses or record bodies, cookies or mail links. All visitors allowed to reach this service can register.
5. The owner uses the same player flow as everyone else. Visit `ACCOUNT_ORIGIN`, create a profile, open the email and confirm, then explicitly sign in. The account has no administrative privileges. Verify mail delivery using a controlled test domain before admitting users.

## Behavior and data handling

- The API accepts JSON POSTs under `/api/auth/` with the exact configured Origin. The sole read endpoint is `GET get-session`. The client supplies its expected user ID for signed-in mutations. Better Auth verifies the HttpOnly, SameSite=Strict cookie against SQLite. The persistent service uses Secure cookies. Sign-out invalidates the session. Sessions have a one-day lifetime and no rolling refresh. The service omits IP and user agent from the auth headers.
- Registration takes a 1–64 character trimmed name, email and a 12–128 character password. Verification lasts one hour. Reset links last 15 minutes. Mail links use URL fragments, cleared by the UI before the explicit action. Neither confirmation nor reset signs anyone in. Reset revokes sessions, other reset links and pending sign-in challenges and preserves enrolled two-factor requirements.
- Security actions require the current password. Authenticator setup stays inactive until the initiating session confirms a code within ten minutes. Canceling leaves it inactive. Starting again replaces the pending secret. Enabling or disabling revokes other sessions. Sign-in challenges expire after five minutes. Six-digit TOTP uses 30-second steps with one step of clock drift on either side. An accepted code cannot be reused in that window. Recovery codes are single use. Replacing them invalidates the old set. Losing both methods blocks sign-in. There is no email bypass.
- SQLite contains the verified profile, password hash, sessions, challenge data with hashed identifiers, encrypted authenticator secret and encrypted recovery codes. A keyed digest prevents TOTP replay for 90 seconds. Expired records, incomplete enrollments and unverified registrations older than seven days are pruned on subsequent API requests. Verified accounts remain until owner removal. Protect the file and backups as sensitive data. Loss of the server secret can make second factors unrecoverable. Plan any rotation with account holders.
- For a verified removal request, stop the service, identify the account in the private database and remove its associated verification records and user with SQLite foreign keys enabled. Account, session and factor records cascade. Apply the same retention policy to backups, proxy records and mail. Define an owner contact and retention period before onboarding. There is no self-service deletion UI.
- Mail is asynchronous and best effort. Responses for unknown reset recipients and duplicate registration remain generic. A failed submission produces a generic operator warning and pauses all mail-producing actions for 30 seconds. Check Stalwart and use resend after recovery. No durable mail queue exists.
- The service limits JSON bodies to 8 KiB, HTTP connections to 64, serialized pending account operations to eight and in-flight messages to eight. Per process, each minute allows 90 account requests, including up to 20 password sign-ins and 12 mail actions. These household limits reset on restart. A busy service can reject requests. This prototype has no distributed rate limiter, public hosting assurance or live mail delivery certification.

## Dependencies

[Better Auth](https://www.better-auth.com/) (MIT) supplies password handling, email tokens, sessions, migrations and its two-factor plugin. Zod (MIT) restricts inputs to the player API. Nodemailer (MIT-0) submits to Stalwart over SMTP. The test-only SMTP server (MIT-0) and Better Auth utilities (MIT) exercise delivery and authenticator compatibility. Node provides SQLite and HTTP. Resolution is pinned in `package-lock.json`. Review upstream changes and repeat the lifecycle and restart tests before upgrading, especially changes to the auth schema, cookies or plugin behavior.
