import { expect, test, type Page } from "@playwright/test";

type Reply = [string, unknown];

const complete: Reply = ["complete", [false, true, true, [600, 600, 0, 0, 100000000, true]]];
const idle: Reply = ["idle", null];

async function load(page: Page, replies: (Reply | Promise<Reply>)[]) {
  const calls: unknown[] = [];
  const requests: string[] = [];
  page.on("request", (request) => requests.push(new URL(request.url()).pathname));
  await page.exposeFunction("record", (...args: unknown[]) => {
    calls.push(args);
    return replies.shift();
  });
  await page.addInitScript(() => {
    const invoke = Reflect.get(window, "record");
    Object.defineProperty(window, "__TAURI_INTERNALS__", { value: { invoke } });
  });
  await page.goto("/");
  await expect(page.getByRole("checkbox")).not.toBeChecked();
  await expect(button(page, "Start setup test")).toBeDisabled();
  expect(calls).toEqual([]);
  expect(requests.sort()).toEqual(["/", "/setup.css", "/setup.js"]);
  return calls;
}

const button = (page: Page, name: string) => page.getByRole("button", { name, exact: true });

async function start(page: Page) {
  await page.getByRole("checkbox").check();
  await button(page, "Start setup test").click();
}

test("a plain browser cannot initiate a test", async ({ page }) => {
  await page.goto("/");
  await expect(page.getByRole("alert")).toContainText("Browser previews cannot connect");
  await expect(page.getByRole("button")).toHaveCount(0);
});

test("explicit start, optional summary, clear and freshly confirmed repeat", async ({ page }) => {
  const finish = Promise.withResolvers<Reply>();
  const calls = await load(page, [["connected", null], finish.promise, idle, ["configuration", null]]);
  await start(page);
  await expect(page.getByRole("status")).toContainText("receiving pictures");
  finish.resolve(complete);
  await expect(page.getByRole("heading")).toHaveText("Playback complete");
  await expect(page.locator("dl")).toHaveCount(0);
  await button(page, "Back to home").click();
  await expect(page.getByRole("heading")).toHaveText("Test your laptop setup");
  await button(page, "Last session").click();
  await expect(page.locator("dl")).toContainText("60.0000 paints/s");
  await expect(page.locator("dl")).toContainText("1920 × 1080");
  await expect(page.locator("dl")).toContainText("10 s");
  for (const width of [320, 375, 860, 1280]) {
    await page.setViewportSize({ width, height: 720 });
    expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
  }
  await button(page, "Clear result").click();
  await expect(button(page, "Start setup test")).toBeDisabled();
  await expect(button(page, "Last session")).toHaveCount(0);
  await start(page);
  await expect(page.getByRole("heading")).toHaveText("Setup test not run");
  await button(page, "Last session").click();
  await expect(page.locator("dl")).not.toContainText("60.0000");
  expect(calls).toEqual([["setup_start"], ["setup_status"], ["setup_clear"], ["setup_start"]]);
  expect(await page.evaluate(() => [localStorage.length, sessionStorage.length])).toEqual([0, 0]);
});

for (const key of ["Enter", "Space"]) {
  test(`replay ignores held ${key} when tabbing to Stop, then accepts a fresh press`, async ({ page }) => {
    const opening = Promise.withResolvers<Reply>();
    const calls = await load(page, [opening.promise, ["cancelled", [false, true, false, null]]]);
    await start(page);
    await expect(page.getByRole("main")).toBeFocused();
    await page.keyboard.down(key);
    await page.keyboard.press("Tab");
    const stop = button(page, "Stop test");
    await expect(stop).toBeFocused();
    await page.keyboard.down(key);
    await page.keyboard.up(key);
    await expect(stop).toBeFocused();
    expect(calls).toEqual([["setup_start"]]);

    await page.keyboard.press(key);
    await expect(page.getByRole("heading")).toHaveText("Test cancelled");
    expect(calls).toEqual([["setup_start"], ["setup_stop"]]);
    opening.resolve(["approval", null]);
  });
}

