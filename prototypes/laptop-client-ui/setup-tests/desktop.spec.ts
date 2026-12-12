import { expect, test, type Page } from "@playwright/test";

const button = (page: Page, name: string) => page.getByRole("button", { name, exact: true });
const display = (page: Page) => page.getByRole("combobox", { name: "Display", exact: true });
const adapter = (page: Page) => page.getByRole("combobox", { name: "Adapter", exact: true });
const trial = (page: Page) => page.getByRole("radio", { name: "15 seconds" });
const long = (page: Page) => page.getByRole("radio", { name: "Up to 65 minutes" });
const listed = [
  "listed",
  [
    [3, 2560, 1440],
    [1, 2560, 1440],
  ],
];
const running = ["running", null];

async function home(page: Page, role: string, replies: unknown[], enabled: unknown = true) {
  const calls: unknown[][] = [];
  const paths: string[] = [];
  page.on("request", (request) => paths.push(new URL(request.url()).pathname));
  await page.exposeFunction("recordDesktop", (...args: unknown[]) => {
    calls.push(args);
    const reply = replies.shift();
    if (reply instanceof Error) throw reply;
    return reply;
  });
  await page.addInitScript(
    ({ role, enabled }) => {
      Object.defineProperties(window, {
        __STREAM_HOME__: { value: true },
        __STREAM_DESKTOP__: { value: enabled },
        __SETUP_LIVE__: { value: role },
        __TAURI_INTERNALS__: { value: { invoke: Reflect.get(window, "recordDesktop") } },
      });
    },
    { role, enabled },
  );
  await page.goto("/");
  await expect(page.getByRole("heading")).toBeVisible();
  expect(paths.sort()).toEqual(["/", "/setup.css", "/setup.js"]);
  return calls;
}

test("gaming PC requires explicit discovery and choice, sends the ordinal and rechecks pairing after completion", async ({
  page,
}, info) => {
  await page.setViewportSize({ width: 860, height: 720 });
  const calls = await home(page, "host", [
    "paired",
    ["listing", null],
    listed,
    running,
    ["complete", [3900, 230123, 3877, null, 3932000]],
    "paired",
  ]);
  await expect(page.getByRole("heading")).toHaveText("Share your desktop");
  await expect(page.getByRole("main")).toBeFocused();
  await expect(trial(page)).toBeChecked();
  await expect(adapter(page)).toHaveValue("0");
  await expect(button(page, "Share desktop")).toBeDisabled();
  await expect(button(page, "Share desktop")).toBeInViewport({ ratio: 1 });
  await expect(page.getByRole("contentinfo")).toBeInViewport({ ratio: 1 });
  await expect(page.locator("style, [style]")).toHaveCount(0);
  await page.screenshot({ path: info.outputPath("desktop-host.png"), fullPage: true });
  expect(calls).toEqual([["home_status"]]);
  await page.keyboard.press("Tab");
  await expect(button(page, "Review pairing")).toBeFocused();
  await page.keyboard.press("Tab");
  await expect(adapter(page)).toBeFocused();
  await page.keyboard.press("Tab");
  await expect(button(page, "Find displays")).toBeFocused();
  await page.keyboard.press("Enter");
  await expect(display(page)).toBeFocused();
  await expect(button(page, "Share desktop")).toBeDisabled();
  await expect(display(page).getByRole("option")).toHaveText([
    "Choose a display",
    "Display 3 · 2560 × 1440",
    "Display 1 · 2560 × 1440",
  ]);
  await page.keyboard.press("End");
  await expect(display(page)).toHaveValue("1");
  await long(page).check();
  await expect(button(page, "Share desktop")).toHaveAccessibleDescription(/entire display.*notifications/);
  await page.screenshot({ path: info.outputPath("desktop-selected.png"), fullPage: true });
  expect(calls).toEqual([["home_status"], ["desktop_list"], ["desktop_status"]]);
  await button(page, "Share desktop").click();
  await expect(page.getByRole("heading")).toHaveText("Desktop session complete");
  await expect(page.getByRole("main")).toContainText("Display 1 · 2560 × 1440 · Up to 65 minutes");
  await expect(page.locator("dl")).toContainText("Skipped source ticks3877");
  await expect(page.locator("dl")).not.toContainText("paints");
  await button(page, "Back to home").click();
  await expect(trial(page)).toBeChecked();
  await expect(button(page, "Share desktop")).toBeDisabled();
  await expect(display(page)).toHaveCount(0);
  expect(calls).toEqual([
    ["home_status"],
    ["desktop_list"],
    ["desktop_status"],
    ["desktop_session_1"],
    ["desktop_status"],
    ["home_status"],
  ]);
});

