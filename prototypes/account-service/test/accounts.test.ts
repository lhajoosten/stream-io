import { strict as assert } from 'node:assert'
import { spawnSync } from 'node:child_process'
import { randomBytes, randomUUID } from 'node:crypto'
import { mkdtemp, rm } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { test, type TestContext } from 'node:test'
import { fileURLToPath } from 'node:url'
import { applySetCookies } from 'better-auth/cookies'
import type { MailKind } from '../mail.ts'
import { configuration } from '../server.ts'
import { currentCode, startFixture } from './fixture.ts'

const assets = fileURLToPath(new URL('./assets/', import.meta.url))
const email = 'player@example.invalid'
const name = 'Player'
const password = randomUUID()
const credentials = { email, password }
const factor = '/two-factor/'

type Fixture = Awaited<ReturnType<typeof startFixture>>

async function fixture(t: TestContext, options?: Parameters<typeof startFixture>[0]) {
  const instance = await startFixture({ assets, ...options })
  t.after(instance.close)
  return instance
}

function client({ origin }: Fixture, previous: Record<string, string> = {}) {
  const headers = new Headers({ origin, 'content-type': 'application/json', ...previous })
  async function send(path: string, input: unknown = {}, expected = 200) {
    const response = await fetch(origin + '/api/auth' + path, {
      headers,
      ...(path === '/get-session' ? {} : { method: 'POST', body: JSON.stringify(input) }),
    })
    const data = await response.json()
    assert.equal(response.status, expected, `${path}: ${response.status} ${data?.code ?? ''}`)
    assert.equal(response.headers.get('cache-control'), 'no-store')
    const cookies = response.headers.getSetCookie()
    for (const cookie of cookies) {
      assert.ok(/HttpOnly/i.test(cookie) && /SameSite=Strict/i.test(cookie))
    }
    applySetCookies(headers, cookies)
    if (expected !== 200) assert.deepEqual(Object.keys(data), ['code'])
    return data
  }
  return {
    send,
    snapshot: () => ({ cookie: String(headers.get('cookie')) }),
    session: () => send('/get-session'),
    login: () => send('/sign-in/email', { ...credentials, rememberMe: false }),
    async code(path: string, body: unknown, status: number, code: string) {
      assert.equal((await send(path, body, status)).code, code)
    },
  }
}

async function token(mail: Fixture, kind: MailKind) {
  const link = new URL(await mail.nextMail(kind))
  assert.equal(link.search, '')
  return new URLSearchParams(link.hash.slice(1)).get(kind)
}

async function verified(mail: Fixture) {
  const browser = client(mail)
  await browser.send('/sign-up/email', { ...credentials, name })
  await browser.send('/verify-email', { token: await token(mail, 'verify') })
  return browser
}

test('registration, resend via SMTP, profile isolation, failed edit and sign-out', async t => {
  const service = await fixture(t)
  const { send, snapshot, login, session, code } = client(service)
  assert.equal(await session(), null)
  await code('/sign-up/email', { ...credentials, name: ' ' }, 400, 'INVALID_INPUT')
  await code('/sign-up/email', { ...credentials, name, password: 'short' }, 400, 'INVALID_INPUT')
  const result = await send('/sign-up/email', { ...credentials, name })
  assert.deepEqual(result, { status: true })
  await token(service, 'verify')
  assert.deepEqual(await send('/sign-up/email', { ...credentials, name: 'Other' }), result)
  await code('/sign-in/email', credentials, 403, 'EMAIL_NOT_VERIFIED')
  await code('/verify-email', { token: 'invalid' }, 401, 'INVALID_TOKEN')
  await send('/send-verification-email', { email })
  await send('/verify-email', { token: await token(service, 'verify') })
  assert.equal(await session(), null)
  const first = await login()
  const userId = first.user.id
  assert.deepEqual(first.user, { id: userId, name, email, emailVerified: true, twoFactorEnabled: false })
  assert.deepEqual(Object.keys(first).sort(), ['expiresAt', 'user'])
  assert.ok(Date.parse(first.expiresAt) > Date.now())
  await code('/update-user', { userId: 'stale', name: 'Other' }, 401, 'UNAUTHORIZED')
  await code('/update-user', { userId, name: 'Other', email }, 400, 'INVALID_INPUT')
  assert.deepEqual(await session(), first)
  await send('/update-user', { userId, name: ' New name ' })
  assert.equal((await session()).user.name, 'New name')
  const signedIn = snapshot()
  await send('/sign-out', { userId })
  assert.equal(await session(), null)
  assert.equal(await client(service, signedIn).session(), null)
})

