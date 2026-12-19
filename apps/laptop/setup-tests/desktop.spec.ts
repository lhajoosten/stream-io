import { expect, test, type Page } from "@playwright/test";

const button = (page: Page, name: string) => page.getByRole("button", { name, exact: true });
const display = (page: Page) => page.getByRole("combobox", { name: "Display", exact: true });
const adapter = (page: Page) => page.getByRole("combobox", { name: "Adapter", exact: true });
const standard = (page: Page) => page.getByRole("radio", { name: "1080p" });
const experimental = (page: Page) => page.getByRole("radio", { name: /1440p · Experimental/ });
const highRate = (page: Page, dimensions: string) =>
  page.getByRole("radio", { name: `${dimensions} · 120 fps · 60 Mbps · Experimental`, exact: true });
const trial = (page: Page) => page.getByRole("radio", { name: "1 minute" });
const long = (page: Page) => page.getByRole("radio", { name: "60 minutes" });
const listed = [
  "listed",
  [
    [3, 2560, 1440],
    [1, 2560, 1440],
  ],
];
const running = ["running", null];
const missing = [[1, null, null, 800], null, null, null, null, null, null, null, null, null, null, null];
const laptopMissing = missing.with(0, [1, 1, null, 800]);
const sample = [850, 3000, 6000, 9275, 800];
const playback = [
  [860, 858, sample, 800],
  14_000_000,
  sample,
  sample,
  sample,
  sample,
  sample,
  sample,
  null,
  null,
  300,
  0,
];
const transport = [
  [1650, null, sample, 800],
  15_000_000,
  sample,
  sample,
  sample,
  null,
  null,
  null,
  sample,
  sample,
  null,
  1040,
];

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
    ["complete", [3600, 212123, 3877, null, 3632000, 9000000000, 34, missing]],
    "paired",
  ]);
  await expect(page.getByRole("heading")).toHaveText("Share your desktop");
  await expect(page.getByRole("main")).toBeFocused();
  await expect(trial(page)).toBeChecked();
  await expect(adapter(page)).toHaveCount(0);
  await expect(button(page, "Share desktop")).toBeDisabled();
  await expect(button(page, "Share desktop")).toBeInViewport({ ratio: 1 });
  await expect(page.getByRole("contentinfo")).toBeInViewport({ ratio: 1 });
  await expect(page.locator("style, [style]")).toHaveCount(0);
  await page.screenshot({ path: info.outputPath("desktop-host.png"), fullPage: true });
  expect(calls).toEqual([["home_status"]]);
  await page.keyboard.press("Tab");
  await expect(button(page, "Review pairing")).toBeFocused();
  await page.keyboard.press("Tab");
  await expect(button(page, "Advanced")).toBeFocused();
  await page.keyboard.press("Enter");
  await expect(adapter(page)).toHaveValue("0");
  await expect(adapter(page).getByRole("option")).toHaveCount(16);
  await page.keyboard.press("Tab");
  await expect(adapter(page)).toBeFocused();
  await page.keyboard.press("Tab");
  await expect(button(page, "Find displays")).toBeFocused();
  await page.keyboard.press("Enter");
  await expect(display(page)).toBeFocused();
  await expect(button(page, "Share desktop")).toBeDisabled();
  await expect(display(page).getByRole("option")).toHaveText(["Choose a display", "Display 3", "Display 1"]);
  await page.keyboard.press("End");
  await expect(display(page)).toHaveValue("1");
  await expect(display(page)).toHaveAccessibleDescription("2560 × 1440");
  await long(page).check();
  await expect(button(page, "Share desktop")).toHaveAccessibleDescription(/entire display.*notifications/);
  await page.screenshot({ path: info.outputPath("desktop-selected.png"), fullPage: true });
  expect(calls).toEqual([["home_status"], ["desktop_list"], ["desktop_status"]]);
  await button(page, "Share desktop").click();
  await expect(page.getByRole("heading")).toHaveText("Desktop session complete");
  await expect(page.getByRole("main")).toContainText("Display 1 · 2560 × 1440 · 60 minutes");
  await expect(page.locator("dl")).toContainText("Skipped source ticks3877");
  await expect(page.locator("dl")).not.toContainText("paints");
  await page.getByText("Frame timings", { exact: true }).click();
  await expect(page.locator("details")).toContainText("Payload rate unavailable");
  await expect(page.locator("details")).not.toContainText("GDI paint");
  await button(page, "Back to home").click();
  await expect(trial(page)).toBeChecked();
  await expect(button(page, "Share desktop")).toBeDisabled();
  await expect(display(page)).toHaveCount(0);
  expect(calls).toEqual([
    ["home_status"],
    ["desktop_list"],
    ["desktop_status"],
    ["desktop_60m_1"],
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
  await expect(page.getByRole("main")).toContainText("The app finds the paired gaming PC after you approve");
  await expect(button(page, "Review pairing")).toHaveCount(0);
  await expect(button(page, "Motion test")).toHaveCount(0);
  await expect.poll(() => calls.length).toBe(3);
  await page.screenshot({ path: info.outputPath("desktop-running.png"), fullPage: true });
  result.resolve(["complete", [60, 880, 2720, 876, 20123, 5432100, 4, playback]]);
  await expect(page.locator("dl")).toContainText("Distinct GDI paints876");
  await expect(page.locator("dl")).toContainText("Pictures exchanged880");
  await expect(page.locator("dl")).toContainText("20.1 s");
  await expect(page.locator("dl")).toContainText("H.264 payload (bytes)5432100");
  await expect(page.locator("dl")).toContainText("Longest skip between pictures4 ticks");
  await page.screenshot({ path: info.outputPath("desktop-result.png"), fullPage: true });
  const timings = page.locator("details");
  await page.getByText("Frame timings", { exact: true }).focus();
  await page.keyboard.press("Enter");
  await expect(timings.getByText("Receive to decode")).toBeVisible();
  await expect(timings).toContainText("860 captures · 20 refreshes");
  await expect(timings).toContainText("4 pictures without GDI paint");
  await expect(timings).toContainText("858 first capture paints");
  await expect(timings).toContainText("Longest skip ended at tick 800");
  await expect(timings).toContainText("Receive to reply");
  await expect(timings).toContainText("3.10 Mbps");
  await expect(timings).toContainText("14.000 s");
  await expect(timings).toContainText("850 samples");
  await expect(timings).toContainText("p95 3.000 ms · p99 6.000 ms");
  await expect(timings).toContainText("9.275 ms at tick 800");
  await expect(timings).toContainText("0.300 ms");
  await expect(timings).toContainText("0 bytes retransmitted");
  await expect(timings).not.toContainText("TLS write");
  await page.setViewportSize({ width: 320, height: 480 });
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(320);
  await button(page, "Back to home").click();
  await expect(button(page, "Pair devices")).toBeVisible();
  expect(calls).toEqual([["home_status"], ["desktop_1m_0"], ["desktop_status"], ["home_status"]]);
});

