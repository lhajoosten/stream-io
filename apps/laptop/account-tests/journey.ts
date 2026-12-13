// Use Playwright directly. Test-runner attachments and assertion text can
// contain form values, recovery codes and mail links, even for passing steps.
import { randomBytes } from "node:crypto";
import { chromium, expect, type Browser } from "@playwright/test";
import { currentCode, startFixture } from "../../../prototypes/account-service/test/fixture.ts";

let step = "checking that DEBUG and PWDEBUG are disabled";

async function exercise(browser: Browser, fixture: Awaited<ReturnType<typeof startFixture>>) {
  const { origin } = fixture;
  const page = await browser.newPage({ serviceWorkers: "block" });
  page.setDefaultTimeout(7500);
  let allowAccounts = false;
  let unexpectedRequest = false;
  let pageError = false;
  page.on("pageerror", () => {
    pageError = true;
  });
  await page.context().routeWebSocket("**/*", (socket) => {
    unexpectedRequest = true;
    return socket.close();
  });
  await page.context().route("**/*", (route) => {
    const request = route.request();
    const url = new URL(request.url());
    const asset = request.method() === "GET" && (url.pathname === "/" || url.pathname.startsWith("/assets/"));
    const account = allowAccounts && url.pathname.startsWith("/api/auth/");
    if (url.origin === origin && !url.search && (asset || account)) return route.continue();
    unexpectedRequest = true;
    return route.abort();
  });

  const button = (name: string) => page.getByRole("button", { name, exact: true });
  const click = async (...names: string[]) => {
    for (const name of names) await button(name).click();
  };
  const tab = (name: string) => page.getByRole("tab", { name, exact: true }).click();
  const field = (name: string) => page.getByLabel(name, { exact: true });
  const heading = (name: string) => expect(page.getByRole("heading", { name, exact: true })).toBeVisible();

  step = "opening signed-out settings without an account request";
  await page.goto(origin);
  await heading("Welcome back");
  await page.getByRole("button", { name: /^Theme:/ }).click();
  await field("Mint Breeze").press("Space");
  await page.keyboard.press("Escape");
  await button("Account settings").press("Enter");
  await heading("Account settings");

  step = "checking narrow account settings";
  await page.setViewportSize({ width: 360, height: 740 });
  const section = field("Account settings section");
  for (const label of ["Security", "Account"]) {
    await section.selectOption(label);
    await expect(page.getByRole("tabpanel", { name: label, exact: true })).toBeVisible();
    expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
  }
  await expect(button("Resume a session")).toBeVisible();
  expect(unexpectedRequest).toBe(false);

  await page.setViewportSize({ width: 1280, height: 720 });
  allowAccounts = true;
  await exerciseAccount();
  allowAccounts = false;
  await heading("Account settings");
  await expect(page.getByRole("button", { name: "Theme: Mint Breeze" })).toBeVisible();
  expect(unexpectedRequest).toBe(false);
  expect(pageError).toBe(false);

  async function exerciseAccount() {
    const email = `player-${randomBytes(8).toString("hex")}@example.test`;
    const password = () => `Aa1!${randomBytes(20).toString("base64url")}`;
    const first = password();
    const replacement = password();
    const storage = () =>
      page.evaluate(() =>
        JSON.stringify(
          [localStorage, sessionStorage].map((store) =>
            Object.keys(store)
              .sort()
              .map((key) => [key, store.getItem(key)]),
          ),
        ),
      );
    const device = await storage();

    async function openMail(kind: Parameters<typeof fixture.nextMail>[0], action: string) {
      const link = new URL(await fixture.nextMail(kind));
      expect(link.origin === origin && link.hash.startsWith(`#${kind}=`) && !link.search).toBe(true);
      // A full navigation, as when opening a link from another app.
      allowAccounts = false;
      await page.goto("about:blank");
      await page.goto(link.href);
      await expect(button(action)).toBeVisible();
      expect(page.url() === origin + "/").toBe(true);
      allowAccounts = true;
    }

    async function signIn(secret: string) {
      await field("Email address").fill(email);
      await field("Password").fill(secret);
      await click("Sign in");
    }

    async function signOut() {
      await tab("Account");
      await click("Sign out", "Sign out");
      await expect(button("Sign in")).toBeVisible();
      await expect(page.getByText(email)).toHaveCount(0);
      expect((await storage()) === device).toBe(true);
    }

    step = "registering from signed-out settings";
    await click("Sign in", "Create an account");
    await field("Display name").fill("Test player");
    await field("Email address").fill(email);
    await field("Create password").fill(first);
    await click("Create account");
    await heading("Check your email");

    step = "confirming the verification email";
    await openMail("verify", "Verify email");
    await click("Verify email");
    await heading("Email verified");
    await click("Back to sign in");

    step = "signing in and editing the profile";
    await signIn(first);
    await tab("Account");
    await click("Edit name");
    await expect(field("Display name")).toHaveValue("Test player");
    await field("Display name").fill("Updated player");
    await click("Save changes");
    await expect(button("Edit name")).toBeVisible();

    step = "linking the authenticator using the manual key";
    await tab("Security");
    await click("Set up 2FA");
    await field("Password").fill(first);
    await click("Continue");
    await heading("Link your authenticator");
    await expect(page.getByRole("img", { name: "Authenticator setup QR code" })).toBeVisible();
    await click("Enter a setup key");
    const key = (await page.locator("code").innerText()).replaceAll(/\s/g, "");
    const uri = `otpauth://totp/Fixture?secret=${encodeURIComponent(key)}`;
    await click("Continue");
    await field("Authenticator code").fill(await currentCode(uri));
    await click("Enable 2FA");

    step = "acknowledging recovery codes";
    await heading("Save recovery codes");
    const recovery = await page.locator("li code").first().innerText();
    await expect(button("Finish")).toBeDisabled();
    await page.getByRole("checkbox", { name: /saved my recovery codes/i }).check();
    await click("Finish");
    await heading("Two-factor is on");
    await click("Return to Security");
    await expect(page.locator("li code")).toHaveCount(0);
    expect((await storage()) === device).toBe(true);
    await signOut();

    step = "using a recovery code and checking the saved profile";
    await click("Sign in");
    await signIn(first);
    await click("Use a recovery code");
    await field("Recovery code").fill(recovery);
    await click("Verify and sign in");
    await expect(page.getByText("Updated player", { exact: true }).first()).toBeVisible();
    await signOut();

    step = "requesting and completing password reset";
    await click("Sign in", "Forgot password?");
    await field("Email address").fill(email);
    await click("Send reset link");
    await heading("Check your email");
    await openMail("reset", "Reset password");
    await field("New password").fill(replacement);
    await field("Confirm password").fill(replacement);
    await click("Reset password");
    await heading("Password updated");
    await click("Back to sign in");

    step = "confirming password reset still requires a second factor";
    await signIn(replacement);
    // Use the next accepted time step so fast runs never replay enrollment.
    await field("Authenticator code").fill(await currentCode(uri, 1));
    await click("Verify and sign in");
    await signOut();
  }
}

async function run() {
  if (process.env.DEBUG || process.env.PWDEBUG) throw new Error();
  step = "starting the local fixture";
  const fixture = await startFixture();
  try {
    step = "starting Chromium";
    const browser = await chromium.launch({ executablePath: process.env.PLAYWRIGHT_CHROMIUM_EXECUTABLE });
    try {
      await exercise(browser, fixture);
    } finally {
      await browser.close();
    }
  } finally {
    await fixture.close();
  }
}

try {
  await run();
  console.log("Account journey passed");
} catch {
  // Never log Playwright errors. They can include the page URL and form input.
  console.error(`Journey failed while ${step}`);
  process.exitCode = 1;
}
