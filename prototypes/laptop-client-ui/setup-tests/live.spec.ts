import { expect, test, type Page } from "@playwright/test";

const button = (page: Page, name: string) => page.getByRole("button", { name, exact: true });
const consent = (page: Page) => page.getByRole("checkbox", { name: /permission/ });
const run = ["running", null, null];
const idle = ["idle", null, null];
const complete = ["complete", null, ["Balanced", false, 880, 14_000_000, 810, 15_000_000]];

async function load(page: Page, role: string, replies: unknown[]) {
  const calls: unknown[][] = [];
  const files: string[] = [];
  page.on("request", (request) => files.push(new URL(request.url()).pathname));
  await page.exposeFunction("record", (...args: unknown[]) => {
    calls.push(args);
    return replies.shift();
  });
  await page.addInitScript((role) => {
    Object.defineProperty(window, "__SETUP_LIVE__", { value: role });
    Object.defineProperty(window, "__TAURI_INTERNALS__", {
      value: { invoke: Reflect.get(window, "record") },
    });
  }, role);
  await page.goto("/");
  await expect(page.getByRole("heading")).toBeVisible();
  expect(calls).toEqual([]);
  expect(files.sort()).toEqual(["/", "/setup.css", "/setup.js"]);
  return calls;
}

async function review(page: Page, preset: string) {
  await page.getByRole("radio", { name: new RegExp(preset) }).check();
  await button(page, "Review test").click();
  await expect(button(page, "Start live test")).toBeDisabled();
  await consent(page).check();
}

async function start(page: Page, preset = "Balanced") {
  await review(page, preset);
  await button(page, "Start live test").click();
}

async function fits(page: Page) {
  expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
}

for (const [size, width, scheme] of [
  ["wide", 860, "dark"],
  ["compact", 360, "light"],
] as const) {
  test(`laptop ${size} · keyboard start with optional save and fresh consent`, async ({ page }, info) => {
    await page.emulateMedia({ colorScheme: scheme });
    await page.setViewportSize({ width, height: 720 });
    const calls = await load(page, "laptop", [
      ["complete", null, ["Low Latency", true, 880, 10_000_000, 810, 15_000_000]],
      idle,
    ]);
    await expect(page.locator("body")).toHaveCSS("color-scheme", scheme);
    await expect(page.locator("style, [style]")).toHaveCount(0);
    await expect(button(page, "Review test")).toBeDisabled();
    await expect(page.getByRole("radio")).toHaveCount(4);
    await page.keyboard.press("Tab");
    await expect(page.getByRole("radio", { name: /Balanced/ })).toBeFocused();
    await page.keyboard.press("ArrowDown");
    const chosen = page.getByRole("radio", { name: /Low Latency/ });
    await expect(chosen).toBeChecked();
    await expect(chosen).toBeFocused();
    await expect(chosen).toHaveCSS("outline-style", "solid");
    await fits(page);
    if (size === "wide") await expect(button(page, "Review test")).toBeInViewport({ ratio: 1 });
    await page.screenshot({ path: info.outputPath(`mock-${size}.png`), fullPage: true });
    await page.keyboard.press("Tab");
    await expect(button(page, "Review test")).toBeInViewport({ ratio: 1 });
    await page.keyboard.press("Enter");
    await expect(button(page, "Start live test")).toBeDisabled();
    if (size === "wide") await expect(button(page, "Start live test")).toBeInViewport({ ratio: 1 });
    await expect(page.getByRole("main")).toBeFocused();
    await expect(page.getByRole("main")).toContainText("Low Latency · 5 Mbps");
    await fits(page);
    for (const checkbox of [page.getByRole("checkbox", { name: /Replace/ }), consent(page)]) {
      await page.keyboard.press("Tab");
      await expect(checkbox).toBeFocused();
      await expect(checkbox).not.toBeChecked();
      await page.keyboard.press("Space");
    }
    expect(calls).toEqual([]);
    await page.keyboard.press("Tab");
    await expect(button(page, "Start live test")).toBeInViewport({ ratio: 1 });
    await page.keyboard.press("Enter");
    await expect(page.getByRole("heading")).toHaveText("Live test complete");
    await expect(page.getByRole("main")).toContainText("Preset saved for this pair");
    await expect(page.locator("dl")).toContainText("54.00 paints/s");
    await expect(page.locator("dl")).toContainText("5.333 Mbps");
    await expect(page.locator("dl")).toContainText("1920 × 1080");
    await fits(page);
    if (size === "wide") await page.screenshot({ path: info.outputPath("mock-result.png"), fullPage: true });
    await button(page, "Back to presets").click();
    await expect(button(page, "Review test")).toBeDisabled();
    expect(calls).toEqual([["live_save_low_latency"], ["live_clear"]]);
    expect(await page.evaluate(() => [localStorage.length, sessionStorage.length])).toEqual([0, 0]);
  });
}

test("gaming PC has no local save, restore or invented display measurement", async ({ page }) => {
  const calls = await load(page, "host", [
    ["complete", null, ["High Quality", false, 897, 16_000_000, null, 16_000_000]],
  ]);
  await expect(page.getByRole("radio")).toHaveCount(3);
  await page.getByRole("radio", { name: /High Quality/ }).check();
  await button(page, "Review test").click();
  await expect(page.getByRole("checkbox")).toHaveCount(1);
  await expect(page.getByRole("main")).toContainText("60 seconds");
  await consent(page).check();
  await button(page, "Start live test").click();
  await expect(page.locator("dl")).toContainText("Laptop acknowledged completion");
  await expect(page.locator("dl")).not.toContainText("paints/s");
  expect(calls).toEqual([["live_high_quality"]]);
});