test("a laptop completion without any GDI paint withholds results and restart", async ({ page }) => {
  const calls = await home(page, "laptop", [
    "paired",
    running,
    ["complete", [60, 880, 2720, 0, 20123, 5432100, 4, missing.with(0, [1, 0, null, 800])]],
  ]);
  await button(page, "Watch desktop").click();
  await expect(page.getByRole("alert")).toHaveText("Desktop status unavailable");
  await expect(page.locator("dl")).toHaveCount(0);
  await expect(button(page, "Watch desktop")).toHaveCount(0);
  await expect(button(page, "Check status")).toBeEnabled();
  expect(calls).toEqual([["home_status"], ["desktop_1m_0"], ["desktop_status"]]);
});

for (const mode of ["missing", "rejected"] as const) {
  test(`a ${mode} desktop Stop reply keeps starts blocked until status confirms teardown`, async ({
    page,
  }) => {
    await page.clock.install();
    const poll = Promise.withResolvers<unknown>();
    const stop = Promise.withResolvers<unknown>();
    const calls = await home(page, "laptop", [
      "paired",
      running,
      poll.promise,
      stop.promise,
      ["cancelled", null],
    ]);
    await button(page, "Watch desktop").click();
    await expect.poll(() => calls.length).toBe(3);
    await button(page, "Stop").click();
    await expect.poll(() => calls.length).toBe(4);
    if (mode === "rejected") stop.reject(new Error("private diagnostic"));
    else await page.clock.fastForward(5_000);
    await expect(page.getByRole("alert")).toHaveText("Desktop status unavailable");
    await expect(button(page, "Watch desktop")).toHaveCount(0);
    await expect(button(page, "Stop")).toBeEnabled();
    await button(page, "Check status").click();
    await expect(page.getByRole("heading")).toHaveText("Stopped on this device");
    await page.clock.fastForward(5_000);
    await expect(page.getByRole("heading")).toHaveText("Stopped on this device");
    expect(calls).toEqual([
      ["home_status"],
      ["desktop_1m_0"],
      ["desktop_status"],
      ["desktop_stop"],
      ["desktop_status"],
    ]);
  });
}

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
  poll.resolve(["complete", [3600, 1, 215999, 1, 20, 200, 0, laptopMissing.with(0, [1, 1, null, null])]]);
  await expect(page.getByRole("heading")).toHaveText("Stopped on this device");
  await expect(page.locator("dl")).toHaveCount(0);
  await expect(page.getByRole("button")).toHaveCount(1);
  expect(calls).toEqual([
    ["home_status"],
    ["desktop_60m_0"],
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
  await button(page, "Advanced").click();
  await adapter(page).selectOption("4");
  await expect(button(page, "Find displays")).toBeDisabled();
  await expect(button(page, "Motion test")).toBeDisabled();
  changed.resolve("paired");
  await expect(adapter(page)).toHaveValue("4");
  await expect(adapter(page)).toBeFocused();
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
    ["desktop_1m_0"],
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
  await highRate(page, "2880 × 1800").check();
  await page.getByRole("radio", { name: "240 Mbps", exact: true }).check();
  await page.screenshot({ path: info.outputPath("desktop-compact.png"), fullPage: true });
  const chromium = await page.context().newCDPSession(page);
  await chromium.send("Page.setFontSizes", { fontSizes: { standard: 24 } });
  await expect(page.locator("html")).toHaveCSS("font-size", "24px");
  await expect(page.locator("#source-size")).toBeVisible();
  await expect(display(page)).toHaveAccessibleDescription("2560 × 1440");
  await display(page).focus();
  await display(page).scrollIntoViewIfNeeded();
  await expect(page.locator("#source-size")).toBeInViewport({ ratio: 1 });
  await page.screenshot({ path: info.outputPath("desktop-compact-large.png") });
  for (const width of [320, 639, 640, 860]) {
    await page.setViewportSize({ width, height: 480 });
    expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
    await expect(button(page, "Share desktop")).toBeEnabled();
  }
});

