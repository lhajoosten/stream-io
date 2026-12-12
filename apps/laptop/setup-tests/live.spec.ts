import { expect, test, type Page } from "@playwright/test";
import { complete, gpuComplete, network } from "./mockLive";

const button = (page: Page, name: string) => page.getByRole("button", { name, exact: true });
async function confirmAction(page: Page, name = "Start live test") {
  await expect(button(page, name)).toHaveAccessibleDescription(
    `By choosing ${name}, you confirm you have permission for this test and completed the checks.`,
  );
  await expect(page.getByRole("checkbox", { name: /permission/ })).toHaveCount(0);
}
const connection = (page: Page) => page.getByRole("region", { name: "Connection measurements" });
const run = ["running", null, null];
const idle = ["idle", null, null];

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
  await confirmAction(page);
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
      [
        "complete",
        null,
        [
          "Low Latency",
          true,
          880,
          10_000_000,
          ["gdi", 810, 14_000_000, null, 18_888, null],
          15_000_000,
          network,
          0,
          567,
          [10, 4],
        ],
      ],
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
    await confirmAction(page);
    if (size === "wide") await expect(button(page, "Start live test")).toBeInViewport({ ratio: 1 });
    await expect(page.getByRole("main")).toBeFocused();
    await expect(page.getByRole("main")).toContainText("Low Latency · 5 Mbps");
    await fits(page);
    await page.keyboard.press("Tab");
    const reference = page.getByRole("radio", { name: /GDI/ });
    await expect(reference).toBeChecked();
    await expect(reference).toBeFocused();
    const checkbox = page.getByRole("checkbox", { name: /Replace/ });
    await page.keyboard.press("Tab");
    await expect(checkbox).toBeFocused();
    await expect(checkbox).not.toBeChecked();
    await page.keyboard.press("Space");
    await page.keyboard.press("Tab");
    await expect(button(page, "Change preset")).toBeFocused();
    expect(calls).toEqual([]);
    await page.keyboard.press("Tab");
    await expect(button(page, "Start live test")).toBeInViewport({ ratio: 1 });
    await page.keyboard.press("Enter");
    await expect(page.getByRole("heading", { level: 1 })).toHaveText("Live test complete");
    await expect(page.getByRole("main")).toContainText("Preset saved for this pair");
    await expect(page.locator("dl")).toContainText("54.00 paints/s");
    await expect(page.locator("dl")).toContainText("Active paint rate57.79 paints/s");
    await expect(page.locator("dl")).toContainText("Paint gap p9518.888 ms");
    await expect(page.locator("dl")).toContainText("GPU video decode4 of 10 samples active");
    await expect(page.getByRole("region", { name: "DXGI observations" })).toHaveCount(0);
    await expect(page.getByRole("main")).not.toContainText("D3D11 misses");
    await expect(connection(page)).toContainText("Arrival jitter p950.891 ms");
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
    [
      "complete",
      null,
      [
        "High Quality",
        false,
        897,
        16_000_000,
        null,
        16_000_000,
        [23_000, 0, 897, 708, 17_142, 17_142],
        1460,
        461,
        [6, 0],
      ],
    ],
  ]);
  await expect(page.getByRole("radio")).toHaveCount(3);
  await page.getByRole("radio", { name: /High Quality/ }).check();
  await button(page, "Review test").click();
  await expect(page.getByRole("checkbox")).toHaveCount(0);
  await expect(page.getByRole("radio")).toHaveCount(0);
  await expect(page.getByRole("main")).toContainText("60 seconds");
  await button(page, "Start live test").click();
  await expect(page.locator("dl")).toContainText("Laptop acknowledged completion");
  await expect(page.locator("dl")).toContainText("GPU video encode0 of 6 samples active");
  await expect(page.getByRole("main")).not.toContainText(/paint|GDI|D3D11|DXGI|Active/);
  await expect(connection(page)).toContainText("Connection · 897 pictures");
  await expect(connection(page).getByRole("listitem")).toHaveText([
    "Picture exchange latency p9523.000 ms",
    "Decoder handoff p950.708 ms",
    "Send gap p9517.142 ms",
    "Arrival gap p9517.142 ms",
    "Arrival jitter p950.000 ms",
    "Local TCP RTT snapshot0.461 ms",
    "Local TCP bytes retransmitted1460",
    "Packet loss (%)Unavailable",
  ]);
  expect(calls).toEqual([["live_high_quality"]]);
});

