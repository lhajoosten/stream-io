import { randomUUID } from "node:crypto";
import { expect, test as base, type Locator, type Page, type Route, type Request } from "@playwright/test";

const email = "sample@example.test";
const name = "Sample Player";
const password = randomUUID();
const userId = randomUUID();
const user = { id: userId, email, name, emailVerified: true, twoFactorEnabled: false };
const expiresAt = new Date(Date.now() + 3_600_000).toISOString();
const signedIn = { user, expiresAt };
const protectedSession = { user: { ...user, twoFactorEnabled: true }, expiresAt };
const login = { email, password, rememberMe: false };

type Call = { path: string; fields?: object; response?: object; code?: string };
const test = base.extend<{ mock: (call: Call) => void }>({
  // Keep the request and storage guards active even for tests without a queued API call.
  mock: [
    async ({ page, baseURL }, provide) => {
      const queue: Call[] = [];
      const errors: string[] = [];
      await page.route("**/*", (route) => handleRequest(route, baseURL, queue, errors));
      await provide((call) => queue.push(call));
      expect(errors).toEqual([]);
      expect(queue.length).toBe(0);
      const persisted = await page.evaluate(() => JSON.stringify([localStorage, sessionStorage]));
      expect([name, email, password, userId].some((value) => persisted.includes(value))).toBe(false);
    },
    { auto: true },
  ],
});

function matchesRequest(request: Request, fields: object | undefined) {
  const body = request.postData() && request.postDataJSON();
  return fields
    ? request.method() === "POST" &&
        !!body &&
        Object.keys(body).length === Object.keys(fields).length &&
        Object.entries(fields).every(([key, value]) => body[key] === value)
    : request.method() === "GET";
}

async function handleRequest(route: Route, baseURL: string | undefined, queue: Call[], errors: string[]) {
  const request = route.request();
  const url = new URL(request.url());
  if (url.origin !== baseURL) {
    errors.push("unexpected external request");
    return route.abort();
  }
  if (!url.pathname.startsWith("/api/")) return route.continue();
  const next = queue.shift();
  if (!next || url.pathname !== "/api/auth/" + next.path || url.search) {
    errors.push("unexpected account request");
    return route.abort();
  }
  if (!matchesRequest(request, next.fields)) errors.push("incorrect request for " + next.path);
  if (next.code === "OFFLINE") return route.abort();
  return route.fulfill({
    status: next.code ? 400 : 200,
    json: next.code ? { code: next.code } : (next.response ?? { status: true }),
  });
}

function button(page: Page, name: string) {
  return page.getByRole("button", { name, exact: true });
}

async function go(page: Page, ...steps: string[]) {
  for (const step of steps) await button(page, step).click();
}

function tab(page: Page, name: string) {
  return page.getByRole("tab", { name, exact: true });
}

function field(page: Page, name: string) {
  return page.getByLabel(name, { exact: true });
}

async function credentials(page: Page) {
  await field(page, "Email address").fill(email);
  await field(page, "Password").fill(password);
}

async function noOverflow(page: Page) {
  expect(await page.evaluate(() => document.documentElement.scrollWidth <= window.innerWidth)).toBe(true);
}

const invalidOtp = "That code is incorrect, expired or already used. Try the next code from your app.";
const invalidBackup = "That recovery code is incorrect or already used. Try another code.";

async function watchRetries(page: Page) {
  const live = page.locator("form [aria-live]");
  await expect(live).toHaveAttribute("aria-live", "polite");
  await expect(live).toHaveAttribute("aria-atomic", "true");
  await expect(live).toBeEmpty();
  const original = await live.elementHandle();
  let attempt = 0;
  return async (input: Locator, detail: string) => {
    const message = `Attempt ${++attempt}. ${detail}`;
    await expect(live).toHaveText(message);
    expect(await live.evaluate((node, initial) => node === initial, original)).toBe(true);
    await expectRetry(input, message);
  };
}