for (const role of ["host", "laptop"]) {
  test(`${role} · desktop screens center in spare space and reflow when resized`, async ({ page }, info) => {
    const host = role === "host";
    const result = Promise.withResolvers<unknown>();
    await page.setViewportSize({ width: 1312, height: 1018 });
    await page.emulateMedia({ colorScheme: host ? "dark" : "light" });
    const calls = await home(
      page,
      role,
      host ? ["paired", listed, running, result.promise] : ["paired", running, result.promise],
    );
    const heading = page.getByRole("heading");
    await expect(heading).toHaveText(host ? "Share your desktop" : "Watch your gaming PC");
    const main = page.getByRole("main");
    const motion = button(page, "Motion test");
    const footer = page.getByRole("contentinfo");
    const resolution = page.getByRole("radiogroup", { name: "Stream resolution" });
    const layout = () =>
      main.evaluate((element) => {
        const { left, right, width } = element.getBoundingClientRect();
        const header = document.querySelector("header")!.getBoundingClientRect();
        const footer = document.querySelector("footer")!.getBoundingClientRect();
        const sections = Array.from(element.children, (section) => section.getBoundingClientRect());
        return {
          width,
          horizontalOffset: left - (document.documentElement.clientWidth - right),
          verticalOffset: header.top - (innerHeight - footer.bottom),
          gaps: sections.slice(1).map((section, index) => section.top - sections[index].bottom),
          headerTop: header.top,
          scrollWidth: document.documentElement.scrollWidth,
          clientWidth: document.documentElement.clientWidth,
        };
      });

    const wide = await layout();
    expect(Math.abs(wide.horizontalOffset)).toBeLessThan(2);
    expect(Math.abs(wide.verticalOffset)).toBeLessThan(2);
    expect(wide.gaps).toHaveLength(3);
    expect(Math.min(...wide.gaps)).toBeGreaterThanOrEqual(12);
    await expect(footer).toBeInViewport({ ratio: 1 });
    await page.screenshot({ path: info.outputPath("desktop-wide.png") });
    const fontSize = await motion.evaluate((element) => getComputedStyle(element).fontSize);

    await page.setViewportSize({ width: 860, height: 380 });
    expect((await layout()).headerTop).toBe(0);
    await footer.scrollIntoViewIfNeeded();
    await expect(footer).toBeInViewport({ ratio: 1 });

    await page.setViewportSize({ width: 390, height: 480 });
    expect(await standard(page).evaluate((element) => element.getBoundingClientRect().top)).toBe(
      await experimental(page).evaluate((element) => element.getBoundingClientRect().top),
    );

    await page.setViewportSize({ width: 320, height: 480 });
    await page.evaluate(() => window.scrollTo(0, 0));
    const narrow = await layout();
    expect(narrow.width).toBeLessThan(wide.width);
    expect(Math.abs(narrow.horizontalOffset)).toBeLessThan(2);
    expect(narrow.scrollWidth).toBe(narrow.clientWidth);
    expect(narrow.headerTop).toBe(0);
    await expect(heading).toBeInViewport({ ratio: 1 });
    const resolutionBox = await resolution.boundingBox();
    expect(resolutionBox?.width).toBeLessThan(narrow.width);
    expect(await standard(page).evaluate((element) => element.getBoundingClientRect().top)).toBeLessThan(
      await experimental(page).evaluate((element) => element.getBoundingClientRect().top),
    );
    await expect(motion).toHaveCSS("font-size", fontSize);
    await motion.scrollIntoViewIfNeeded();
    await expect(motion).toBeInViewport({ ratio: 1 });
    expect(calls).toEqual([["home_status"]]);

    await page.setViewportSize({ width: 1312, height: 1018 });
    if (host) {
      await button(page, "Find displays").click();
      await display(page).selectOption("0");
    }
    await button(page, host ? "Share desktop" : "Watch desktop").click();
    await expect(heading).toHaveText("Desktop session in progress");
    expect(Math.abs((await layout()).verticalOffset)).toBeLessThan(2);

    result.resolve([
      "complete",
      [60, 880, 2720, host ? null : 877, 21901, 46500000, 5, host ? missing : laptopMissing],
    ]);
    await expect(heading).toHaveText("Desktop session complete");
    expect(Math.abs((await layout()).verticalOffset)).toBeLessThan(2);
  });

  test(`${role} · experimental 1440p uses an explicit request and displays only the chosen stream mode`, async ({
    page,
  }, info) => {
    await page.setViewportSize({ width: 860, height: 720 });
    const host = role === "host";
    const mixed = [
      "listed",
      [
        [1, 1920, 1080],
        [2, 2560, 1440],
      ],
    ];
    const complete = [
      "complete",
      [60, 880, 2720, host ? null : 877, 21901, 46500000, 5, host ? missing : laptopMissing],
    ];
    const calls = await home(
      page,
      role,
      host ? ["paired", mixed, running, complete, "paired"] : ["paired", running, complete, "paired"],
    );
    const start = button(page, host ? "Share desktop" : "Watch desktop");

    await expect(standard(page)).toBeChecked();
    await expect(button(page, "Advanced")).toHaveAttribute("aria-expanded", "false");
    for (const colorScheme of ["light", "dark"] as const) {
      await page.emulateMedia({ colorScheme });
      await expect(page.getByRole("contentinfo")).toBeInViewport({ ratio: 1 });
      await page.screenshot({ path: info.outputPath(`center-${role}-${colorScheme}.png`), fullPage: true });
      await page.setViewportSize({ width: 320, height: 480 });
      expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
      await page.screenshot({
        path: info.outputPath(`center-${role}-${colorScheme}-compact.png`),
        fullPage: true,
      });
      await page.setViewportSize({ width: 860, height: 720 });
    }
    await expect(start).toBeInViewport({ ratio: 1 });
    if (host) {
      await expect(experimental(page)).toBeDisabled();
      await button(page, "Find displays").click();
      await display(page).selectOption("0");
      await expect(experimental(page)).toBeDisabled();
      await expect(start).toBeEnabled();
      await display(page).selectOption("1");
      await expect(experimental(page)).toBeEnabled();
    }
    await experimental(page).check();
    await expect(experimental(page)).toBeChecked();
    await expect(start).toBeEnabled();
    await page.screenshot({ path: info.outputPath(`center-${role}-1440.png`), fullPage: true });
    await start.click();
    await expect(page.getByRole("heading")).toHaveText("Desktop session complete");
    await expect(page.getByRole("main")).toContainText("1440p stream (experimental)");
    await button(page, "Back to home").click();
    await expect(standard(page)).toBeChecked();
    expect(calls).toEqual([
      ["home_status"],
      ...(host ? [["desktop_list"]] : []),
      [host ? "desktop_1440_1m_1" : "desktop_1440_1m_0"],
      ["desktop_status"],
      ["home_status"],
    ]);
  });
}

