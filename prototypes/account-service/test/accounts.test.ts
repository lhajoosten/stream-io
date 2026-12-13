import { strict as assert } from 'node:assert'
import { randomBytes, randomUUID } from 'node:crypto'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { fileURLToPath } from 'node:url'
import { applySetCookies } from 'better-auth/cookies'
import { afterEach, test, vi, type TestContext } from 'vitest'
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
  t.onTestFinished(instance.close)
  return instance
}

function client({ origin }: Fixture) {
  const headers = new Headers({ origin, 'content-type': 'application/json' })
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

afterEach(() => {
  vi.useRealTimers()
  vi.restoreAllMocks()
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
  vi.useFakeTimers({ toFake: ['Date'] })
  await send('/sign-up/email', { ...credentials, name })
  const expired = await token(service, 'verify')
  vi.setSystemTime(Date.now() + 3601000)
  await code('/verify-email', { token: expired }, 401, 'TOKEN_EXPIRED')
  await send('/send-verification-email', { email })
  await send('/verify-email', { token: await token(service, 'verify') })
  const userId = (await login()).user.id
  const setup = await send(factor + 'enable', { userId, password })
  await send('/request-password-reset', { email })
  const reset = await token(service, 'reset')
  vi.setSystemTime(Date.now() + 901000)
  await code(factor + 'verify-totp', { userId, code: await currentCode(setup.totpURI) }, 401, 'ENROLLMENT_EXPIRED')
  assert.equal((await session()).user.twoFactorEnabled, false)
  await code('/reset-password', { token: reset, newPassword: randomUUID() }, 400, 'INVALID_TOKEN')
  vi.setSystemTime(Date.now() + 86400000)
  assert.equal(await session(), null)
})

test('mail failure closes delivery routes temporarily without logging recipient or link', { timeout: 10000 }, async t => {
  const service = await fixture(t, { rejectMail: true })
  const { send, code, session } = client(service)
  const warning = Promise.withResolvers<unknown[]>()
  vi.spyOn(console, 'warn').mockImplementation((...args: unknown[]) => warning.resolve(args))
  await send('/sign-up/email', { ...credentials, name })
  const args = await warning.promise
  assert.ok(args.length === 1 && args[0] === 'Account email delivery failed. Check SMTP configuration and availability.')
  await code('/request-password-reset', { email: 'unknown@example.invalid' }, 503, 'SERVICE_UNAVAILABLE')
  assert.equal(await session(), null)
})