test("stop waits for teardown and preserves a partial interval", async ({ page }) => {
  const delayed = Promise.withResolvers<Reply>();
  const calls = await load(page, [
    ["approval", null],
    delayed.promise,
    ["stopping", null],
    ["cancelled", [true, true, false, [50, 49, 1, 0, 10000000, null]]],
  ]);
  await start(page);
  await expect.poll(() => calls).toEqual([["setup_start"], ["setup_status"]]);
  await button(page, "Stop test").click();
  await expect.poll(() => calls[2]).toEqual(["setup_stop"]);
  delayed.resolve(["connected", null]);
  await expect(page.getByRole("heading")).toHaveText("Test cancelled");
  await button(page, "Last session").click();
  await expect(page.locator("dl")).toContainText("49.0000 paints/s");
  await expect(page.locator("dl")).toContainText("Windowed");
  await expect(page.locator("dl")).toContainText("Missing");
  expect(calls).toEqual([["setup_start"], ["setup_status"], ["setup_stop"], ["setup_status"]]);
});

test("cleanup failure withholds all measurements and prevents restarts", async ({ page }) => {
  await load(page, [
    ["cleanup", null],
    ["blocked", null],
  ]);
  await start(page);
  await expect(page.getByRole("heading")).toHaveText("Cleanup unconfirmed");
  await button(page, "Last session").click();
  await expect(page.locator("dl")).toContainText("Withheld");
  await button(page, "Back to home").click();
  await expect(page.getByRole("alert")).toContainText("cannot start another test");
  await expect(button(page, "Start setup test")).toHaveCount(0);
  await button(page, "Clear result").click();
  await expect(page.getByRole("heading")).toHaveText("Further tests blocked");
  await expect(button(page, "Start setup test")).toHaveCount(0);
});

test("an unreadable reply never renders its contents or offers a retry", async ({ page }) => {
  await load(page, [["complete", "private diagnostic"]]);
  await start(page);
  await expect(page.getByRole("alert")).toHaveText("Test status unavailable");
  await expect(page.locator("body")).not.toContainText("private diagnostic");
  await expect(button(page, "Start setup test")).toHaveCount(0);
  await expect(button(page, "Stop test")).toBeVisible();
});

for (const mode of ["reject", "malformed", "hung", "late completion"] as const) {
  test(`Stop supersedes a status request even on ${mode}`, async ({ page }) => {
    const poll = Promise.withResolvers<Reply>();
    const calls = await load(page, [
      ["connected", null],
      poll.promise,
      ["cancelled", [false, true, false, null]],
      idle,
      ["receiver", [false, false, false, null]],
    ]);
    await start(page);
    await expect.poll(() => calls).toEqual([["setup_start"], ["setup_status"]]);
    await button(page, "Stop test").click();
    // Require a direct stop and terminal acknowledgement before allowing
    // the poll to settle. Its result must not replace the next attempt.
    await expect(page.getByRole("heading")).toHaveText("Test cancelled");
    expect(calls).toEqual([["setup_start"], ["setup_status"], ["setup_stop"]]);
    await button(page, "Clear result").click();
    await expect(button(page, "Start setup test")).toBeDisabled();
    await start(page);
    await expect(page.getByRole("heading")).toHaveText("Receiver failed or approval declined");
    if (mode === "reject") poll.reject(new Error("private diagnostic"));
    if (mode === "malformed") poll.resolve(["private diagnostic", null]);
    if (mode === "late completion") poll.resolve(complete);
    await button(page, "Last session").click();
    await expect(page.locator("dl")).toContainText("Receiver failed or declined");
    await expect(page.locator("main")).toContainText("Check approval on both devices");
    await expect(page.locator("main")).not.toContainText("private diagnostic");
    expect(calls).toEqual([
      ["setup_start"],
      ["setup_status"],
      ["setup_stop"],
      ["setup_clear"],
      ["setup_start"],
    ]);
  });
}