async function expectRetry(input: Locator, message: string) {
  const page = input.page();
  await expect(input).toHaveAttribute("aria-invalid", "true");
  await expect(input).toBeFocused();
  await expect(input).toBeInViewport({ ratio: 1 });
  expect((await input.inputValue()) === "").toBe(true);
  const hint = page.getByText(message, { exact: true });
  await expect(hint).toBeInViewport({ ratio: 0.99 });
  await expect(input).toHaveAttribute("aria-details", /.+/);
  expect(await input.getAttribute("aria-details")).toBe(await hint.getAttribute("id"));
  await expect(input).not.toHaveAttribute("aria-errormessage");
  await expect(input).toHaveAccessibleDescription("");
  await expect(page.getByRole("alert")).toHaveCount(0);
  await expect(page.getByRole("status")).toHaveCount(0);

  // The live message should not compete with the initial focus announcement.
  await page.keyboard.press("Tab");
  await page.keyboard.press("Shift+Tab");
  await expect(input).toBeFocused();
  await expect(input).not.toHaveAttribute("aria-details");
  await expect(input).toHaveAccessibleDescription(message);

  // Inspect only the empty retry field, never capture the page's accessibility tree.
  const session = await page.context().newCDPSession(page);
  try {
    const { root } = await session.send("DOM.getDocument", { depth: 0 });
    const { nodeId } = await session.send("DOM.querySelector", {
      nodeId: root.nodeId,
      selector: "input:focus",
    });
    const {
      nodes: [node],
    } = await session.send("Accessibility.getPartialAXTree", { nodeId, fetchRelatives: false });
    expect(node?.description?.value).toBe(message);
    const property = (name: string) => node?.properties?.find((item) => item.name === name)?.value;
    expect(property("invalid")?.value).toBe("true");
    expect(property("describedby")?.relatedNodes?.map((item) => item.idref)).toEqual([
      await input.getAttribute("aria-describedby"),
    ]);
  } finally {
    await session.detach();
  }
}

async function expectClear(input: Locator) {
  await expect(input).not.toHaveAttribute("aria-invalid");
  await expect(input).not.toHaveAttribute("aria-details");
  await expect(input).not.toHaveAttribute("aria-describedby");
  await expect(input).toHaveAccessibleDescription("");
  await expect(input.page().locator("form [aria-live]")).toBeEmpty();
}

test("signed-out account settings stay available offline with keyboard and narrow layouts", async ({
  page,
}) => {
  await page.setViewportSize({ width: 1366, height: 768 });
  await page.goto("/");
  await expect(button(page, "Account settings")).toBeInViewport({ ratio: 1 });
  const widths = await page
    .locator(".account-page > *")
    .evaluateAll((els) => els.map((el) => el.getBoundingClientRect().width));
  expect(Math.abs(widths[0]! - widths[1]!)).toBeLessThanOrEqual(1);
  await page.context().setOffline(true);
  await button(page, "Account settings").press("Enter");
  await expect(page.getByRole("heading", { name: "Account settings" })).toBeFocused();
  await expect(page.getByText("Signed out", { exact: true })).toBeVisible();
  await expect(page.getByRole("tab")).toHaveCount(2);
  await page.evaluate(() => {
    document.documentElement.style.zoom = "200%";
  });
  await tab(page, "Account").focus();
  await page.keyboard.press("ArrowDown");
  await expect(tab(page, "Security")).toBeFocused();
  await expect(tab(page, "Security")).toBeInViewport({ ratio: 1 });
  await expect(tab(page, "Security")).toHaveAttribute("aria-selected", "true");
  await page.keyboard.press("Home");
  await expect(tab(page, "Account")).toBeFocused();
  await page.evaluate(() => {
    document.documentElement.style.zoom = "100%";
  });
  await page.setViewportSize({ width: 320, height: 640 });
  for (const label of ["Security", "Account"]) {
    await field(page, "Account settings section").selectOption(label);
    await expect(page.getByRole("tabpanel", { name: label, exact: true })).toBeVisible();
    await noOverflow(page);
  }
  await expect(button(page, "Resume a session")).toBeVisible();
  await expect(
    page.getByRole("button", { name: /Pair a PC|Approve sharing|Connect to demo|Everyday play/ }),
  ).toHaveCount(0);
});