test("laptop opens the GDI viewer only on request and separates local paints from exchanged pictures", async ({
  page,
}, info) => {
  await page.setViewportSize({ width: 860, height: 720 });
  await page.emulateMedia({ colorScheme: "dark" });
  const result = Promise.withResolvers<unknown>();
  const calls = await home(page, "laptop", ["paired", running, result.promise, "unpaired"]);
  await expect(page.getByRole("heading")).toHaveText("Watch your gaming PC");
  await expect(page.getByRole("main")).toContainText("GDI player");
  await expect(button(page, "Find displays")).toHaveCount(0);
  await expect(page.getByRole("contentinfo")).toBeInViewport({ ratio: 1 });
  await page.screenshot({ path: info.outputPath("desktop-laptop.png"), fullPage: true });
  expect(calls).toEqual([["home_status"]]);
  await button(page, "Watch desktop").focus();
  await page.keyboard.down("Enter");
  await page.keyboard.down("Enter");
  await page.keyboard.up("Enter");
  await expect(button(page, "Stop")).toBeFocused();
  await expect(button(page, "Review pairing")).toHaveCount(0);
  await expect(button(page, "Motion test")).toHaveCount(0);
  await expect.poll(() => calls.length).toBe(3);
  await page.screenshot({ path: info.outputPath("desktop-running.png"), fullPage: true });
  result.resolve(["complete", [15, 880, 20, 876, 20123]]);
  await expect(page.locator("dl")).toContainText("Distinct GDI paints876");
  await expect(page.locator("dl")).toContainText("Pictures exchanged880");
  await expect(page.locator("dl")).toContainText("20.1 s");
  await page.screenshot({ path: info.outputPath("desktop-result.png"), fullPage: true });
  await button(page, "Back to home").click();
  await expect(button(page, "Pair devices")).toBeVisible();
  expect(calls).toEqual([["home_status"], ["desktop_trial_0"], ["desktop_status"], ["home_status"]]);
});

test("Stop supersedes a pending poll without trusting stale completion or offering a retry", async ({
  page,
}) => {
  const poll = Promise.withResolvers<unknown>();
  const calls = await home(page, "laptop", [
    "paired",
    running,
    poll.promise,
    ["stopping", null],
    ["cancelled", null],
  ]);
  await long(page).check();
  await button(page, "Watch desktop").click();
  await expect.poll(() => calls.length).toBe(3);
  await button(page, "Stop").click();
  await expect(button(page, "Stopping…")).toBeDisabled();
  poll.resolve(["complete", [3900, 1, 233999, 1, 20]]);
  await expect(page.getByRole("heading")).toHaveText("Stopped on this device");
  await expect(page.locator("dl")).toHaveCount(0);
  await expect(page.getByRole("button")).toHaveCount(1);
  expect(calls).toEqual([
    ["home_status"],
    ["desktop_session_0"],
    ["desktop_status"],
    ["desktop_stop"],
    ["desktop_status"],
  ]);
});