async function expectHighRateCounts(page: Page, host: boolean) {
  await expect(page.locator("dl")).toContainText(host ? "46500000" : "18000000000");
  await expect(page.locator("dl")).toContainText(host ? "5 ticks" : "23 ticks");
  await expect(page.locator("dl")).toContainText(
    host ? "Skipped source ticks5500" : "Distinct GDI paints420000",
  );
}

async function prepareHighRateDisplays(page: Page, choices: ReturnType<typeof highRate>[]) {
  await button(page, "Find displays").click();
  await display(page).selectOption("0");
  for (const option of choices) await expect(option).toBeDisabled();
  await display(page).selectOption("1");
}

async function expectHighRateHostDetails(page: Page) {
  await page.getByText("Frame timings", { exact: true }).click();
  await expect(page.locator("details")).toContainText("TLS write");
  await expect(page.locator("details")).toContainText("Full-window ACK wait");
  await expect(page.locator("details")).toContainText("1040 bytes retransmitted");
  await expect(page.locator("details")).toContainText("TCP RTT unavailable");
}

for (const role of ["host", "laptop"]) {
  test(`${role} · high frame rate needs explicit selection and reports only the chosen profile`, async ({
    page,
  }, info) => {
    await page.setViewportSize({ width: 860, height: 720 });
    const host = role === "host";
    await page.emulateMedia({ colorScheme: host ? "light" : "dark" });
    const mixed = [
      "listed",
      [
        [1, 1920, 1080],
        [3, 2560, 1440],
      ],
    ];
    const complete = [
      "complete",
      host
        ? [60, 1700, 5500, null, 21901, 46500000, 5, transport]
        : [3600, 424000, 8000, 420000, 3610000, 18000000000, 23, laptopMissing],
    ];
    const calls = await home(page, role, ["paired", ...(host ? [mixed] : []), running, complete, "paired"]);
    const start = button(page, host ? "Share desktop" : "Watch desktop");
    const main = page.getByRole("main");
    const native = highRate(page, "2560 × 1440");
    const scaled = highRate(page, "2880 × 1600");
    const tall = highRate(page, "2880 × 1800");
    await expect(main).toContainText("GDI player · 60 fps target · 8 Mbps");
    if (host) await prepareHighRateDisplays(page, [native, scaled, tall]);
    await experimental(page).focus();
    await page.keyboard.press("ArrowRight");
    await expect(native).toBeChecked();
    await expect(main).toContainText("Requires a 2560 × 1440 PC display");
    await page.keyboard.press("ArrowRight");
    await expect(scaled).toBeFocused();
    await expect(scaled).toBeChecked();
    if (host) {
      await display(page).selectOption("0");
      await expect(scaled).toBeChecked();
      await expect(start).toBeDisabled();
      await expect(page.getByRole("alert")).toContainText("Select a 2560 × 1440 display");
      await display(page).selectOption("1");
    } else {
      await tall.check();
      await long(page).check();
    }
    await expect(main).toContainText("GDI player · 120 fps target · 60 Mbps");
    await expect(main).toContainText("scales from 2560 × 1440 with black bars");
    await expect(main).toContainText("Actual rates vary");
    await expect(start).toBeInViewport({ ratio: 1 });
    await expect(page.getByRole("contentinfo")).toBeInViewport({ ratio: 1 });
    await page.screenshot({ path: info.outputPath(`desktop-${role}-120.png`), fullPage: true });
    await start.click();
    await expect(page.getByRole("heading")).toHaveText("Desktop session complete");
    await expect(main).toContainText(
      `${host ? "2880 × 1600" : "2880 × 1800"} stream (experimental) · 120 fps target · 60 Mbps`,
    );
    await expect(main).toContainText("sustained 120 fps");
    if (host) await expectHighRateHostDetails(page);
    await expect(main).toContainText("packet loss");
    await expectHighRateCounts(page, host);
    await button(page, "Back to home").click();
    await expect(standard(page)).toBeChecked();
    await expect(trial(page)).toBeChecked();
    expect(calls).toEqual([
      ["home_status"],
      ...(host ? [["desktop_list"]] : []),
      [host ? "desktop_1600_120_1m_1" : "desktop_1800_120_60m_0"],
      ["desktop_status"],
      ["home_status"],
    ]);
  });
}