test("laptop · D3D11 requires explicit Start and distinguishes acceptance from DXGI observations", async ({
  page,
}) => {
  await page.setViewportSize({ width: 860, height: 720 });
  const calls = await load(page, "laptop", [gpuComplete, idle]);
  await review(page, "Balanced");
  await page.getByRole("radio", { name: /GDI/ }).focus();
  await page.keyboard.press("ArrowRight");
  const gpu = page.getByRole("radio", { name: /D3D11/ });
  await expect(gpu).toBeFocused();
  await expect(gpu).toBeChecked();
  await page.screenshot({ path: test.info().outputPath("d3d11-review.png"), fullPage: true });
  await confirmAction(page);
  expect(calls).toEqual([]);
  await button(page, "Start live test").click();
  await expect(page.locator("dl")).toContainText("DXGI submissions810 of 880 accepted");
  await expect(page.locator("dl")).toContainText("Submission rate · full test54.00 submissions/s");
  await expect(page.locator("dl")).toContainText("Active submission rate57.79 submissions/s");
  await expect(page.locator("dl")).toContainText("Submission gap p9524.123 ms");
  await expect(page.getByRole("region", { name: "DXGI observations" }).getByRole("listitem")).toHaveText([
    "Matched video presents785 of 810 accepted",
    "Valid gaps764",
    "Refresh gap p953 refresh periods",
    "Slot wait p950.832 ms",
  ]);
  await expect(connection(page)).toContainText("Picture exchange latency p9517.325 ms");
  await expect(connection(page)).toContainText("Local TCP bytes retransmitted0");
  await expect(connection(page)).toContainText("Packet loss (%)Unavailable");
  const misses = page.getByRole("region", { name: "D3D11 misses" });
  await expect(misses).toContainText("D3D11 misses · 70");
  await expect(misses).toContainText(
    "Of 35 slot readiness misses, 21 ran out of time and 12 reached the wake limit",
  );
  await expect(misses.getByRole("listitem")).toHaveText([
    "Slot not ready35",
    "DXGI busy18",
    "Occluded12",
    "Hidden4",
    "Superseded1",
    "Other0",
  ]);
  await expect(page.getByRole("main")).not.toContainText(/paint/i);
  await expect(page.getByRole("main")).toContainText("Acceptance does not confirm");
  await page.screenshot({ path: test.info().outputPath("d3d11-result.png"), fullPage: true });
  await page.setViewportSize({ width: 320, height: 480 });
  await page.emulateMedia({ forcedColors: "active" });
  await page.screenshot({ path: test.info().outputPath("d3d11-compact.png"), fullPage: true });
  const chromium = await page.context().newCDPSession(page);
  await chromium.send("Page.setFontSizes", { fontSizes: { standard: 24 } });
  await expect(page.locator("html")).toHaveCSS("font-size", "24px");
  await fits(page);
  await button(page, "Back to presets").click();
  await review(page, "Saved");
  await expect(page.getByRole("radio", { name: /GDI/ })).toBeChecked();
  expect(calls).toEqual([["live_balanced_d3d11"], ["live_clear"]]);
});

