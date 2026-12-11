import { createHmac } from 'node:crypto'
import { betterAuth } from 'better-auth'
import { applySetCookies } from 'better-auth/cookies'
import { getMigrations } from 'better-auth/db/migration'
import { twoFactor } from 'better-auth/plugins'
import { z } from 'zod'

const email = z.email().max(254).toLowerCase()
const name = z.string().trim().min(1).max(64).regex(/^[^\p{Cc}]+$/u)
const password = z.string().min(1).max(128)
const newPassword = password.min(12)
const token = z.string().min(1).max(2048)
const userId = z.string().min(1).max(128)

// Only expose the operations and inputs the player uses. In particular no callback
// URLs, trust-device option, provider linking, OTP dispatch or secret retrieval.
const actions = new Map([
  ['/sign-up/email', ['signUpEmail', { email, name, password: newPassword }]],
  ['/send-verification-email', ['sendVerificationEmail', { email }]],
  ['/verify-email', ['verifyEmail', { token }]],
  ['/request-password-reset', ['requestPasswordReset', { email }]],
  ['/reset-password', ['resetPassword', { token, newPassword }]],
  ['/sign-in/email', ['signInEmail', { email, password, rememberMe: z.literal(false).optional() }]],
  ['/sign-out', ['signOut', { userId }]],
  ['/update-user', ['updateUser', { userId, name }]],
  ['/two-factor/enable', ['enableTwoFactor', { userId, password }]],
  ['/two-factor/verify-totp', ['verifyTOTP', { userId: userId.optional(), code: z.string().regex(/^[0-9]{6}$/) }]],
  ['/two-factor/verify-backup-code', ['verifyBackupCode', { code: z.string().min(1).max(64) }]],
  ['/two-factor/generate-backup-codes', ['generateBackupCodes', { userId, password }]],
  ['/two-factor/disable', ['disableTwoFactor', { userId, password }]],
])
export const mailActions = new Set(['/sign-up/email', '/send-verification-email', '/request-password-reset'])

const success = (data, cookies = []) => ({ status: 200, data, cookies })
export const failure = (status, code) => ({ status, data: { code } })

function profile({ user, session }) {
  const { id, name, email, emailVerified, twoFactorEnabled } = user
  return {
    user: { id, name, email, emailVerified, twoFactorEnabled: !!twoFactorEnabled },
    expiresAt: session.expiresAt,
  }
}

