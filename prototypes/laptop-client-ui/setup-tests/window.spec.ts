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