test("incompatible request offers an explicit restore without automatic fallback", async ({ page }) => {
  const calls = await load(page, "laptop", [["failed", "connection", null], idle, complete]);
  await start(page, "High Quality");
  await expect(page.getByRole("heading")).toHaveText("Connection interrupted");
  await button(page, "Review saved choice").click();
  await expect(page.getByRole("checkbox")).toHaveCount(1);
  await expect(button(page, "Start live test")).toBeDisabled();
  expect(calls).toEqual([["live_high_quality"], ["live_clear"]]);
  await consent(page).check();
  await button(page, "Start live test").click();
  await expect(page.locator("dl")).toContainText("Balanced · 8 Mbps");
  await expect(page.getByRole("main")).toContainText("Saved preset unchanged");
  expect(calls).toEqual([["live_high_quality"], ["live_clear"], ["live_saved"]]);
});

test("unavailable saved preference never downgrades or carries consent across restart", async ({ page }) => {
  const calls = await load(page, "laptop", [["failed", "approval", null]]);
  await start(page, "Saved");
  await expect(page.locator("dl")).toContainText("Not run");
  await expect(page.getByRole("main")).toContainText("A saved choice must belong to this pair");
  await page.reload();
  await expect(button(page, "Review test")).toBeDisabled();
  expect(calls).toEqual([["live_saved"]]);
});

for (const role of ["laptop", "host"]) {
  test(`${role} · held Enter on Start cannot activate Stop after focus moves`, async ({ page }) => {
    const opening = Promise.withResolvers<unknown>();
    const calls = await load(page, role, [opening.promise, ["cancelled", null, null]]);
    await review(page, "Balanced");
    await button(page, "Start live test").focus();
    await page.keyboard.down("Enter");
    const stop = button(page, "Stop test");
    await expect(stop).toBeFocused();
    await page.keyboard.down("Enter");
    await page.keyboard.up("Enter");
    await expect(stop).toBeFocused();
    expect(calls).toEqual([["live_balanced"]]);

    await page.keyboard.press("Enter");
    await expect(page.getByRole("heading")).toHaveText("Test cancelled");
    expect(calls).toEqual([["live_balanced"], ["live_stop"]]);
    opening.resolve(run);
  });
}

test("Stop supersedes a delayed poll and waits through teardown", async ({ page }) => {
  const poll = Promise.withResolvers<unknown>();
  const finish = Promise.withResolvers<unknown>();
  const calls = await load(page, "laptop", [run, poll.promise, ["stopping", null, null], finish.promise]);
  await start(page);
  await expect.poll(() => calls.length).toBe(2);
  await expect(button(page, "Stop test")).toBeFocused();
  await page.keyboard.press("Enter");
  await expect(button(page, "Stopping…")).toBeDisabled();
  poll.resolve(complete);
  await expect.poll(() => calls.length).toBe(4);
  await expect(page.getByRole("button")).toHaveCount(1);
  finish.resolve(["cancelled", null, null]);
  await expect(page.getByRole("heading")).toHaveText("Test cancelled");
  await expect(page.locator("dl")).not.toContainText("paints/s");
  expect(calls).toEqual([["live_balanced"], ["live_status"], ["live_stop"], ["live_status"]]);
});

test("a Stop that overtakes Start prevents a late launch", async ({ page }) => {
  const opening = Promise.withResolvers<unknown>();
  const calls = await load(page, "host", [opening.promise, ["halted", null, null]]);
  await start(page);
  await button(page, "Stop test").click();
  await expect(page.getByRole("heading")).toHaveText("Start cancelled");
  opening.resolve(run);
  await expect(page.getByRole("button")).toHaveCount(0);
  expect(calls).toEqual([["live_balanced"], ["live_stop"]]);
});

test("loss and uncertain cleanup fail closed with no diagnostics", async ({ page }) => {
  const calls = await load(page, "laptop", [
    ["complete", null, "private diagnostic"],
    ["cleanup", null, null],
  ]);
  await start(page);
  await expect(page.getByRole("alert")).toHaveText("Test status unavailable");
  await expect(page.getByRole("main")).not.toContainText("private diagnostic");
  await button(page, "Stop test").click();
  await expect(page.getByRole("heading")).toHaveText("Cleanup unconfirmed");
  await expect(page.getByRole("button")).toHaveCount(0);
  expect(calls).toEqual([["live_balanced"], ["live_stop"]]);
});

test("an invalid launch exposes neither live nor replay actions", async ({ page }) => {
  await load(page, "invalid", []);
  await expect(page.getByRole("alert")).toHaveText("Live test unavailable");
  await expect(page.getByRole("button")).toHaveCount(0);
});

test("forced colors and enlarged text fit small windows", async ({ page }) => {
  await page.emulateMedia({ forcedColors: "active" });
  await page.setViewportSize({ width: 320, height: 480 });
  await load(page, "laptop", [["timeout", "decode", null]]);
  const chromium = await page.context().newCDPSession(page);
  await chromium.send("Page.setFontSizes", { fontSizes: { standard: 24 } });
  await expect(page.locator("html")).toHaveCSS("font-size", "24px");
  await fits(page);
  await start(page);
  await expect(page.getByRole("heading")).toContainText("Time limit");
  await fits(page);
});

test("Stop stays reachable after a compact window scrolls to the consent button", async ({ page }) => {
  await page.setViewportSize({ width: 320, height: 480 });
  const first = Promise.withResolvers<unknown>();
  await load(page, "laptop", [first.promise, ["cancelled", null, null]]);
  await start(page);
  await expect(button(page, "Stop test")).toBeFocused();
  await expect(button(page, "Stop test")).toBeInViewport({ ratio: 1 });
  await page.keyboard.press("Space");
  await expect(page.getByRole("heading")).toHaveText("Test cancelled");
  first.resolve(run);
});