test("laptop · zero D3D11 misses are distinct from unavailable counters or timing", async ({ page }) => {
  const completed = (counts: number[] | null) => [
    "complete",
    null,
    [
      "Balanced",
      false,
      1,
      1500,
      ["d3d11", 1, null, counts, null, counts && [0, 0, 0, 0, 0, 0]],
      100_000,
      counts ? [0, null, 1, 0, null, null] : null,
      null,
      null,
      null,
    ],
  ];
  await load(page, "laptop", [completed([0, 0, 0, 0, 0, 0]), idle, completed(null)]);
  for (const total of ["0", "Unavailable"]) {
    await review(page, "Balanced");
    await page.getByRole("radio", { name: /D3D11/ }).check();
    await button(page, "Start live test").click();
    await expect(page.locator("dl")).toContainText("Active submission rateUnavailable");
    await expect(page.locator("dl")).toContainText("10.00 submissions/s");
    await expect(page.locator("dl")).toContainText("GPU video decodeUnavailable");
    const observations = page.getByRole("region", { name: "DXGI observations" });
    await expect(observations).toContainText("Refresh gap p95Unavailable");
    await expect(observations).toContainText(
      total === "0" ? "Matched video presents0 of 1 accepted" : "Matched video presentsUnavailable",
    );
    await expect(observations).toContainText(
      total === "0" ? "Slot wait p950.000 ms" : "Slot wait p95Unavailable",
    );
    await expect(connection(page)).toContainText(
      total === "0" ? "Picture exchange latency p950.000 ms" : "Picture exchange latency p95Unavailable",
    );
    await expect(connection(page)).toContainText("Arrival jitter p95Unavailable");
    await expect(connection(page)).toContainText("Local TCP bytes retransmittedUnavailable");
    const misses = page.getByRole("region", { name: "D3D11 misses" });
    await expect(misses).toContainText(`D3D11 misses · ${total}`);
    await expect(misses.getByRole("listitem")).toHaveCount(total === "0" ? 6 : 0);
    if (total === "0") await button(page, "Back to presets").click();
  }
});

for (const [reason, title] of [
  ["d3d11_unavailable", "D3D11 playback unavailable"],
  ["d3d11_device_lost", "D3D11 device lost"],
] as const) {
  test(`laptop · ${title} requires a new test to switch to GDI`, async ({ page }) => {
    await page.emulateMedia({ forcedColors: "active" });
    await page.setViewportSize({ width: 320, height: 480 });
    const calls = await load(page, "laptop", [[reason, null, null], idle, complete]);
    const chromium = await page.context().newCDPSession(page);
    await chromium.send("Page.setFontSizes", { fontSizes: { standard: 24 } });
    await review(page, "Saved");
    await page.getByRole("radio", { name: /D3D11/ }).check();
    await fits(page);
    await button(page, "Start live test").click();
    await expect(page.getByRole("status")).toHaveText(title);
    await expect(button(page, "Back to presets")).toBeFocused();
    await expect(page.getByRole("button")).toHaveCount(1);
    await expect(page.getByRole("main")).toContainText("fresh approval on both devices");
    await expect(page.locator("dl")).not.toContainText(/accepted|paint|submissions\/s/);
    await expect(page.getByRole("main")).not.toContainText(/D3D11 misses|Active submission rate/);
    await expect(connection(page)).toHaveCount(0);
    await fits(page);
    expect(calls).toEqual([["live_saved_d3d11"]]);
    await button(page, "Back to presets").click();
    await start(page);
    await expect(page.locator("dl")).toContainText("54.00 paints/s");
    expect(calls).toEqual([["live_saved_d3d11"], ["live_clear"], ["live_balanced"]]);
  });
}

test("laptop · review of a saved preset keeps D3D11 pinned through the retry", async ({ page }) => {
  const calls = await load(page, "laptop", [["failed", ["transfer", "retry"], null], gpuComplete]);
  await review(page, "High Quality");
  await page.getByRole("radio", { name: /D3D11/ }).check();
  await page.getByRole("checkbox", { name: /Replace/ }).check();
  await button(page, "Start live test").click();
  await button(page, "Review saved choice").click();
  await expect(page.getByRole("main")).toContainText("D3D11 (experimental)");
  await expect(page.getByRole("radio")).toHaveCount(0);
  await confirmAction(page, "Start retry");
  await button(page, "Start retry").click();
  await expect(page.locator("dl")).toContainText("54.00 submissions/s");
  expect(calls).toEqual([["live_save_high_quality_d3d11"], ["live_retry_saved"]]);
});

test("incompatible request offers an explicit restore without automatic fallback", async ({ page }) => {
  const calls = await load(page, "laptop", [["failed", ["connection", "retry"], null], complete]);
  await start(page, "High Quality");
  await expect(page.getByRole("heading")).toHaveText("Connection interrupted");
  await button(page, "Review saved choice").click();
  await expect(page.getByRole("checkbox")).toHaveCount(0);
  await confirmAction(page, "Start retry");
  expect(calls).toEqual([["live_high_quality"]]);
  await button(page, "Start retry").click();
  await expect(page.locator("dl")).toContainText("Balanced · 8 Mbps");
  await expect(page.getByRole("main")).toContainText("Saved preset unchanged");
  expect(calls).toEqual([["live_high_quality"], ["live_retry_saved"]]);
});