for (const role of ["host", "laptop"]) {
  test(`${role} · bitrate selection follows profile changes until the attempt ends`, async ({
    page,
  }, info) => {
    await page.setViewportSize({ width: 860, height: 720 });
    const host = role === "host";
    await page.emulateMedia({ colorScheme: host ? "light" : "dark" });
    const calls = await home(page, role, [
      "paired",
      ...(host ? [listed] : []),
      ["failed", "connection"],
      "paired",
    ]);
    if (host) {
      await button(page, "Find displays").click();
      await display(page).selectOption("1");
    }
    const group = page.getByRole("radiogroup", { name: "Bitrate" });
    const defaults = group.getByRole("radio", { name: "Profile default" });
    await expect(group).toHaveAccessibleDescription("120 and 240 Mbps are experimental");
    await expect(defaults).toBeChecked();
    await highRate(page, "2880 × 1800").check();
    await defaults.focus();
    await page.keyboard.press("ArrowRight");
    await expect(group.getByRole("radio", { name: "120 Mbps" })).toBeChecked();
    await expect(page.getByRole("main")).toContainText("120 fps target · 120 Mbps target");
    await standard(page).check();
    await expect(page.getByRole("main")).toContainText("60 fps target · 120 Mbps target");
    if (host) {
      await group.getByRole("radio", { name: "240 Mbps" }).check();
      await page.getByRole("radio", { name: /2880 × 1600 · 120 fps · 240 Mbps/ }).check();
      await long(page).check();
    }
    await expect(page.getByRole("main")).toContainText("Match all settings on both PCs");
    const target = host ? "120 fps target · 240 Mbps target" : "60 fps target · 120 Mbps target";
    await expect(page.getByRole("main")).toContainText(`GDI player · ${target}`);
    await expect(page.getByRole("contentinfo")).toBeInViewport({ ratio: 1 });
    await page.screenshot({ path: info.outputPath(`bitrate-${role}.png`), fullPage: true });
    await button(page, host ? "Share desktop" : "Watch desktop").click();
    await expect(page.getByRole("main")).toContainText(`stream (experimental) · ${target}`);
    await expect(page.getByRole("main")).toContainText("frame rate, bitrate and duration");
    await button(page, "Back to home").click();
    await expect(defaults).toBeChecked();
    await expect(page.getByRole("main")).toContainText("60 fps target · 8 Mbps target");
    expect(calls).toEqual([
      ["home_status"],
      ...(host ? [["desktop_list"]] : []),
      [host ? "desktop_b240_1600_120_60m_1" : "desktop_b120_1m_0"],
      ["home_status"],
    ]);
  });
}

test("a 120 fps decoder failure keeps the requested mode visible and never retries automatically", async ({
  page,
}) => {
  const calls = await home(page, "laptop", ["paired", ["failed", "decode"]]);
  await highRate(page, "2560 × 1440").check();
  await button(page, "Watch desktop").click();
  await expect(page.getByRole("heading")).toHaveText("Desktop session interrupted");
  await expect(page.getByRole("main")).toContainText("2560 × 1440 stream (experimental) · 120 fps target");
  await expect(page.getByRole("main")).toContainText("support this experimental H.264 profile");
  await expect(button(page, "Watch desktop")).toHaveCount(0);
  expect(calls).toEqual([["home_status"], ["desktop_1440_120_1m_0"]]);
});

test("the gaming PC shows a local encoder exit before streaming without retrying", async ({ page }) => {
  await page.setViewportSize({ width: 860, height: 720 });
  const calls = await home(page, "host", ["paired", listed, ["failed", ["encode", false, "exit_error"]]]);
  await button(page, "Find displays").click();
  await display(page).selectOption("0");
  await experimental(page).check();
  await button(page, "Share desktop").click();
  await expect(page.getByRole("heading")).toHaveText("Desktop session interrupted");
  await expect(page.getByRole("main")).toContainText("Before streaming · Encoder exited with an error (1).");
  await expect(page.getByRole("main")).toContainText("Keep the approved display connected and visible.");
  await expect(button(page, "Back to home")).toBeInViewport({ ratio: 1 });
  expect(calls).toEqual([["home_status"], ["desktop_list"], ["desktop_1440_1m_0"]]);
});

test("the gaming PC reports when no desktop discovery port is available", async ({ page }) => {
  const calls = await home(page, "host", ["paired", listed, ["failed", "host_discovery_port_in_use"]]);
  await button(page, "Find displays").click();
  await display(page).selectOption("0");
  await button(page, "Share desktop").click();
  await expect(page.getByRole("heading")).toHaveText("Desktop session interrupted");
  await expect(page.getByRole("main")).toContainText(
    "Windows could not open any of the gaming PC’s desktop discovery ports.",
  );
  await expect(page.getByRole("main")).toContainText(
    "Close any other Stream I/O pairing or sharing sessions",
  );
  expect(calls).toEqual([["home_status"], ["desktop_list"], ["desktop_1m_0"]]);
});

