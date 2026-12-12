import { expect, test, type Page } from "@playwright/test";
import { gpuComplete } from "./mockLive";

const action = (page: Page, name: string) => page.getByRole("button", { name, exact: true });
const adapter = (page: Page) => page.getByRole("combobox", { name: "Adapter" });
const balanced = (page: Page) => page.getByRole("radio", { name: /Balanced/ });

async function home(page: Page, role: string, replies: unknown[], mode: unknown = true) {
  const calls: unknown[][] = [];
  const paths: string[] = [];
  page.on("request", (request) => paths.push(new URL(request.url()).pathname));
  await page.exposeFunction("record", (...args: unknown[]) => {
    calls.push(args);
    const reply = replies.shift();
    if (reply instanceof Error) throw reply;
    return reply;
  });
  await page.addInitScript(
    ({ role, mode }) => {
      Object.defineProperty(window, "__STREAM_HOME__", { value: mode });
      Object.defineProperty(window, "__SETUP_LIVE__", { value: role });
      Object.defineProperty(window, "__TAURI_INTERNALS__", {
        value: { invoke: Reflect.get(window, "record") },
      });
    },
    { role, mode },
  );
  await page.goto("/");
  await expect(page.getByRole("heading")).toBeVisible();
  expect(paths.sort()).toEqual(["/", "/setup.css", "/setup.js"]);
  return calls;
}

for (const role of ["host", "laptop"]) {
  test(`${role} · paired home shows presets directly, and rechecks after clear`, async ({ page }, info) => {
    await page.setViewportSize({ width: 860, height: 720 });
    await page.emulateMedia({ colorScheme: role === "host" ? "light" : "dark" });
    const calls = await home(page, role, [
      "paired",
      "paired",
      ["failed", ["approval", "none", null], null],
      ["idle", null, null],
      "unpaired",
    ]);
    await expect(page.getByRole("banner")).toContainText(role === "host" ? "Gaming PC" : "Laptop");
    await expect(page.getByRole("banner").locator("svg[aria-hidden=true]")).toHaveCount(1);
    await expect(page.locator("style, [style]")).toHaveCount(0);
    await expect(page.getByRole("heading")).toHaveText("Test your setup");
    await expect(page.getByText("Paired here")).toBeVisible();
    await expect(adapter(page)).toHaveValue("0");
    await expect(adapter(page).getByRole("option")).toHaveCount(16);
    await expect(action(page, "Review test")).toBeDisabled();
    await expect(action(page, "Review test")).toBeInViewport({ ratio: 1 });
    await expect(page.getByRole("main")).toBeFocused();
    await expect(page.getByRole("contentinfo")).toBeInViewport({ ratio: 1 });
    await page.screenshot({ path: info.outputPath(`home-${role}.png`), fullPage: true });
    expect(calls).toEqual([["home_status"]]);
    await page.keyboard.press("Tab");
    await expect(action(page, "Review pairing")).toBeFocused();
    await page.keyboard.press("Tab");
    await expect(adapter(page)).toBeFocused();
    await page.keyboard.press("End");
    await expect(adapter(page)).toHaveValue("15");
    await page.keyboard.press("Tab");
    await expect(balanced(page)).toBeFocused();
    await page.keyboard.press("Space");
    await page.keyboard.press("Tab");
    await expect(action(page, "Review test")).toBeFocused();
    await page.keyboard.press("Enter");
    await expect(adapter(page)).toHaveCount(0);
    await expect(page.getByRole("main")).toContainText("Adapter 15");
    await expect(action(page, "Review pairing")).toHaveCount(0);
    if (role === "laptop") await expect(page.getByRole("radio", { name: /GDI/ })).toBeChecked();
    expect(calls).toEqual([["home_status"], ["home_adapter_15"]]);
    await action(page, "Start live test").click();
    await expect(page.getByRole("heading")).toHaveText("Approval unavailable or declined");
    await expect(action(page, "Review pairing")).toHaveCount(0);
    await action(page, "Back to presets").click();
    await expect(action(page, "Pair devices")).toBeVisible();
    await expect(page.getByRole("radio")).toHaveCount(0);
    expect(calls).toEqual([
      ["home_status"],
      ["home_adapter_15"],
      ["live_balanced"],
      ["live_clear"],
      ["home_status"],
    ]);
  });
}

test("paired laptop runs one explicitly reviewed test then returns to the same home", async ({
  page,
}, info) => {
  await page.setViewportSize({ width: 860, height: 720 });
  await page.emulateMedia({ colorScheme: "dark" });
  const calls = await home(page, "laptop", ["paired", gpuComplete, ["idle", null, null], "paired"]);
  await balanced(page).check();
  await page.screenshot({ path: info.outputPath("home-selected.png"), fullPage: true });
  await action(page, "Review test").click();
  await expect(page.getByRole("main")).toContainText("Adapter 0");
  await page.getByRole("radio", { name: /D3D11/ }).check();
  await page.screenshot({ path: info.outputPath("home-review.png"), fullPage: true });
  expect(calls).toEqual([["home_status"]]);
  await action(page, "Start live test").click();
  await expect(page.getByRole("status")).toHaveText("Live test complete");
  await expect(page.getByRole("region", { name: "DXGI observations" })).toContainText("785 of 810 accepted");
  await expect(action(page, "Back to presets")).toBeFocused();
  await page.screenshot({ path: info.outputPath("home-result.png"), fullPage: true });
  await action(page, "Back to presets").click();
  await expect(adapter(page)).toHaveValue("0");
  await expect(action(page, "Review test")).toBeDisabled();
  await expect(page.locator("dl")).toHaveCount(0);
  expect(calls).toEqual([["home_status"], ["live_balanced_d3d11"], ["live_clear"], ["home_status"]]);
});