test('setup, restart, confirmation, authenticator challenge, recovery, replacement and disable', async t => {
  const service = await fixture(t)
  const { send, login, code, session } = await verified(service)
  const userId = (await login()).user.id
  const another = client(service)
  await another.login()
  const identity = { userId, password }
  const wrong = { userId, password: randomUUID() }
  await code(factor + 'enable', wrong, 400, 'INVALID_PASSWORD')
  await send(factor + 'enable', identity)
  assert.equal((await session()).user.twoFactorEnabled, false)
  const { totpURI, backupCodes } = await send(factor + 'enable', identity)
  assert.equal(backupCodes.length, 10)
  const firstCode = await currentCode(totpURI)
  await another.code(factor + 'verify-totp', { userId, code: firstCode }, 401, 'ENROLLMENT_EXPIRED')
  await code(factor + 'verify-totp', { userId, code: await currentCode(totpURI, -8) }, 401, 'INVALID_CODE')
  const enabled = await send(factor + 'verify-totp', { userId, code: firstCode })
  assert.equal(enabled.user.twoFactorEnabled, true)
  assert.equal(await another.session(), null)
  await send('/sign-out', { userId })
  assert.deepEqual(await login(), { twoFactorRedirect: true })
  assert.equal(await session(), null)
  await code(factor + 'verify-totp', { code: firstCode }, 401, 'INVALID_TWO_FACTOR_COOKIE')
  assert.equal(await session(), null)
  await login()
  assert.equal((await send(factor + 'verify-totp', { code: await currentCode(totpURI, 1) })).user.id, userId)
  await code(factor + 'generate-backup-codes', wrong, 400, 'INVALID_PASSWORD')
  await send('/sign-out', { userId })
  await login()
  await send(factor + 'verify-backup-code', { code: backupCodes[0] })
  await send('/sign-out', { userId })
  await login()
  await code(factor + 'verify-backup-code', { code: backupCodes[0] }, 401, 'INVALID_BACKUP_CODE')
  await send(factor + 'verify-backup-code', { code: backupCodes[1] })
  const replacement = await send(factor + 'generate-backup-codes', identity)
  await code(factor + 'disable', wrong, 400, 'INVALID_PASSWORD')
  await send('/sign-out', { userId })
  await login()
  await code(factor + 'verify-backup-code', { code: backupCodes[2] }, 401, 'INVALID_BACKUP_CODE')
  await send(factor + 'verify-backup-code', { code: replacement.backupCodes[0] })
  await send(factor + 'disable', identity)
  assert.equal((await session()).user.twoFactorEnabled, false)
  await send('/sign-out', { userId })
  assert.equal((await login()).user.twoFactorEnabled, false)
})

test('reset revokes sessions, challenges and outstanding links, preserves second factor', async t => {
  const service = await fixture(t)
  const { send, login, session, code } = await verified(service)
  const userId = (await login()).user.id
  const setup = await send(factor + 'enable', { userId, password })
  await send(factor + 'verify-totp', { userId, code: await currentCode(setup.totpURI) })
  const pending = client(service)
  await pending.login()
  const newPassword = randomUUID()
  const unknown = await send('/request-password-reset', { email: 'unknown@example.invalid' })
  assert.deepEqual(await send('/request-password-reset', { email }), unknown)
  const old = await token(service, 'reset')
  await send('/request-password-reset', { email })
  const reset = { token: await token(service, 'reset'), newPassword }
  await send('/reset-password', reset)
  await code('/reset-password', reset, 400, 'INVALID_TOKEN')
  await code('/reset-password', { ...reset, token: old }, 400, 'INVALID_TOKEN')
  assert.equal(await session(), null)
  await pending.code(factor + 'verify-backup-code', { code: setup.backupCodes[0] }, 401, 'INVALID_TWO_FACTOR_COOKIE')
  await code('/sign-in/email', credentials, 401, 'INVALID_EMAIL_OR_PASSWORD')
  assert.deepEqual(await send('/sign-in/email', { email, password: newPassword }), { twoFactorRedirect: true })
  assert.equal(await session(), null)
  await send(factor + 'verify-backup-code', { code: setup.backupCodes[0] })
  assert.equal((await session()).user.twoFactorEnabled, true)
})

test('restart persists verified accounts on disk and closes both listeners', async t => {
  const dir = await mkdtemp(join(tmpdir(), 'account-test-'))
  const options = { databasePath: join(dir, 'accounts.sqlite'), secret: randomBytes(48).toString('base64') }
  try {
    const original = await fixture(t, options)
    await verified(original)
    await original.close()
    await original.close()
    const reopened = await fixture(t, options)
    assert.equal((await client(reopened).login()).user.name, name)
    await reopened.close()
  } finally {
    await rm(dir, { recursive: true, force: true })
  }
})