test("choosing a smaller display cannot silently downgrade the stream", async ({ page }, info) => {
  await page.setViewportSize({ width: 860, height: 720 });
  const calls = await home(page, "host", [
    "paired",
    [
      "listed",
      [
        [2, 1920, 1080],
        [5, 2560, 1440],
      ],
    ],
    ["failed", "connection"],
    "paired",
  ]);
  await button(page, "Find displays").click();
  await display(page).selectOption("1");
  await standard(page).focus();
  await page.keyboard.press("ArrowRight");
  await expect(experimental(page)).toBeFocused();
  await expect(experimental(page)).toBeChecked();
  await long(page).check();
  await display(page).selectOption("0");
  await expect(display(page)).toHaveAccessibleDescription("1920 × 1080");
  await expect(experimental(page)).toBeDisabled();
  await expect(standard(page)).not.toBeChecked();
  await expect(button(page, "Share desktop")).toBeDisabled();
  await expect(page.getByRole("alert")).toContainText("Select a 2560 × 1440 display or choose 1080p");
  await page.screenshot({ path: info.outputPath("desktop-incompatible.png"), fullPage: true });
  await display(page).selectOption("1");
  await button(page, "Share desktop").click();
  await expect(page.getByRole("main")).toContainText("the paired addresses on your private network");
  await expect(page.getByRole("main")).toContainText(
    "choose the same resolution, frame rate, bitrate and duration",
  );
  await expect(page.getByRole("main")).toContainText("60 minutes · 1440p stream");
  await button(page, "Back to home").click();
  await expect(standard(page)).toBeChecked();
  await expect(trial(page)).toBeChecked();
  await expect(display(page)).toHaveCount(0);
  expect(calls).toEqual([["home_status"], ["desktop_list"], ["desktop_1440_60m_1"], ["home_status"]]);
});

test("laptop explicitly starts a long experimental session and can stop while waiting for approval", async ({
  page,
}) => {
  const launch = Promise.withResolvers<unknown>();
  const calls = await home(page, "laptop", [
    "paired",
    launch.promise,
    ["stopping", null],
    ["cancelled", null],
  ]);
  await experimental(page).check();
  await long(page).check();
  await button(page, "Watch desktop").click();
  await expect(page.getByRole("main")).toContainText("separate Windows prompt");
  await button(page, "Stop").click();
  launch.resolve(["running", null]);
  await expect(page.getByRole("heading")).toHaveText("Stopped on this device");
  expect(calls).toEqual([["home_status"], ["desktop_1440_60m_0"], ["desktop_stop"], ["desktop_status"]]);
});

for (const role of ["host", "laptop"]) {
  test(`${role} · hardware motion Start and retry each approve one attempt, with no second prompt`, async ({
    page,
  }, info) => {
    await page.setViewportSize({ width: 860, height: 720 });
    await page.emulateMedia({ colorScheme: role === "host" ? "light" : "dark" });
    const progress = Promise.withResolvers<unknown>();
    const calls = await home(page, role, [
      "paired",
      ["running", null, null],
      progress.promise,
      ["cancelled", null, null],
    ]);
    await button(page, "Motion test").click();
    await expect(button(page, "Advanced")).toHaveAttribute("aria-expanded", "false");
    await page.getByRole("radio", { name: /Balanced/ }).check();
    await page.screenshot({ path: info.outputPath(`motion-${role}.png`), fullPage: true });
    await button(page, "Review test").dblclick({ delay: 25 });
    const start = button(page, "Start live test");
    const main = page.getByRole("main");
    await expect(start).toHaveAccessibleDescription(
      /Start live test approves one motion test on this device/,
    );
    await expect(main).not.toContainText(/prompt|dialog/i);
    await expect(start).toBeInViewport({ ratio: 1 });
    await page.screenshot({ path: info.outputPath(`review-${role}.png`), fullPage: true });
    expect(calls).toEqual([["home_status"]]);
    await start.focus();
    await page.keyboard.down("Enter");
    await page.keyboard.down("Enter");
    await page.keyboard.up("Enter");
    await expect(button(page, "Stop test")).toBeFocused();
    await expect(main).not.toContainText(/prompt|dialog/i);
    await expect.poll(() => calls.length).toBe(3);
    progress.resolve(["failed", ["connection", "retry", null], null]);
    await button(page, "Review retry").click();
    const retry = button(page, "Start retry");
    await expect(retry).toHaveAccessibleDescription(/Start retry approves one motion test on this device/);
    await expect(main).not.toContainText(/prompt|dialog/i);
    expect(calls).toEqual([["home_status"], ["live_balanced"], ["live_status"]]);
    await retry.click();
    await expect(button(page, "Back to presets")).toBeVisible();
    expect(calls).toEqual([["home_status"], ["live_balanced"], ["live_status"], ["live_retry"]]);
  });
}

test("hardware motion review explains the saved-preset requirement without a second approval", async ({
  page,
}) => {
  const calls = await home(page, "laptop", ["paired"]);
  await button(page, "Motion test").click();
  await page.getByRole("radio", { name: /Saved/ }).check();
  await button(page, "Review test").click();
  await expect(page.getByRole("main")).toContainText("Match the gaming PC to this pair’s saved preset");
  await expect(page.getByRole("main")).not.toContainText(/prompt|dialog/i);
  expect(calls).toEqual([["home_status"]]);
});

