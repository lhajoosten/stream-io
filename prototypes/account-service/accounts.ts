import { createHmac } from 'node:crypto'
import type { DatabaseSync } from 'node:sqlite'
import { betterAuth, type BetterAuthOptions, type Session, type User } from 'better-auth'
import { applySetCookies } from 'better-auth/cookies'
import { getMigrations } from 'better-auth/db/migration'
import { twoFactor } from 'better-auth/plugins'
import { z } from 'zod'
import type { createMail } from './mail.ts'

const email = z.email().max(254).toLowerCase()
const name = z.string().trim().min(1).max(64).regex(/^[^\p{Cc}]+$/u)
const password = z.string().min(1).max(128)
const newPassword = password.min(12)
const token = z.string().min(1).max(2048)
const userId = z.string().min(1).max(128)

// Only expose the operations and inputs the player uses. In particular no callback
// URLs, trust-device option, provider linking, OTP dispatch or secret retrieval.
const routes = [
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
] as const
const actions = new Map<string, (typeof routes)[number][1]>(routes)
export const mailActions = new Set(['/sign-up/email', '/send-verification-email', '/request-password-reset'])

export interface AccountResponse {
  status: number
  data: unknown
  cookies?: string[]
}

interface AccountOptions {
  database: DatabaseSync
  origin: string
  secret: string
  mail: ReturnType<typeof createMail>['mail']
}

interface ProfileSession {
  user: Pick<User, 'id' | 'name' | 'email' | 'emailVerified'> & { twoFactorEnabled?: boolean | null }
  session: Pick<Session, 'expiresAt'>
}

interface ActionInput {
  [field: string]: unknown
  userId?: string
  rememberMe?: false
  code?: string
}

type EndpointInput = { headers: Headers; asResponse: true } & (
  { query: ActionInput } | { body: ActionInput }
)

interface EndpointData {
  code?: string
  totpURI?: string
  backupCodes?: string[]
  twoFactorRedirect?: boolean
}

const success = (data: unknown, cookies: string[] = []): AccountResponse => ({ status: 200, data, cookies })
export const failure = (status: number, code: string): AccountResponse => ({ status, data: { code } })

function profile({ user, session }: ProfileSession) {
  const { id, name, email, emailVerified, twoFactorEnabled } = user
  return {
    user: { id, name, email, emailVerified, twoFactorEnabled: !!twoFactorEnabled },
    expiresAt: session.expiresAt,
  }
}

export async function createAccounts({ database, origin, secret, mail }: AccountOptions) {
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
  } satisfies BetterAuthOptions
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

  function revokeChallenges(id: string) {
    // All outstanding reset grants and sign-in challenges reference the user ID.
    database.prepare('DELETE FROM verification WHERE value = ?').run(id)
  }

  function useOnce(id: string, code: string) {
    // The plugin verifies the TOTP. Retain only a keyed replay marker through
    // its full three-step clock-skew window, including across service restarts.
    const digest = createHmac('sha256', secret).update(`used-totp:${id}:${code}`).digest('hex')
    return database.prepare('INSERT OR IGNORE INTO usedTotp VALUES (?, ?)').run(digest, Date.now() + 90000).changes
  }

  type ActionMethod = (typeof routes)[number][1][0]
  type ActiveSession = Awaited<ReturnType<typeof api.getSession>>
  interface ActionResult {
    method: ActionMethod
    expected?: string
    active: ActiveSession
    body: ActionInput
    data: EndpointData
    cookies: string[]
    headers: Headers
  }

  function authorizeAction(method: ActionMethod, expected: string | undefined, active: ActiveSession): AccountResponse | undefined {
    if (expected && active?.user.id !== expected) return failure(401, 'UNAUTHORIZED')
    if (method === 'verifyTOTP' || method === 'verifyBackupCode') {
      // Distinguish sign-in from setup, even when another tab changed accounts.
      if (active && !expected) return failure(401, 'UNAUTHORIZED')
      if (active && !database.prepare('SELECT 1 FROM enrollment WHERE sessionId = ?').get(active.session.id)) {
        return failure(401, 'ENROLLMENT_EXPIRED')
      }
    }
  }

  function endpointFailure(response: Response, data: EndpointData, cookies: string[]): AccountResponse {
    if (response.status >= 500) return failure(503, 'SERVICE_UNAVAILABLE')
    return { ...failure(response.status, data.code ?? 'INVALID_INPUT'), cookies }
  }

  function invalidInput(path: PropertyKey | undefined): AccountResponse {
    return failure(400, path === 'email' ? 'INVALID_EMAIL' : 'INVALID_INPUT')
  }

  async function finishSession({ method, expected, body, cookies, headers }: ActionResult): Promise<AccountResponse> {
    applySetCookies(headers, cookies)
    const session = await api.getSession({ headers })
    if (!session) return failure(503, 'SERVICE_UNAVAILABLE')
    const id = session.user.id
    if (method === 'verifyTOTP' && (!body.code || !useOnce(id, body.code))) {
      database.prepare('DELETE FROM session WHERE id = ?').run(session.session.id)
      return failure(401, 'INVALID_TWO_FACTOR_COOKIE')
    }
    if (expected) {
      revokeChallenges(id)
      database.prepare('DELETE FROM session WHERE userId = ? AND id != ?').run(id, session.session.id)
    }
    if (method !== 'disableTwoFactor') return success(profile(session), cookies)
    return success({ status: true }, cookies)
  }

  async function finishAction(result: ActionResult): Promise<AccountResponse> {
    const { method, expected, active, data, cookies, headers } = result
    if (method === 'enableTwoFactor') {
      if (!expected || !active) return failure(401, 'UNAUTHORIZED')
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
      return finishSession(result)
    }
    return success({ status: true }, cookies)
  }

  return async function accountRequest(path: string, input: unknown, cookie?: string): Promise<AccountResponse> {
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
      return invalidInput(parsed.error.issues[0]?.path[0])
    }

    const { userId: expected, ...body }: ActionInput = parsed.data
    const active = await api.getSession({ headers })
    const denied = authorizeAction(method, expected, active)
    if (denied) return denied
    if (method === 'signInEmail') body.rememberMe = false
    if (mailActions.has(path)) headers.delete('cookie')

    const params = method === 'verifyEmail' ? { query: body } : { body }
    // The route table supplies the input schema for the selected endpoint.
    // TypeScript cannot preserve that relation across this dynamic lookup.
    const endpoint = api[method] as (input: EndpointInput) => Promise<Response>
    const response = await endpoint.call(api, { headers, ...params, asResponse: true })
    const data: EndpointData = await response.json()
    const cookies = response.headers.getSetCookie()
    if (!response.ok) return endpointFailure(response, data, cookies)

    return finishAction({ method, expected, active, body, data, cookies, headers })
  }
}