test("narrow registration validates input, supports resend and cancellation, and keeps account settings available during an outage", async ({
  page,
  mock,
}) => {
  await page.setViewportSize({ width: 320, height: 640 });
  await page.goto("/");
  await go(page, "Create an account");
  await noOverflow(page);
  await field(page, "Display name").fill(name);
  await field(page, "Email address").fill(email);
  await field(page, "Create password").fill("short");
  await go(page, "Create account");
  await expect(page.getByRole("alert")).toBeFocused();
  await field(page, "Create password").fill(password);
  mock({ path: "sign-up/email", fields: { name, email, password } });
  await go(page, "Create account");
  await expect(page.getByRole("heading", { name: "Check your email" })).toBeFocused();
  mock({ path: "send-verification-email", fields: { email } });
  await go(page, "Resend email");
  await expect(page.getByRole("status")).toContainText("new link");
  await go(page, "Back to sign in");
  await expect(field(page, "Password")).toBeEmpty();
  await credentials(page);
  mock({ path: "sign-in/email", fields: login, code: "EMAIL_NOT_VERIFIED" });
  await go(page, "Sign in", "Back to sign in");
  await credentials(page);
  mock({ path: "sign-in/email", fields: login, code: "OFFLINE" });
  await go(page, "Sign in");
  await expect(page.getByRole("alert")).toContainText("service unavailable");
  await noOverflow(page);
  await go(page, "Account settings");
  await expect(button(page, "Resume a session")).toBeVisible();
});

test("mail tokens are cleared before confirmation, expired links can be re-requested and reset requires matching passwords", async ({
  page,
  mock,
}) => {
  const token = randomUUID();
  await page.goto("/#verify=" + token);
  await expect(button(page, "Verify email")).toBeVisible();
  expect(await page.evaluate(() => !location.hash && !location.search)).toBe(true);
  mock({ path: "verify-email", fields: { token }, code: "TOKEN_EXPIRED" });
  await go(page, "Verify email");
  await expect(page.getByRole("heading")).toContainText("expired");
  await field(page, "Email address").fill(email);
  mock({ path: "send-verification-email", fields: { email } });
  await go(page, "Resend email");
  await expect(page.getByRole("status")).toBeVisible();
  await page.goto("/#reset=" + token);
  await expect(button(page, "Reset password")).toBeVisible();
  expect(await page.evaluate(() => !location.hash && !location.search)).toBe(true);
  await field(page, "New password").fill(password);
  await field(page, "Confirm password").fill(randomUUID());
  await go(page, "Reset password");
  await expect(page.getByRole("alert")).toContainText("don’t match");
  await field(page, "Confirm password").fill(password);
  mock({ path: "reset-password", fields: { token, newPassword: password }, code: "INVALID_TOKEN" });
  await go(page, "Reset password", "Request another link");
  await field(page, "Email address").fill(email);
  mock({ path: "request-password-reset", fields: { email } });
  await go(page, "Send reset link");
  await expect(page.getByRole("heading")).toContainText("Check your email");
  await go(page, "Back to sign in");
  await expect(field(page, "Password")).toBeEmpty();
});

test("expired authenticator and used recovery codes stay retryable, loss of both methods keeps sign-in blocked", async ({
  page,
  mock,
}) => {
  await page.goto("/");
  await credentials(page);
  mock({ path: "sign-in/email", fields: login, response: { twoFactorRedirect: true } });
  await go(page, "Sign in");
  const otp = page.getByRole("textbox", { name: "Authenticator code" });
  await expect(page.getByRole("heading", { name: "Two-factor verification" })).toBeFocused();
  await page.keyboard.press("Tab");
  await expect(otp).toBeFocused();
  const otpRetry = await watchRetries(page);
  for (let attempt = 0; attempt < 2; attempt++) {
    await page.keyboard.insertText("123 456");
    await expectClear(otp);
    mock({ path: "two-factor/verify-totp", fields: { code: "123456" }, code: "INVALID_CODE" });
    await page.keyboard.press("Enter");
    await otpRetry(otp, invalidOtp);
  }
  await page.keyboard.press("Tab");
  await page.keyboard.press("Tab");
  await expect(button(page, "Use a recovery code")).toBeFocused();
  await page.keyboard.press("Enter");
  const backup = field(page, "Recovery code");
  const backupRetry = await watchRetries(page);
  await expectClear(backup);
  await expect(page.getByText(invalidOtp)).toHaveCount(0);
  await backup.fill(" ");
  await backup.press("Enter");
  await backupRetry(backup, "Enter an unused recovery code, including the hyphen.");
  for (let attempt = 0; attempt < 2; attempt++) {
    const code = randomUUID().slice(0, 11);
    await page.keyboard.insertText(code);
    await expectClear(backup);
    mock({ path: "two-factor/verify-backup-code", fields: { code }, code: "INVALID_BACKUP_CODE" });
    await go(page, "Show recovery code", "Verify and sign in");
    await backupRetry(backup, invalidBackup);
    await expect(backup).toHaveAttribute("type", "password");
  }
  await go(page, "Use my authenticator");
  await expectClear(otp);
  await expect(page.getByText(invalidBackup)).toHaveCount(0);
  await go(page, "Use a recovery code", "I don’t have either method");
  await expect(page.getByRole("heading")).toHaveText("Sign-in is blocked");
  await go(page, "Account settings");
  await expect(page.getByText("Signed out", { exact: true })).toBeVisible();
});