test("a lost Stop reply requires an explicit status check and cannot replace its result", async ({
  page,
}) => {
  await page.clock.install();
  const opening = Promise.withResolvers<Reply>();
  const stop = Promise.withResolvers<Reply>();
  const status = Promise.withResolvers<Reply>();
  const calls = await load(page, [opening.promise, stop.promise, status.promise]);
  await start(page);
  await button(page, "Stop test").click();
  await expect(button(page, "Stopping…")).toBeDisabled();
  await page.clock.fastForward(5_000);
  await expect(page.getByRole("alert")).toHaveText("Test status unavailable");
  await expect(button(page, "Stop test")).toBeEnabled();
  await expect(button(page, "Start setup test")).toHaveCount(0);
  await page.clock.fastForward(180_000);
  expect(calls).toEqual([["setup_start"], ["setup_stop"]]);

  await button(page, "Check status").click();
  await expect.poll(() => calls.length).toBe(3);
  opening.resolve(["connected", null]);
  stop.resolve(complete);
  await button(page, "Check status").click();
  await expect(page.getByRole("alert")).toHaveText("Test status unavailable");
  status.resolve(["cancelled", [false, true, false, null]]);
  await expect(page.getByRole("heading")).toHaveText("Test cancelled");
  await page.clock.fastForward(5_000);
  await expect(page.getByRole("heading")).toHaveText("Test cancelled");
  expect(calls).toEqual([["setup_start"], ["setup_stop"], ["setup_status"]]);
});

test("a missing poll after Stop acknowledgement cannot leave teardown stuck", async ({ page }) => {
  await page.clock.install();
  const opening = Promise.withResolvers<Reply>();
  const poll = Promise.withResolvers<Reply>();
  const calls = await load(page, [opening.promise, ["stopping", null], poll.promise, ["blocked", null]]);
  await start(page);
  await button(page, "Stop test").click();
  await expect.poll(() => calls.length).toBe(3);
  await expect(button(page, "Stopping…")).toBeDisabled();
  await page.clock.fastForward(5_000);
  await expect(page.getByRole("alert")).toHaveText("Test status unavailable");
  await button(page, "Check status").click();
  await expect(page.getByRole("heading")).toHaveText("Further tests blocked");
  poll.resolve(idle);
  await page.clock.fastForward(5_000);
  await expect(page.getByRole("button")).toHaveCount(0);
  expect(calls).toEqual([["setup_start"], ["setup_stop"], ["setup_status"], ["setup_status"]]);
});

test("Stop during Start fences late launch and ignores a stale start reply", async ({ page }) => {
  const opening = Promise.withResolvers<Reply>();
  const calls = await load(page, [opening.promise, ["halted", null]]);
  await start(page);
  await expect.poll(() => calls).toEqual([["setup_start"]]);
  await button(page, "Stop test").click();
  await expect(page.getByRole("heading")).toHaveText("Start cancelled");
  opening.resolve(["approval", null]);
  await expect(button(page, "Start setup test")).toHaveCount(0);
  await expect(page.getByRole("heading")).toHaveText("Start cancelled");
  expect(calls).toEqual([["setup_start"], ["setup_stop"]]);
});

test("replay remains keyboard accessible in both system themes", async ({ page }, info) => {
  await page.setViewportSize({ width: 860, height: 720 });
  await page.emulateMedia({ colorScheme: "dark" });
  const calls = await load(page, [complete]);
  await expect(page.getByRole("listitem")).toHaveCount(3);
  await expect(page.locator("body")).toHaveCSS("color-scheme", "dark");
  await expect(page.locator("style, [style]")).toHaveCount(0);
  await page.keyboard.press("Tab");
  await expect(page.getByRole("checkbox")).toBeFocused();
  await expect(page.getByRole("checkbox")).toHaveCSS("outline-style", "solid");
  await page.keyboard.press("Space");
  await page.keyboard.press("Tab");
  await expect(button(page, "Start setup test")).toBeFocused();
  await expect(button(page, "Start setup test")).toBeInViewport({ ratio: 1 });
  await page.screenshot({ path: info.outputPath("mock-replay.png"), fullPage: true });
  await page.emulateMedia({ colorScheme: "light" });
  await page.setViewportSize({ width: 320, height: 480 });
  await expect(page.locator("body")).toHaveCSS("color-scheme", "light");
  expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
  await page.keyboard.press("Enter");
  await expect(page.getByRole("heading")).toHaveText("Playback complete");
  expect(calls).toEqual([["setup_start"]]);
});