test("list refresh, adapter change, pairing review and motion navigation all invalidate a display choice", async ({
  page,
}) => {
  const changed = Promise.withResolvers<string>();
  const calls = await home(page, "host", [
    "paired",
    listed,
    ["listed", []],
    listed,
    changed.promise,
    listed,
    "busy",
    "paired",
    listed,
    listed,
    ["failed", "approval"],
  ]);
  await button(page, "Find displays").click();
  await display(page).selectOption("0");
  await button(page, "Refresh displays").click();
  await expect(page.getByRole("status")).toContainText("No supported displays found");
  await expect(button(page, "Share desktop")).toBeDisabled();
  await button(page, "Refresh displays").click();
  await display(page).selectOption("0");
  await adapter(page).selectOption("4");
  await expect(button(page, "Find displays")).toBeDisabled();
  await expect(button(page, "Motion test")).toBeDisabled();
  changed.resolve("paired");
  await expect(adapter(page)).toHaveValue("4");
  await button(page, "Find displays").click();
  await display(page).selectOption("0");
  await button(page, "Review pairing").click();
  await button(page, "Find displays").click();
  await display(page).selectOption("0");
  await button(page, "Motion test").click();
  await expect(page.getByRole("heading")).toHaveText("Test your setup");
  await button(page, "Back to desktop").click();
  await expect(button(page, "Share desktop")).toBeDisabled();
  await button(page, "Find displays").click();
  await display(page).selectOption("0");
  await button(page, "Share desktop").click();
  await expect(page.getByRole("main")).toContainText("Check pairing and local permission");
  expect(calls).toEqual([
    ["home_status"],
    ["desktop_list"],
    ["desktop_list"],
    ["desktop_list"],
    ["home_adapter_4"],
    ["desktop_list"],
    ["home_manage"],
    ["home_status"],
    ["desktop_list"],
    ["desktop_list"],
    ["desktop_trial_0"],
  ]);
});

test("hardware motion review and result stay in presets, with an explicit return to desktop", async ({
  page,
}) => {
  const calls = await home(page, "laptop", [
    "paired",
    ["failed", ["approval", "none", null], null],
    ["idle", null, null],
    "paired",
  ]);
  await button(page, "Motion test").click();
  await page.getByRole("radio", { name: /Balanced/ }).check();
  await button(page, "Review test").click();
  await expect(button(page, "Watch desktop")).toHaveCount(0);
  await button(page, "Start live test").click();
  await button(page, "Back to presets").click();
  await expect(page.getByRole("heading")).toHaveText("Test your setup");
  await button(page, "Back to desktop").click();
  await expect(button(page, "Watch desktop")).toBeVisible();
  expect(calls).toEqual([["home_status"], ["live_balanced"], ["live_clear"], ["home_status"]]);
});

test("malformed metadata never reaches the page and unconfirmed cleanup blocks all starts", async ({
  page,
}) => {
  const calls = await home(page, "host", [
    "paired",
    ["listed", [[1, 1920, 1080, "diagnostic"]]],
    new Error("diagnostic"),
    ["cleanup", null],
  ]);
  await button(page, "Find displays").click();
  await expect(button(page, "Stop")).toBeFocused();
  await expect(page.getByRole("main")).not.toContainText("diagnostic");
  await button(page, "Check status").click();
  await button(page, "Stop").click();
  await expect(page.getByRole("heading")).toHaveText("Cleanup unconfirmed");
  await expect(page.getByRole("button")).toHaveCount(0);
  expect(calls).toEqual([["home_status"], ["desktop_list"], ["desktop_status"], ["desktop_stop"]]);
});

test("invalid hardware mode cannot expose desktop controls", async ({ page }) => {
  const calls = await home(page, "host", ["paired"], "true");
  await expect(page.getByRole("heading")).toHaveText("Test your setup");
  await expect(button(page, "Find displays")).toHaveCount(0);
  expect(calls).toEqual([["home_status"]]);
});

test("desktop controls fit narrow forced-color and large text layouts", async ({ page }, info) => {
  await page.setViewportSize({ width: 320, height: 480 });
  await page.emulateMedia({ forcedColors: "active" });
  await home(page, "host", ["paired", listed]);
  await button(page, "Find displays").click();
  await display(page).selectOption("1");
  await page.screenshot({ path: info.outputPath("desktop-compact.png"), fullPage: true });
  const chromium = await page.context().newCDPSession(page);
  await chromium.send("Page.setFontSizes", { fontSizes: { standard: 24 } });
  await expect(page.locator("html")).toHaveCSS("font-size", "24px");
  for (const width of [320, 639, 640, 860]) {
    await page.setViewportSize({ width, height: 480 });
    expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
    await expect(button(page, "Share desktop")).toBeEnabled();
  }
});