export async function createAccounts({ database, origin, secret, mail }) {
  const options = {
    database,
    secret,
    baseURL: origin,
    appName: 'Stream IO',
    trustedOrigins: [origin],
    telemetry: { enabled: false },
    logger: { disabled: true },
    advanced: {
      cookiePrefix: 'stream-io',
      useSecureCookies: origin.startsWith('https:'),
      defaultCookieAttributes: { httpOnly: true, sameSite: 'strict' },
      ipAddress: { disableIpTracking: true },
    },
    session: { expiresIn: 86400, disableSessionRefresh: true },
    verification: { storeIdentifier: 'hashed' },
    emailAndPassword: {
      enabled: true,
      minPasswordLength: 12,
      maxPasswordLength: 128,
      requireEmailVerification: true,
      autoSignIn: false,
      revokeSessionsOnPasswordReset: true,
      resetPasswordTokenExpiresIn: 900,
      sendResetPassword: mail('reset'),
      onPasswordReset: async ({ user }) => revokeChallenges(user.id),
    },
    emailVerification: {
      autoSignInAfterVerification: false,
      sendOnSignUp: true,
      sendOnSignIn: false,
      expiresIn: 3600,
      sendVerificationEmail: mail('verify'),
    },
    plugins: [twoFactor({ twoFactorCookieMaxAge: 300 })],
  }
  const migrations = await getMigrations(options)
  await migrations.runMigrations()
  const { api } = betterAuth(options)

  // Keep the initiating session for incomplete enrollment. The plugin rotates
  // sessions on confirmation and sign-out deletes them, expiring this binding.
  database.exec(`
    CREATE TABLE IF NOT EXISTS enrollment (
      userId TEXT PRIMARY KEY REFERENCES user(id) ON DELETE CASCADE,
      sessionId TEXT NOT NULL REFERENCES session(id) ON DELETE CASCADE,
      untilMs INTEGER NOT NULL
    );
    CREATE TABLE IF NOT EXISTS usedTotp (
      digest TEXT PRIMARY KEY, untilMs INTEGER NOT NULL
    );
  `)

  function prune() {
    const now = Date.now()
    database.prepare('DELETE FROM usedTotp WHERE untilMs <= ?').run(now)
    database.prepare('DELETE FROM enrollment WHERE untilMs <= ?').run(now)
    database.exec(`
      DELETE FROM session WHERE datetime(expiresAt) <= datetime('now');
      DELETE FROM verification WHERE datetime(expiresAt) <= datetime('now');
      DELETE FROM twoFactor WHERE verified = 0 AND userId NOT IN (SELECT userId FROM enrollment);
      DELETE FROM user WHERE emailVerified = 0 AND datetime(createdAt) < datetime('now', '-7 days');
    `)
  }

  function revokeChallenges(id) {
    // All outstanding reset grants and sign-in challenges reference the user ID.
    database.prepare('DELETE FROM verification WHERE value = ?').run(id)
  }

  function useOnce(id, code) {
    // The plugin verifies the TOTP. Retain only a keyed replay marker through
    // its full three-step clock-skew window, including across service restarts.
    const digest = createHmac('sha256', secret).update(`used-totp:${id}:${code}`).digest('hex')
    return database.prepare('INSERT OR IGNORE INTO usedTotp VALUES (?, ?)').run(digest, Date.now() + 90000).changes
  }

  return async function accountRequest(path, input, cookie) {
    prune()
    const headers = new Headers({ cookie: cookie ?? '', origin })
    if (path === '/get-session') {
      const session = await api.getSession({ headers })
      return success(session && profile(session))
    }
    const action = actions.get(path)
    if (!action) return failure(404, 'NOT_FOUND')
    const [method, fields] = action
    const parsed = z.strictObject(fields).safeParse(input)
    if (!parsed.success) {
      return failure(400, parsed.error.issues[0]?.path[0] === 'email' ? 'INVALID_EMAIL' : 'INVALID_INPUT')
    }

    const { userId: expected, ...body } = parsed.data
    const active = await api.getSession({ headers })
    if (expected && active?.user.id !== expected) return failure(401, 'UNAUTHORIZED')
    if (method === 'verifyTOTP' || method === 'verifyBackupCode') {
      // Distinguish sign-in from setup, even when another tab changed accounts.
      if (active && !expected) return failure(401, 'UNAUTHORIZED')
      if (active && !database.prepare('SELECT 1 FROM enrollment WHERE sessionId = ?').get(active.session.id)) {
        return failure(401, 'ENROLLMENT_EXPIRED')
      }
    }
    if (method === 'signInEmail') body.rememberMe = false
    if (mailActions.has(path)) headers.delete('cookie')

    const params = method === 'verifyEmail' ? { query: body } : { body }
    const response = await api[method]({ headers, ...params, asResponse: true })
    const data = await response.json()
    const cookies = response.headers.getSetCookie()
    if (!response.ok) {
      if (response.status >= 500) return failure(503, 'SERVICE_UNAVAILABLE')
      return { ...failure(response.status, data.code ?? 'INVALID_INPUT'), cookies }
    }

    if (method === 'enableTwoFactor') {
      database.prepare('INSERT OR REPLACE INTO enrollment VALUES (?, ?, ?)')
        .run(expected, active.session.id, Date.now() + 600000)
      return success({ totpURI: data.totpURI, backupCodes: data.backupCodes })
    }
    if (method === 'generateBackupCodes') return success({ backupCodes: data.backupCodes })
    if (method === 'signOut' && await api.getSession({ headers })) return failure(503, 'SERVICE_UNAVAILABLE')

    // Use the rotated cookie for the authoritative profile. Never forward the
    // underlying session token, provider data or user-supplied redirects in JSON.
    if (method === 'signInEmail' && active) {
      database.prepare('DELETE FROM session WHERE id = ?').run(active.session.id)
    }
    if (data.twoFactorRedirect) return success({ twoFactorRedirect: true }, cookies)
    if (['signInEmail', 'verifyTOTP', 'verifyBackupCode', 'disableTwoFactor'].includes(method)) {
      applySetCookies(headers, cookies)
      const session = await api.getSession({ headers })
      if (!session) return failure(503, 'SERVICE_UNAVAILABLE')
      const id = session.user.id
      if (method === 'verifyTOTP' && !useOnce(id, body.code)) {
        database.prepare('DELETE FROM session WHERE id = ?').run(session.session.id)
        return failure(401, 'INVALID_TWO_FACTOR_COOKIE')
      }
      if (expected) {
        revokeChallenges(id)
        database.prepare('DELETE FROM session WHERE userId = ? AND id != ?').run(id, session.session.id)
      }
      if (method !== 'disableTwoFactor') return success(profile(session), cookies)
    }
    return success({ status: true }, cookies)
  }
}