test("code entry distinguishes a service outage from a rejected code and allows another attempt", async ({
  page,
  mock,
}) => {
  await page.goto("/");
  await credentials(page);
  mock({ path: "sign-in/email", fields: login, response: { twoFactorRedirect: true } });
  await go(page, "Sign in");
  const otp = page.getByRole("textbox", { name: "Authenticator code" });
  await page.emulateMedia({ forcedColors: "active" });
  await page.evaluate(() => {
    document.documentElement.style.zoom = "200%";
  });
  const otpRetry = await watchRetries(page);
  await otp.fill("12");
  await otp.press("Enter");
  await otpRetry(otp, "Enter all six digits from your app.");
  await noOverflow(page);
  await page.keyboard.insertText("654321");
  await expectClear(otp);
  await expect(page.getByText("Enter all six digits from your app.")).toHaveCount(0);
  const request = { path: "two-factor/verify-totp", fields: { code: "654321" } };
  mock({ ...request, code: "OFFLINE" });
  await page.keyboard.press("Enter");
  await expect(page.getByRole("alert")).toBeFocused();
  await expect(page.getByRole("alert")).toContainText("service unavailable");
  await expectClear(otp);
  mock({ ...request, response: protectedSession });
  await page.keyboard.press("Tab");
  await expect(button(page, "Verify and sign in")).toBeFocused();
  await page.keyboard.press("Enter");
  await expect(page.getByRole("heading", { name: "Account settings" })).toBeVisible();
});

test("profile failures and cancellation keep the previous name, and sign-out preserves browser appearance", async ({
  page,
  mock,
}) => {
  await page.goto("/");
  await page.getByRole("button", { name: /^Theme:/ }).click();
  await field(page, "Mint Breeze").press("Space");
  await page.keyboard.press("Escape");
  await go(page, "Account settings", "Sign in");
  await credentials(page);
  mock({ path: "sign-in/email", fields: login, response: signedIn });
  await go(page, "Sign in", "Edit name");
  await field(page, "Display name").fill("Changed");
  await go(page, "Cancel", "Edit name");
  await expect(field(page, "Display name")).toHaveValue(name);
  await field(page, "Display name").fill("Changed");
  mock({ path: "update-user", fields: { userId, name: "Changed" }, code: "OFFLINE" });
  await go(page, "Save changes");
  await expect(page.getByRole("alert")).toBeVisible();
  await go(page, "Cancel");
  await expect(page.getByText(name)).toHaveCount(2);
  await go(page, "Sign out", "Cancel");
  const before = await page.evaluate(() => JSON.stringify(localStorage));
  mock({ path: "sign-out", fields: { userId } });
  await go(page, "Sign out", "Sign out");
  await expect(page.getByText("Signed out", { exact: true })).toBeVisible();
  await expect(page.getByText(email)).toHaveCount(0);
  expect(await page.evaluate(() => JSON.stringify(localStorage))).toBe(before);
  await expect(page.getByRole("button", { name: "Theme: Mint Breeze" })).toBeVisible();
  await expect(button(page, "Resume a session")).toBeVisible();
});