test("unpaired home opens native pairing only on request, then polls without launching a test", async ({
  page,
}, info) => {
  await page.setViewportSize({ width: 860, height: 720 });
  const ready = Promise.withResolvers<string>();
  const calls = await home(page, "laptop", [
    "unpaired",
    "busy",
    "busy",
    ready.promise,
    "busy",
    "review",
    "busy",
    "unpaired",
  ]);
  await expect(action(page, "Pair devices")).toBeVisible();
  await expect(page.getByRole("radio")).toHaveCount(0);
  expect(calls).toEqual([["home_status"]]);
  await page.screenshot({ path: info.outputPath("home-unpaired.png"), fullPage: true });
  await page.keyboard.press("Tab");
  await expect(action(page, "Pair devices")).toBeFocused();
  await page.keyboard.press("Enter");
  await expect.poll(() => calls.length).toBe(4);
  await expect(page.getByRole("status")).toContainText("Checking this device");
  await expect(page.getByRole("button")).toHaveCount(0);
  ready.resolve("paired");
  await expect(balanced(page)).toBeVisible();
  await expect(action(page, "Review test")).toBeDisabled();
  await action(page, "Review pairing").click();
  await expect(page.getByRole("heading")).toHaveText("Check your pairing");
  await expect(page.getByRole("radio")).toHaveCount(0);
  await action(page, "Review pairing").click();
  await expect(action(page, "Pair devices")).toBeVisible();
  expect(calls).toEqual([
    ["home_status"],
    ["home_manage"],
    ["home_status"],
    ["home_status"],
    ["home_manage"],
    ["home_status"],
    ["home_manage"],
    ["home_status"],
  ]);
});

test("adapter changes block review and preserve the confirmed number on returning from review", async ({
  page,
}, info) => {
  await page.setViewportSize({ width: 320, height: 480 });
  await page.emulateMedia({ forcedColors: "active" });
  const confirmed = Promise.withResolvers<string>();
  const calls = await home(page, "laptop", ["paired", confirmed.promise, "paired", "busy", "paired"]);
  await balanced(page).check();
  await page.screenshot({ path: info.outputPath("home-compact.png"), fullPage: true });
  const chromium = await page.context().newCDPSession(page);
  await chromium.send("Page.setFontSizes", { fontSizes: { standard: 24 } });
  await expect(page.locator("html")).toHaveCSS("font-size", "24px");
  await adapter(page).selectOption("7");
  await expect(action(page, "Review test")).toBeDisabled();
  await expect(action(page, "Review pairing")).toBeDisabled();
  await expect(balanced(page)).toBeDisabled();
  confirmed.resolve("paired");
  await expect(adapter(page)).toHaveValue("7");
  await expect(balanced(page)).toBeChecked();
  expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
  await action(page, "Review test").click();
  await action(page, "Change preset").click();
  await expect(adapter(page)).toHaveValue("7");
  await adapter(page).selectOption("9");
  await expect.poll(() => calls.length).toBe(5);
  await expect(adapter(page)).toHaveValue("7");
  await expect(page.getByRole("status")).toContainText("Adapter unchanged");
  expect(calls).toEqual([
    ["home_status"],
    ["home_adapter_7"],
    ["home_status"],
    ["home_adapter_9"],
    ["home_status"],
  ]);
});

test("home ignores private errors and requires a restart after an ambiguous adapter reply", async ({
  page,
}) => {
  const calls = await home(page, "host", [
    new Error("private diagnostic"),
    ["paired", "private"],
    "unavailable",
    "paired",
    "private",
  ]);
  for (let n = 0; n < 3; n++) {
    await expect(action(page, "Check again")).toBeVisible();
    await expect(page.getByRole("main")).not.toContainText("private");
    await expect(page.getByRole("radio")).toHaveCount(0);
    await action(page, "Check again").click();
  }
  await adapter(page).selectOption("3");
  await expect(page.getByRole("alert")).toContainText("Adapter selection unconfirmed");
  await expect(page.getByRole("main")).not.toContainText("private");
  await expect(page.getByRole("button")).toHaveCount(0);
  expect(calls).toEqual([
    ["home_status"],
    ["home_status"],
    ["home_status"],
    ["home_status"],
    ["home_adapter_3"],
  ]);
});

for (const [role, flag] of [
  ["invalid", true],
  ["host", "yes"],
] as const) {
  test(`${role} · invalid home initialization never invokes any bridge`, async ({ page }) => {
    const calls = await home(page, role, [], flag);
    await expect(page.getByRole("heading")).toHaveText("Live test unavailable");
    await expect(page.getByRole("button")).toHaveCount(0);
    expect(calls).toEqual([]);
  });
}

test("double-clicking Review cannot launch the test beneath the pointer", async ({ page }) => {
  await page.setViewportSize({ width: 860, height: 720 });
  const calls = await home(page, "laptop", ["paired"]);
  await balanced(page).check();
  await action(page, "Review test").dblclick({ position: { x: 50, y: 38 }, delay: 30 });
  expect(calls).toEqual([["home_status"]]);
  await expect(action(page, "Start live test")).toBeVisible();
});