test("a private home still requires a separate motion approval", async ({ page }) => {
  const calls = await home(
    page,
    "host",
    ["paired", ["running", null, null], ["cancelled", null, null]],
    false,
  );
  await page.getByRole("radio", { name: /Balanced/ }).check();
  await button(page, "Review test").click();
  await expect(page.getByRole("main")).toContainText("Check the local prompt on each device");
  await button(page, "Start live test").click();
  await expect(page.getByRole("main")).toContainText("check the separate prompt on this device");
  await expect(button(page, "Back to presets")).toBeVisible();
  expect(calls).toEqual([["home_status"], ["live_balanced"], ["live_status"]]);
});

test("completed desktop report exposes local paint cadence and numeric evidence without identity", async ({
  page,
}) => {
  const events = [
    [5, 800, 17, 1],
    [6, 800, 21, 0],
    [7, 800, 2345, 0],
  ];
  const history = [3, [0, 0, 0, 0, 0, 0, 0], events, [857, 17000, 18500, 20000, 800], 14_000_000, events];
  await home(page, "laptop", [
    "paired",
    ["running", null, null],
    ["complete", [60, 880, 2720, 876, 20123, 5432100, 4, playback], history],
    "paired",
  ]);
  await button(page, "Watch desktop").click();
  await page.getByText("Local frame history").click();
  await expect(page.locator("p").filter({ hasText: "First capture paints: 61.21/s" })).toBeVisible();
  await expect(page.locator("p").filter({ hasText: "First paint gaps: 857 samples" })).toBeVisible();
  const report = page.getByLabel("Comparison report");
  await expect(report).toHaveValue(/GPU readback · 1 pending/);
  await expect(report).toHaveValue(/"tcpRttUs":300/);
  await expect(report).toHaveValue(/"worstTick":800/);
  await expect(report).not.toHaveValue(/Adapter|DISPLAY|paired/);
  await report.focus();
  await page.keyboard.press("Control+a");
  expect(
    await report.evaluate(
      (element: HTMLTextAreaElement) =>
        element.selectionEnd - element.selectionStart === element.value.length,
    ),
  ).toBe(true);
  await page.setViewportSize({ width: 320, height: 480 });
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(320);
  await button(page, "Back to home").click();
  await expect(report).toHaveCount(0);
});

test("interrupted desktop report keeps the timeout and shows only observed host events", async ({ page }) => {
  const events = [
    [11, 0, 40, 1],
    [17, 0, 40, 1],
    [12, 0, 500, 0],
  ];
  await home(page, "host", [
    "paired",
    listed,
    running,
    [
      "timeout",
      "transfer",
      [3, [0, 0, 0, 0, 0, 1, 0], events, null, null, [events[0], events[2], events[1]]],
    ],
  ]);
  await button(page, "Find displays").click();
  await display(page).selectOption("0");
  await button(page, "Share desktop").click();
  await expect(page.getByRole("heading")).toHaveText("Desktop session timed out");
  await page.getByText("Local frame history").click();
  await expect(page.locator("p").filter({ hasText: "Last observed: Tick 0 · ACK age" })).toBeVisible();
  await expect(page.getByText("Capture markers unavailable", { exact: true })).toBeVisible();
  await expect(page.getByLabel("Comparison report")).toHaveValue(/"stage":"transfer"/);
  await expect(page.getByLabel("Comparison report")).toHaveValue(/Oldest age · 1 outstanding/);
  await expect(page.getByText("Frame timings")).toHaveCount(0);
  await expect(button(page, "Back to home")).toBeEnabled();
});

test("opt-in survives returning home and the laptop exports one archive including partial attempts", async ({
  page,
}) => {
  const history = [0, [0, 0, 0, 0, 0, 0, 0], [], null, null, [], "pending"];
  const calls = await home(page, "laptop", [
    "paired",
    running,
    ["timeout", "transfer", history],
    [3, 2, 123456],
    "paired",
    [0, 0, 0],
  ]);
  const collect = page.getByRole("checkbox", { name: "Collect diagnostics" });
  await expect(collect).not.toBeChecked();
  await collect.check();
  await highRate(page, "2560 × 1440").check();
  await button(page, "Watch desktop").click();
  await expect(page.getByText(/Missing reports retry/)).toBeVisible();
  await button(page, "Export diagnostics ZIP").click();
  await expect(page.getByText(/2 of 3 runs paired.*Stream-IO-123456.zip/)).toBeVisible();
  await button(page, "Back to home").click();
  await expect(collect).toBeChecked();
  await button(page, "Export diagnostics ZIP").click();
  await expect(page.getByText(/No saved trials/)).toBeVisible();
  expect(calls).toEqual([
    ["home_status"],
    ["desktop_collect_1440_120_1m_0"],
    ["desktop_status"],
    ["desktop_export"],
    ["home_status"],
    ["desktop_export"],
  ]);
});

test("host can enable collection without exposing export", async ({ page }) => {
  const calls = await home(page, "host", ["paired", listed, running, ["cancelled", null]]);
  await expect(button(page, "Export diagnostics ZIP")).toHaveCount(0);
  await page.getByRole("checkbox", { name: "Collect diagnostics" }).check();
  await button(page, "Find displays").click();
  await display(page).selectOption("0");
  await button(page, "Share desktop").click();
  await expect(page.getByRole("heading")).toHaveText("Stopped on this device");
  expect(calls).toContainEqual(["desktop_collect_1m_0"]);
});