test('static entry, same-origin requests, explicit API, bounded mail', async t => {
  const service = await fixture(t)
  const entry = await fetch(service.origin)
  assert.equal(entry.status, 200)
  assert.ok(entry.headers.get('content-security-policy')?.includes("connect-src 'self'"))
  assert.equal(entry.headers.get('referrer-policy'), 'no-referrer')
  const request = client(service)
  await client(service, { origin: 'https://other.invalid' }).code('/sign-up/email', {}, 403, 'FORBIDDEN')
  await request.code('/two-factor/get-totp-uri', {}, 404, 'NOT_FOUND')
  await request.code('/sign-in/email', { ...credentials, rememberMe: true }, 400, 'INVALID_INPUT')
  for (let i = 0; i < 12; i++) await request.send('/request-password-reset', { email })
  await request.code('/request-password-reset', { email }, 429, 'TOO_MANY_REQUESTS')
})

test('owner configuration requires HTTPS, private database path and authenticated TLS mail', () => {
  const options = {
    ACCOUNT_ORIGIN: 'https://account.example.invalid',
    ACCOUNT_DATABASE: join(tmpdir(), 'accounts.sqlite'),
    ACCOUNT_SECRET: randomBytes(48).toString('base64'),
    SMTP_HOST: 'mail.example.invalid', SMTP_FROM: 'sender@example.invalid',
    SMTP_USER: 'sender@example.invalid', SMTP_PASSWORD: randomUUID(),
  }
  const config = configuration(options)
  assert.ok(config.smtp.secure && config.smtp.tls.rejectUnauthorized && config.smtp.port === 465)
  for (const invalid of [{ ACCOUNT_ORIGIN: 'http://example.invalid' }, { ACCOUNT_SECRET: 'short' },
    { SMTP_PASSWORD: '' }, { ACCOUNT_DATABASE: 'relative.sqlite' }]) {
    assert.throws(() => configuration({ ...options, ...invalid }))
  }
})

test('expired mail and incomplete enrollment require restarting the corresponding flow', async t => {
  const service = await fixture(t)
  const { send, login, code, session } = client(service)
  t.mock.timers.enable({ apis: ['Date'], now: Date.now() })
  await send('/sign-up/email', { ...credentials, name })
  const expired = await token(service, 'verify')
  t.mock.timers.tick(3601000)
  await code('/verify-email', { token: expired }, 401, 'TOKEN_EXPIRED')
  await send('/send-verification-email', { email })
  await send('/verify-email', { token: await token(service, 'verify') })
  const userId = (await login()).user.id
  const setup = await send(factor + 'enable', { userId, password })
  await send('/request-password-reset', { email })
  const reset = await token(service, 'reset')
  t.mock.timers.tick(901000)
  await code(factor + 'verify-totp', { userId, code: await currentCode(setup.totpURI) }, 401, 'ENROLLMENT_EXPIRED')
  assert.equal((await session()).user.twoFactorEnabled, false)
  await code('/reset-password', { token: reset, newPassword: randomUUID() }, 400, 'INVALID_TOKEN')
  t.mock.timers.tick(86400000)
  assert.equal(await session(), null)
})

test('concurrent redemption of one reset link succeeds once', async t => {
  const service = await fixture(t)
  const { send } = await verified(service)
  await send('/request-password-reset', { email })
  const grant = await token(service, 'reset')
  const results = await Promise.all([0, 1].map(() => fetch(service.origin + '/api/auth/reset-password', {
    method: 'POST',
    headers: { origin: service.origin, 'content-type': 'application/json' },
    body: JSON.stringify({ token: grant, newPassword: randomUUID() }),
  })))
  assert.deepEqual(results.map(r => r.status).sort(), [200, 400])
})

test('mail failure closes delivery routes temporarily without logging recipient or link', { timeout: 10000 }, async t => {
  const service = await fixture(t, { rejectMail: true })
  const { send, code, session } = client(service)
  const warning = Promise.withResolvers<unknown[]>()
  t.mock.method(console, 'warn', (...args: unknown[]) => warning.resolve(args))
  await send('/sign-up/email', { ...credentials, name })
  const args = await warning.promise
  assert.ok(args.length === 1 && args[0] === 'Account email delivery failed. Check SMTP configuration and availability.')
  await code('/request-password-reset', { email: 'unknown@example.invalid' }, 503, 'SERVICE_UNAVAILABLE')
  assert.equal(await session(), null)
})

test('normal entry fails closed without owner configuration', () => {
  const child = spawnSync(process.execPath, ['server.ts'], { env: {}, encoding: 'utf8', timeout: 5000 })
  assert.equal(child.status, 1)
  assert.ok(child.stderr.includes('Unable to start.'))
})

test('request limits preserve availability after oversized bodies and malformed JSON', async t => {
  const service = await fixture(t)
  for (const body of ['{', JSON.stringify({ data: 'x'.repeat(8192) })]) {
    const response = await fetch(service.origin + '/api/auth/sign-up/email', {
      method: 'POST',
      headers: { origin: service.origin, 'content-type': 'application/json' },
      body,
    })
    assert.equal(response.status, 400)
  }
  assert.equal(await client(service).session(), null)
})
