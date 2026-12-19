export type Profile = {
  id: string;
  email: string;
  name: string;
  emailVerified: boolean;
  twoFactorEnabled: boolean;
};

export type Session = { user: Profile; expiresAt: string };
export type Setup = { totpURI: string; backupCodes: string[] };

const messages: Record<string, string> = {
  INVALID_NAME: "Enter a display name.",
  SHORT_PASSWORD: "Use at least 12 characters for your new password.",
  PASSWORD_MISMATCH: "The passwords don’t match. Enter the same password in both fields.",
  CODE_LENGTH: "Enter all six digits from your app.",
  MISSING_BACKUP_CODE: "Enter an unused recovery code, including the hyphen.",
  INVALID_EMAIL_OR_PASSWORD: "Check your email address and password, then try again.",
  INVALID_EMAIL: "Enter a valid email address.",
  INVALID_INPUT: "Check the details you entered and try again.",
  INVALID_PASSWORD: "That password didn’t match. Try again.",
  INVALID_CODE: "That code is incorrect, expired or already used. Try the next code from your app.",
  INVALID_BACKUP_CODE: "That recovery code is incorrect or already used. Try another code.",
  ACCOUNT_TEMPORARILY_LOCKED: "Too many attempts. Wait a few minutes before signing in again.",
  TOO_MANY_REQUESTS: "Too many attempts. Wait a few minutes and try again.",
  INVALID_TWO_FACTOR_COOKIE: "Verification expired. Go back to sign in again.",
  UNAUTHORIZED: "Your session changed or expired. Go back to sign in again.",
  ENROLLMENT_EXPIRED: "Setup expired. Cancel and restart setup in Security.",
  TOO_MANY_ATTEMPTS_REQUEST_NEW_CODE: "Too many attempts. Go back to sign in again.",
  NO_SESSION: "No active session in this browser. Sign in with your email and password.",
};

export class AccountError extends Error {
  constructor(public code: string) {
    super(Object.hasOwn(messages, code) ? messages[code] : "Account service unavailable. Try again later.");
  }
}

function unavailable(): never {
  throw new AccountError("SERVICE_UNAVAILABLE");
}

// The service owns authentication and its HttpOnly cookie. Never persist response
// data, surface arbitrary server text, follow redirects or put inputs in URLs.
async function request(path: string, signal: AbortSignal, body?: Record<string, string | boolean>) {
  const response = await fetch("/api/auth/" + path, {
    method: body ? "POST" : "GET",
    credentials: "same-origin",
    mode: "same-origin",
    redirect: "error",
    cache: "no-store",
    referrerPolicy: "same-origin",
    headers: body && { "Content-Type": "application/json" },
    body: JSON.stringify(body),
    signal: AbortSignal.any([signal, AbortSignal.timeout(15_000)]),
  });
  const result = await response.json();
  if (signal.aborted) throw signal.reason;
  if (!response.ok) throw new AccountError(result?.code);
  return result;
}

function profileFields(user: unknown) {
  if (
    !user ||
    typeof user !== "object" ||
    !("id" in user) ||
    !("name" in user) ||
    !("email" in user) ||
    !("emailVerified" in user) ||
    !("twoFactorEnabled" in user)
  )
    return unavailable();
  return user;
}

function readProfile(value: unknown): Profile {
  const { id, name, email, emailVerified, twoFactorEnabled } = profileFields(value);
  if (
    typeof id !== "string" ||
    !id ||
    typeof name !== "string" ||
    typeof email !== "string" ||
    typeof emailVerified !== "boolean" ||
    typeof twoFactorEnabled !== "boolean"
  )
    return unavailable();
  return { id, name, email, emailVerified, twoFactorEnabled };
}

function readSession(result: unknown): Session {
  if (!result || typeof result !== "object" || !("user" in result) || !("expiresAt" in result))
    return unavailable();
  const { user, expiresAt } = result;
  if (typeof expiresAt !== "string" || !(Date.parse(expiresAt) > Date.now())) return unavailable();
  return { expiresAt, user: readProfile(user) };
}

function readCodes(result: unknown): string[] {
  if (!result || typeof result !== "object" || !("backupCodes" in result)) return unavailable();
  const codes = result.backupCodes;
  if (
    !Array.isArray(codes) ||
    !codes.length ||
    codes.length > 32 ||
    !codes.every((code) => typeof code === "string" && code.length > 0 && code.length <= 64)
  )
    return unavailable();
  return codes;
}

export async function restore(signal: AbortSignal) {
  const result = await request("get-session", signal);
  if (!result) throw new AccountError("NO_SESSION");
  return readSession(result);
}

export async function signIn(signal: AbortSignal, email: string, password: string) {
  const result = await request("sign-in/email", signal, { email, password, rememberMe: false });
  return result?.twoFactorRedirect === true ? null : readSession(result);
}

export async function verifyCode(signal: AbortSignal, code: string, recovery: boolean, userId?: string) {
  const path = recovery ? "two-factor/verify-backup-code" : "two-factor/verify-totp";
  const result = readSession(await request(path, signal, userId ? { code, userId } : { code }));
  if (userId && (result.user.id !== userId || !result.user.twoFactorEnabled)) return unavailable();
  return result;
}

export async function enable(signal: AbortSignal, userId: string, password: string): Promise<Setup> {
  const result = await request("two-factor/enable", signal, { userId, password });
  const totpURI = result?.totpURI;
  if (
    typeof totpURI !== "string" ||
    totpURI.length > 1400 ||
    !totpURI.startsWith("otpauth://totp/") ||
    !new URL(totpURI).searchParams.get("secret")
  )
    return unavailable();
  return { totpURI, backupCodes: readCodes(result) };
}

export async function replaceCodes(signal: AbortSignal, userId: string, password: string) {
  return readCodes(await request("two-factor/generate-backup-codes", signal, { userId, password }));
}

export async function submit(
  path:
    | "sign-up/email"
    | "sign-out"
    | "verify-email"
    | "send-verification-email"
    | "request-password-reset"
    | "reset-password"
    | "two-factor/disable"
    | "update-user",
  signal: AbortSignal,
  fields: Record<string, string>,
) {
  if ((await request(path, signal, fields))?.status !== true) unavailable();
}