test("two-factor setup, cancellation and sensitive changes require verification and one-time code acknowledgement", async ({
  page,
  mock,
}) => {
  await page.goto("/");
  await credentials(page);
  mock({ path: "sign-in/email", fields: login, response: signedIn });
  await go(page, "Sign in", "Manage");
  const secret = randomUUID().replaceAll("-", "");
  const backupCodes = Array.from({ length: 10 }, () => randomUUID().slice(0, 11));
  const setup = { totpURI: "otpauth://totp/local?secret=" + secret, backupCodes };
  const fields = { userId, password };
  async function begin() {
    await go(page, "Set up 2FA");
    await field(page, "Password").fill(password);
    mock({ path: "two-factor/enable", fields, response: setup });
    await go(page, "Continue");
    await expect(page.getByRole("img", { name: "Authenticator setup QR code" })).toBeVisible();
  }
  await begin();
  await go(page, "Cancel setup");
  await begin();
  await page.setViewportSize({ width: 320, height: 568 });
  await go(page, "Enter a setup key");
  await noOverflow(page);
  expect((await page.locator("code").textContent()) === secret).toBe(true);
  await go(page, "Continue");
  const otp = page.getByRole("textbox", { name: "Authenticator code" });
  const otpRetry = await watchRetries(page);
  for (let attempt = 0; attempt < 2; attempt++) {
    await otp.fill("123456");
    await expectClear(otp);
    mock({ path: "two-factor/verify-totp", fields: { userId, code: "123456" }, code: "INVALID_CODE" });
    await go(page, "Enable 2FA");
    await otpRetry(otp, invalidOtp);
  }
  await noOverflow(page);
  await page.keyboard.insertText("654321");
  await expectClear(otp);
  mock({ path: "two-factor/verify-totp", fields: { userId, code: "654321" }, response: protectedSession });
  await page.keyboard.press("Enter");
  await expect(button(page, "Finish")).toBeDisabled();
  await expect(page.locator("li code")).toHaveCount(10);
  await noOverflow(page);
  await page.getByRole("checkbox").check();
  await go(page, "Finish", "Return to Security");
  await expect(page.locator("li code")).toHaveCount(0);
  await go(page, "Replace codes", "Cancel", "Turn off", "Cancel");
  await go(page, "Replace codes");
  await field(page, "Password").fill(password);
  mock({ path: "two-factor/generate-backup-codes", fields, response: { backupCodes } });
  await go(page, "Replace codes");
  await page.getByRole("checkbox").check();
  await go(page, "Finish", "Turn off");
  await field(page, "Password").fill(password);
  mock({ path: "two-factor/disable", fields, code: "INVALID_PASSWORD" });
  await go(page, "Turn off 2FA");
  await expect(page.getByRole("alert")).toContainText("password");
  mock({ path: "two-factor/disable", fields });
  await go(page, "Turn off 2FA");
  await expect(button(page, "Set up 2FA")).toBeVisible();
  expect(
    await page
      .evaluate(() => JSON.stringify(localStorage) + JSON.stringify(sessionStorage))
      .then((storage) => [secret, ...backupCodes].some((value) => storage.includes(value))),
  ).toBe(false);
});

test("explicit session resume and cross-tab sign-out discard the profile and unfinished edits", async ({
  page,
  mock,
}) => {
  await page.goto("/");
  mock({ path: "get-session", response: signedIn });
  await go(page, "Account settings", "Resume a session", "Check session", "Edit name");
  await field(page, "Display name").fill("Changed");
  await page.evaluate(() => {
    const channel = new BroadcastChannel("stream-io.account");
    channel.postMessage("changed");
    channel.close();
  });
  await expect(page.getByText("Signed out", { exact: true })).toBeVisible();
  await expect(page.getByText(email)).toHaveCount(0);
  await expect(page.getByRole("status")).toContainText("expired");
});

test("keyboard focus and account settings entry remain visible across themes, enlarged layouts and forced colors", async ({
  page,
}) => {
  await page.setViewportSize({ width: 1366, height: 768 });
  await page.goto("/");
  const emailField = field(page, "Email address");
  await expect(emailField).toBeVisible();
  for (const theme of ["Arctic Bloom", "Sunset Drift", "Mint Breeze", "Ocean Depths"]) {
    await page.getByRole("button", { name: /^Theme:/ }).click();
    await field(page, theme).press("Space");
    await page.keyboard.press("Escape");
    await page.keyboard.press("Tab");
    await expect(emailField).toBeFocused();
    expect(await emailField.evaluate((el) => getComputedStyle(el.parentElement!).outlineStyle)).toBe("solid");
    await expect(page.locator(".account-art p")).toHaveCSS("color", "rgb(225, 236, 245)");
    await noOverflow(page);
  }
  await page.evaluate(() => {
    document.documentElement.style.zoom = "200%";
  });
  await expect(page.locator(".account-art strong")).toBeHidden();
  await noOverflow(page);
  await page.emulateMedia({ forcedColors: "active", reducedMotion: "reduce" });
  await button(page, "Account settings").press("Enter");
  await expect(page.getByRole("heading", { name: "Account settings" })).toBeVisible();
});