for (const role of ["host", "laptop"] as const) {
  test(`${role} can recover interrupted reports without launching media`, async ({ page }) => {
    const host = role === "host";
    const calls = await home(page, role, [
      "paired",
      running,
      [host ? "synced" : "sync_partial", null, null],
      host ? [0, 0, 123, 2] : [2, 1, 123, 1],
    ]);
    await expect(button(page, "Sync saved reports")).toHaveCount(0);
    await page.getByRole("checkbox", { name: "Collect diagnostics" }).check();
    await button(page, "Sync saved reports").click();
    await expect(page.getByRole("heading")).toHaveText(
      host ? "Report sync complete" : "Some reports are still missing",
    );
    await button(page, host ? "Save host ZIP" : "Export diagnostics ZIP").click();
    await expect(page.getByText(/host-only reports.*Stream-IO-123.zip/)).toBeVisible();
    expect(calls).toEqual([
      ["home_status"],
      ["desktop_sync"],
      ["desktop_status"],
      [host ? "desktop_host_export" : "desktop_export"],
    ]);
  });
}

test("laptop switches test bitrate and repeats from the result", async ({ page }) => {
  const calls = await home(page, "laptop", [
    "paired",
    running,
    ["failed", "connection"],
    running,
    ["complete", [15, 1800, 0, 1800, 15020, 90000000, 0, laptopMissing.with(0, [1800, 1800, null, null])]],
    running,
    ["cancelled", null],
  ]);
  await button(page, "Test series").click();
  await button(page, "Run at 60 Mbps").click();
  await expect(button(page, "Repeat at 60 Mbps")).toBeVisible();
  await button(page, "Run at 120 Mbps").click();
  await expect(page.getByRole("heading")).toHaveText("Test complete");
  await button(page, "Repeat at 120 Mbps").click();
  await expect(page.getByRole("heading")).toHaveText("Test interrupted");
  expect(calls).toEqual([
    ["home_status"],
    ["desktop_test_60"],
    ["desktop_status"],
    ["desktop_test_120"],
    ["desktop_status"],
    ["desktop_test_120"],
    ["desktop_status"],
  ]);
});

test("host grants the selected display once and can disarm while idle", async ({ page }) => {
  const calls = await home(page, "host", ["paired", listed, running, ["cancelled", null]]);
  await button(page, "Test series").click();
  await expect(button(page, "Allow laptop tests")).toBeDisabled();
  await button(page, "Find displays").click();
  await display(page).selectOption("1");
  await button(page, "Allow laptop tests").click();
  await button(page, "Stop allowing tests").click();
  await expect(page.getByRole("heading")).toHaveText("Laptop tests disabled");
  expect(calls).toEqual([["home_status"], ["desktop_list"], ["desktop_allow_1"], ["desktop_stop"]]);
});

for (const reason of ["cleanup", "busy", "unavailable"] as const) {
  test(`test series blocks further commands after ${reason}`, async ({ page }) => {
    const calls = await home(page, "laptop", ["paired", [reason, null]]);
    await button(page, "Test series").click();
    await button(page, "Run at 60 Mbps").click();
    await expect(
      page.getByText("Check that both devices have stopped and reopen Stream I/O before testing again."),
    ).toBeVisible();
    await expect(button(page, "Run at 60 Mbps")).toHaveCount(0);
    await expect(button(page, "Run at 120 Mbps")).toHaveCount(0);
    await expect(button(page, "Back to home")).toHaveCount(0);
    expect(calls).toEqual([["home_status"], ["desktop_test_60"]]);
  });
}

for (const role of ["host", "laptop"] as const) {
  for (const [label, command] of [
    ["5 minutes", "5m"],
    ["15 minutes", "15m"],
  ] as const) {
    test(`${role} explicitly selects ${label} for desktop sharing`, async ({ page }) => {
      await page.setViewportSize({ width: 320, height: 480 });
      const calls = await home(
        page,
        role,
        role === "host" ? ["paired", listed, running] : ["paired", running],
      );
      const group = page.getByRole("radiogroup", { name: "Duration" });
      await expect(group.getByRole("radio")).toHaveCount(4);
      await expect(trial(page)).toBeChecked();
      await page.emulateMedia({ forcedColors: "active" });
      await expect(trial(page).locator("..").locator("svg")).toBeVisible();
      for (const width of [320, 860]) {
        await page.setViewportSize({ width, height: 720 });
        for (const choice of ["1 minute", "5 minutes", "15 minutes", "60 minutes"]) {
          const radio = group.getByRole("radio", { name: choice, exact: true });
          await expect(radio).toBeVisible();
          const fits = await radio.evaluate((node) => {
            const box = node.parentElement;
            return !!box && box.scrollWidth <= box.clientWidth && box.scrollHeight <= box.clientHeight;
          });
          expect(fits).toBe(true);
        }
      }
      if (role === "host") {
        await button(page, "Find displays").click();
        await display(page).selectOption("0");
      }
      await group.getByRole("radio", { name: label, exact: true }).check();
      await button(page, role === "host" ? "Share desktop" : "Watch desktop").click();
      expect(calls).toContainEqual([`desktop_${command}_0`]);
    });
  }
}