test("unavailable saved preference never downgrades or carries consent across restart", async ({ page }) => {
  const calls = await load(page, "laptop", [["failed", ["approval", "none"], null]]);
  await start(page, "Saved");
  await expect(page.locator("dl")).toContainText("Not run");
  await expect(page.getByRole("main")).toContainText("A saved choice must belong to this pair");
  await page.reload();
  await expect(button(page, "Review test")).toBeDisabled();
  expect(calls).toEqual([["live_saved"]]);
});

for (const role of ["laptop", "host"]) {
  test(`${role} · review precedes explicit Start on the right, with no implicit keyboard launch`, async ({
    page,
  }) => {
    await page.setViewportSize({ width: 860, height: 720 });
    const calls = await load(page, role, []);
    await page.getByRole("radio", { name: /Balanced/ }).check();
    await button(page, "Review test").focus();
    await page.keyboard.down("Enter");
    await expect(page.getByRole("main")).toBeFocused();
    await page.keyboard.down("Enter");
    await page.keyboard.up("Enter");
    await confirmAction(page);
    const back = button(page, "Change preset");
    const start = button(page, "Start live test");
    const left = await back.boundingBox();
    const right = await start.boundingBox();
    if (!left || !right) throw new Error();
    expect(left.x + left.width).toBeLessThan(right.x);
    expect(left.y).toBe(right.y);
    await back.click();
    await expect(button(page, "Review test")).toBeEnabled();
    expect(calls).toEqual([]);
  });

  test(`${role} · instructions cover both pending and completed approval without tracking either`, async ({
    page,
  }) => {
    const poll = Promise.withResolvers<unknown>();
    const calls = await load(page, role, [run, poll.promise]);
    await start(page, role === "laptop" ? "Saved" : "Balanced");
    await expect.poll(() => calls.length).toBe(2);
    const main = page.getByRole("main");
    await expect(main).toContainText("If approval is still pending");
    await expect(main).not.toContainText("Saved · check the local prompt");
    await expect(main).toContainText(role === "laptop" ? "Escape disconnects" : "within 60 seconds");
    await expect(main).toContainText("After both approvals, just wait for the results");
    await expect(main).toContainText("The player may take a moment to close");
    await expect(main).toContainText("Stop the test if the picture flickers");
    await expect(button(page, "Stop test")).toBeFocused();
    poll.resolve(["cancelled", null, null]);
    await expect(page.getByRole("heading")).toHaveText("Test cancelled");
    expect(calls).toEqual([[role === "laptop" ? "live_saved" : "live_balanced"], ["live_status"]]);
  });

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

test("a missing live Stop reply offers status recovery and ignores late rejection", async ({ page }) => {
  await page.clock.install();
  const poll = Promise.withResolvers<unknown>();
  const stop = Promise.withResolvers<unknown>();
  const calls = await load(page, "laptop", [run, poll.promise, stop.promise, ["cleanup", null, null]]);
  await start(page);
  await expect.poll(() => calls.length).toBe(2);
  await button(page, "Stop test").click();
  await page.clock.fastForward(5_000);
  await expect(page.getByRole("alert")).toHaveText("Test status unavailable");
  await expect(button(page, "Start live test")).toHaveCount(0);
  await button(page, "Check status").click();
  await expect(page.getByRole("heading")).toHaveText("Cleanup unconfirmed");
  stop.reject(new Error("private diagnostic"));
  poll.resolve(complete);
  await page.clock.fastForward(5_000);
  await expect(page.getByRole("heading")).toHaveText("Cleanup unconfirmed");
  await expect(page.getByRole("button")).toHaveCount(0);
  expect(calls).toEqual([["live_balanced"], ["live_status"], ["live_stop"], ["live_status"]]);
});

test("Stop overtaking a failed poll leaves the result unverified and blocks retry", async ({ page }) => {
  const poll = Promise.withResolvers<unknown>();
  const calls = await load(page, "laptop", [run, poll.promise, ["halted", null, null]]);
  await start(page);
  await expect.poll(() => calls.length).toBe(2);
  await button(page, "Stop test").click();
  await expect(page.getByRole("heading")).toHaveText("Test result unavailable");
  poll.resolve(["failed", ["transfer", "retry"], null]);
  await expect(page.getByRole("main")).toBeFocused();
  await expect(page.getByRole("main")).toContainText("close this window before trying again");
  await expect(page.locator("dl")).not.toContainText(/Not run|Failed|paints\/s/);
  await expect(page.locator("dd").filter({ hasText: "Unverified" })).toHaveCount(9);
  await expect(page.getByRole("button")).toHaveCount(0);
  expect(calls).toEqual([["live_balanced"], ["live_status"], ["live_stop"]]);
});

test("a Stop that overtakes Start prevents a late launch", async ({ page }) => {
  const opening = Promise.withResolvers<unknown>();
  const calls = await load(page, "host", [opening.promise, ["halted", null, null]]);
  await start(page);
  await button(page, "Stop test").click();
  await expect(page.getByRole("heading")).toHaveText("Test result unavailable");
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

test("unknown progress text cannot expose diagnostics or enable a retry", async ({ page }) => {
  await load(page, "laptop", [
    ["timeout", ["decode", "retry", ["inactivity", "decoder_write", "private diagnostic"]], null],
  ]);
  await start(page);
  await expect(page.getByRole("alert")).toHaveText("Test status unavailable");
  await expect(page.getByRole("main")).not.toContainText("private diagnostic");
  await expect(button(page, "Review retry")).toHaveCount(0);
  await expect(button(page, "Stop test")).toBeFocused();
});

test("forced colors and enlarged text fit small windows", async ({ page }) => {
  await page.emulateMedia({ forcedColors: "active" });
  await page.setViewportSize({ width: 320, height: 480 });
  await load(page, "laptop", [
    ["timeout", ["decode", "retry", ["inactivity", "decoder_drain", "decoder_write"]], null],
  ]);
  const chromium = await page.context().newCDPSession(page);
  await chromium.send("Page.setFontSizes", { fontSizes: { standard: 24 } });
  await expect(page.locator("html")).toHaveCSS("font-size", "24px");
  await fits(page);
  await start(page);
  await expect(page.getByRole("heading")).toHaveText("5-second inactivity limit reached");
  await expect(page.getByRole("main")).toContainText("Stopped while waiting for the decoder to finish");
  await expect(page.getByRole("main")).toContainText("checking the final playback result");
  await expect(page.getByRole("main")).toContainText("A completed write doesn’t confirm playback");
  await expect(page.getByRole("main")).toContainText("The gaming PC may report waiting");
  await expect(page.locator("dl")).toContainText("Decoder pipe write completed");
  await expect(page.locator("dl")).toContainText("DecodeTimed out");
  await expect(page.locator("dl")).toContainText("Other device’s resultUnverified");
  await expect(page.locator("dl")).not.toContainText(/painted|paints\/s|verified ·|source ticks/);
  await fits(page);
});

test("the total deadline shows the local wait and last progress without diagnosing the peer", async ({
  page,
}) => {
  const calls = await load(page, "host", [
    ["timeout", ["transfer", "retry", ["total", "ack", "send"]], null],
  ]);
  await start(page, "High Quality");
  await expect(page.getByRole("status")).toHaveText("30-second total limit reached");
  await expect(page.getByRole("main")).toContainText("Stopped while waiting for a picture acknowledgement");
  await expect(page.getByRole("main")).toContainText("Transfer and closing share one time limit");
  await expect(page.locator("dl")).toContainText("Last confirmed local stepData sent");
  await expect(page.locator("dl")).toContainText("Other device’s resultUnverified");
  await expect(button(page, "Review retry")).toBeFocused();
  await fits(page);
  expect(calls).toEqual([["live_high_quality"]]);
});

test("Stop stays reachable after a compact window scrolls to the Start button", async ({ page }) => {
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

for (const role of ["host", "laptop"]) {
  test(`${role} · one keyboard retry after a timeout requires fresh consent and never carries save`, async ({
    page,
  }) => {
    await page.setViewportSize({ width: role === "host" ? 860 : 360, height: 720 });
    const calls = await load(page, role, [
      ["timeout", ["transfer", "retry"], null],
      run,
      ["failed", ["connection", "none"], null],
      idle,
    ]);
    await review(page, "High Quality");
    if (role === "laptop") await page.getByRole("checkbox", { name: /Replace/ }).check();
    await button(page, "Start live test").focus();
    await page.keyboard.press("Enter");
    await expect(button(page, "Review retry")).toBeFocused();
    await expect(button(page, "Review retry")).toBeInViewport({ ratio: 1 });
    await fits(page);
    await page.screenshot({ path: test.info().outputPath("interruption.png"), fullPage: true });
    await expect(page.getByRole("status")).toContainText("Time limit reached");
    await expect(page.locator("dl")).toContainText("Timed out");
    await expect(page.locator("dl")).toContainText("High Quality · 12 Mbps");
    await page.keyboard.press("Enter");
    await expect(page.getByRole("main")).toBeFocused();
    await expect(page.locator("dl")).toHaveCount(0);
    await expect(page.getByRole("main")).toContainText("High Quality · 12 Mbps");
    await expect(page.getByRole("checkbox")).toHaveCount(0);
    await confirmAction(page, "Start retry");
    await fits(page);
    await page.screenshot({ path: test.info().outputPath("retry.png"), fullPage: true });
    const initial = role === "laptop" ? "live_save_high_quality" : "live_high_quality";
    expect(calls).toEqual([[initial]]);
    await page.keyboard.press("Tab");
    await expect(button(page, "Cancel retry")).toBeFocused();
    await page.keyboard.press("Tab");
    await page.keyboard.press("Enter");
    await expect(button(page, "Stop test")).toBeFocused();
    await expect(button(page, "Back to presets")).toBeFocused();
    await expect(page.getByRole("button")).toHaveCount(1);
    await expect(page.locator("dl")).toContainText("Not run");
    await page.keyboard.press("Enter");
    await expect(button(page, "Review test")).toBeDisabled();
    expect(calls).toEqual([[initial], ["live_retry"], ["live_status"], ["live_clear"]]);
    expect(await page.evaluate(() => [localStorage.length, sessionStorage.length])).toEqual([0, 0]);
  });

  test(`${role} · cancelling review clears the result without sending a start`, async ({ page }) => {
    const clearing = Promise.withResolvers<unknown>();
    const calls = await load(page, role, [["failed", ["connection", "retry"], null], clearing.promise]);
    await start(page);
    await button(page, "Review retry").click();
    await button(page, "Cancel retry").click();
    await expect(page.getByRole("heading")).toHaveText("Clearing result");
    await expect(page.getByRole("button")).toHaveCount(0);
    await expect(page.locator("dl")).toHaveCount(0);
    clearing.resolve(idle);
    await expect(button(page, "Review test")).toBeDisabled();
    expect(calls).toEqual([["live_balanced"], ["live_clear"]]);
  });

  test(`${role} · a late retry result cannot replace the next trial`, async ({ page }) => {
    const late = Promise.withResolvers<unknown>();
    const next = Promise.withResolvers<unknown>();
    const calls = await load(page, role, [
      ["failed", ["transfer", "retry"], null],
      late.promise,
      ["cancelled", null, null],
      idle,
      next.promise,
      ["cleanup", null, null],
    ]);
    await start(page);
    await button(page, "Review retry").click();
    await button(page, "Start retry").click();
    await button(page, "Stop test").click();
    await expect(page.getByRole("heading")).toHaveText("Test cancelled");
    await expect(page.getByRole("button")).toHaveCount(1);
    await button(page, "Back to presets").click();
    await start(page);
    late.resolve([
      "complete",
      null,
      [
        "Balanced",
        false,
        880,
        14_000_000,
        role === "laptop" ? ["gdi", 810, 14_000_000, null, 18_888, null] : null,
        15_000_000,
        network,
        0,
        567,
        [10, 4],
      ],
    ]);
    await expect(button(page, "Stop test")).toBeFocused();
    next.resolve(run);
    await expect(page.getByRole("heading")).toHaveText("Cleanup unconfirmed");
    await expect(page.getByRole("button")).toHaveCount(0);
    await expect(page.getByRole("main")).toBeFocused();
    await expect(page.locator("dl")).not.toContainText("paints/s");
    expect(calls).toEqual([
      ["live_balanced"],
      ["live_retry"],
      ["live_stop"],
      ["live_clear"],
      ["live_balanced"],
      ["live_status"],
    ]);
  });
}

for (const [result, headline] of [
  [["failed", ["transfer", "revoked"], null], "Access revoked on this device"],
  [["timeout", ["connection", "unverified"], null], "Time limit reached · Connection interrupted"],
  [["failed", ["approval", "none"], null], "Approval unavailable or declined"],
  [["viewer", null, null], "Player disconnected"],
] as const) {
  test(`laptop · ${headline} offers no retry or automatic restore`, async ({ page }) => {
    const calls = await load(page, "laptop", [result]);
    await start(page);
    await expect(page.getByRole("heading")).toHaveText(headline);
    await expect(button(page, "Back to presets")).toBeFocused();
    await expect(page.getByRole("button")).toHaveCount(1);
    expect(calls).toEqual([["live_balanced"]]);
  });
}

test("laptop · a failed decoder can review Saved without repeating the failed choice", async ({ page }) => {
  const calls = await load(page, "laptop", [
    ["failed", ["decode", "saved"], null],
    ["failed", ["approval", "none"], null],
  ]);
  await start(page, "High Quality");
  await expect(button(page, "Review saved choice")).toBeFocused();
  await expect(button(page, "Review retry")).toHaveCount(0);
  await page.keyboard.press("Enter");
  await expect(page.getByRole("main")).toContainText("Saved · check the local prompt");
  await button(page, "Start retry").click();
  await expect(button(page, "Back to presets")).toBeFocused();
  await expect(page.locator("dl")).toContainText("Not run");
  expect(calls).toEqual([["live_high_quality"], ["live_retry_saved"]]);
});

test("clearing a finished trial hides measurements before the bridge replies", async ({ page }) => {
  const clearing = Promise.withResolvers<unknown>();
  await load(page, "laptop", [complete, clearing.promise]);
  await start(page);
  await expect(page.locator("dl")).toContainText("paints/s");
  await button(page, "Back to presets").click();
  await expect(page.getByRole("heading")).toHaveText("Clearing result");
  await expect(page.locator("dl")).toHaveCount(0);
  await expect(page.getByRole("button")).toHaveCount(0);
  clearing.resolve(idle);
  await expect(button(page, "Review test")).toBeDisabled();
});

test("a poll cannot rearm a stopped attempt with an inconsistent retry hint", async ({ page }) => {
  const opening = Promise.withResolvers<unknown>();
  const calls = await load(page, "laptop", [
    opening.promise,
    ["stopping", null, null],
    ["failed", ["transfer", "retry"], null],
    ["cancelled", null, null],
  ]);
  await start(page);
  await button(page, "Stop test").click();
  await expect(page.getByRole("alert")).toHaveText("Test status unavailable");
  await expect(button(page, "Stop test")).toBeFocused();
  await expect(button(page, "Review retry")).toHaveCount(0);
  opening.resolve(complete);
  await button(page, "Check status").click();
  await expect(button(page, "Back to presets")).toBeFocused();
  expect(calls).toEqual([["live_balanced"], ["live_stop"], ["live_status"], ["live_status"]]);
});

test("Stop overtaking the retry blocks any delayed launch", async ({ page }) => {
  const opening = Promise.withResolvers<unknown>();
  const calls = await load(page, "host", [
    ["failed", ["transfer", "retry"], null],
    opening.promise,
    ["halted", null, null],
  ]);
  await start(page);
  await button(page, "Review retry").click();
  await button(page, "Start retry").click();
  await button(page, "Stop test").click();
  await expect(page.getByRole("heading")).toHaveText("Test result unavailable");
  opening.resolve(run);
  await expect(page.getByRole("main")).toBeFocused();
  await expect(page.getByRole("button")).toHaveCount(0);
  expect(calls).toEqual([["live_balanced"], ["live_retry"], ["live_stop"]]);
});
