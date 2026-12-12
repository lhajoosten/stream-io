import { expect, test, type Page } from "@playwright/test";
import { Session, rate, stale } from "../src/insights/history";
import { explain, fixtureHealth, replay, type Example } from "../src/insights/examples";

test("grades only complete continuous windows and requires sustained failure and recovery", () => {
  const values = [10, 10, 10, 10, 10, 0, 0, 0, 0, 0, 10, 10, 10, 10, 10, 10, 10];
  const samples = values.map((presented, i) => ({ presented, elapsedMs: 1000 * (i + 1) }));
  expect(samples.map((_, i) => fixtureHealth(samples.slice(0, i + 1)))).toEqual([
    "Unknown",
    "Unknown",
    "Unknown",
    "Unknown",
    "Stable",
    "Stable",
    "Unstable",
    "Unstable",
    "Unstable",
    "Unstable",
    "Unstable",
    "Unstable",
    "Unstable",
    "Unstable",
    "Unstable",
    "Unstable",
    "Stable",
  ]);
  expect(fixtureHealth([...samples, { elapsedMs: 18_000 }])).toBe("Unknown");
  expect(fixtureHealth([...samples, { elapsedMs: 19_000, presented: 10 }])).toBe("Unknown");
});

test("describes only observed symptoms and keeps idle, missing and stale readings unknown", () => {
  const cases: [Example, string, string][] = [
    ["Slow encoding", "Unstable", "Encoding fell behind"],
    ["Slow delivery", "Unstable", "Fewer frames arrived"],
    ["Slow decoding", "Unstable", "Decoding fell behind"],
    ["Presentation stall", "Unstable", "Presentation stalled"],
    ["Idle source", "Unknown", "No new frames at the source"],
    ["Overlapping symptoms", "Unstable", "Several stages slowed down"],
    ["Missing measurements", "Unknown", "Insufficient data"],
    ["Stale measurements", "Unknown", "Measurements are stale"],
    ["Recovered playback", "Stable", "Playback looks steady"],
  ];
  for (const [name, expectedHealth, expectedExplanation] of cases) {
    const { reading, health } = replay(name);
    expect(health).toBe(expectedHealth);
    expect(explain(reading, true, false)[0]).toBe(expectedExplanation);
  }
  expect(explain(replay("Slow delivery").reading, true, false)[1]).toContain("Packet loss is unknown");
});

test("bounds history, freezes the mark and distinguishes measured zero from stale and missing", () => {
  const session = new Session("play", 100);
  expect(explain(session.inspect(100), false, true)[0]).toBe("Insufficient data");
  session.record({ elapsedMs: 500, presented: 0 }, 600);
  session.record({ elapsedMs: 500, presented: 10 }, 600); // duplicate
  session.record({ elapsedMs: 400, presented: 12 }, 600); // reordered
  session.record({ elapsedMs: 1000, presented: 12 }, 600); // future
  const mark = session.inspect(600);
  expect(rate(mark.intervals.at(-1))).toBe(0);
  expect(stale(session.inspect(3600))).toBe(false);
  expect(stale(session.inspect(3601))).toBe(true);
  session.record({ elapsedMs: 4000, presented: -1 }, 4100);
  expect(rate(session.inspect(4100).intervals.at(-1))).toBeUndefined();
  for (let i = 5; i <= 500; i++) {
    session.record({ elapsedMs: 1000 * i, presented: 10 }, 1000 * i + 100);
  }
  expect(session.inspect(500_100).intervals).toHaveLength(5);
  expect(session.inspect(1_100_100).intervals).toHaveLength(0);
  expect(mark.intervals).toHaveLength(1);
  expect(rate(mark.intervals.at(-1))).toBe(0);
});

test("keeps only safe aggregate fields and fixed reasons in a terminal summary", () => {
  const session = new Session("test", 0);
  const event = { elapsedMs: 1500, presented: 15, privateField: "canary" };
  session.record(event, 1500);
  expect(JSON.stringify(session.inspect(1500))).not.toContain("canary");
  session.record({ elapsedMs: 2000 }, 2000);
  expect(session.finish("Connection lost", 2500)).toEqual({
    kind: "test",
    reason: "Connection lost",
    interruptions: 1,
    elapsedMs: 2500,
    updates: 15,
    observedMs: 1500,
  });
  const clean = new Session("play", 2500);
  expect(clean.inspect(2500).intervals).toHaveLength(0);
  expect(clean.finish("Disconnected", 3000)).toMatchObject({
    updates: 0,
    observedMs: 0,
    interruptions: 0,
    elapsedMs: 500,
  });
  expect(clean.finish("canary", 3000).reason).toBe("Session ended");
});

async function choose(page: Page, ...steps: string[]) {
  for (const name of steps) await page.getByRole("button", { name, exact: true }).click();
}

async function pair(page: Page) {
  await page.goto("/");
  await choose(
    page,
    "Everyday play",
    "Pair a PC",
    "Continue on gaming PC",
    "Compare on laptop",
    "Confirm PC",
    "Switch to gaming PC",
    "Confirm laptop",
  );
}

async function approve(page: Page) {
  await page.clock.install({ time: new Date("2026-01-02T00:00:00Z") });
  await pair(page);
  await choose(page, "Return home", "Connect", "Review on gaming PC");
  await page.clock.pauseAt(new Date("2026-01-02T00:01:00Z"));
  await choose(page, "Approve sharing");
}

test("host stop before opening the player replaces the previous timeout", async ({ page }) => {
  await approve(page);
  await choose(page, "View on laptop", "Simulate", "Timeout");
  await page.clock.runFor(650);
  await choose(page, "Last session");
  await expect(page.getByRole("heading", { name: "Connection timed out" })).toBeVisible();
  await choose(page, "Back to home", "Connect");
  await page.clock.runFor(750);
  await choose(page, "Review on gaming PC", "Approve sharing", "Stop sharing");
  await page.clock.runFor(750);
  await choose(page, "Laptop", "Last session");
  await expect(page.getByRole("heading", { name: "Host stopped sharing" })).toBeVisible();
  await expect(page.getByText("Interruptions").locator("..")).toContainText("1");
  await expect(page.getByText(/No local animation samples/)).toBeVisible();
  await expect(page.getByText("Unavailable", { exact: true })).toHaveCount(3);
  await choose(page, "Clear");
  await expect(page.getByRole("button", { name: "Last session" })).toHaveCount(0);
});

test("display loss before viewing waits for confirmed cleanup and counts one interruption", async ({
  page,
}) => {
  await approve(page);
  await page.getByText("Simulation controls").click();
  await page.getByLabel("Delay cleanup confirmation").check();
  await choose(page, "Remove selected display");
  await page.clock.runFor(3750);
  const last = page.getByRole("button", { name: "Last session" });
  await expect(last).toHaveCount(0);
  await choose(page, "Retry cleanup");
  await expect(last).toHaveCount(0);
  await page.clock.runFor(750);
  await choose(page, "Laptop", "Last session");
  await expect(page.getByRole("heading", { name: "Display unavailable" })).toBeVisible();
  await expect(page.getByText("Elapsed time").locator("..")).toContainText("00:04");
  await expect(page.getByText("Interruptions").locator("..")).toContainText("1");
  await expect(page.getByText(/No local animation samples/)).toBeVisible();
});

test("revoking a share before viewing keeps only an anonymous terminal result", async ({ page }) => {
  await approve(page);
  await choose(page, "Revoke laptop access", "Confirm revocation");
  await page.clock.runFor(750);
  await choose(page, "Laptop", "Last session");
  await expect(page.getByRole("heading", { name: "Access revoked" })).toBeVisible();
  await expect(page.getByText("Interruptions").locator("..")).toContainText("1");
  await expect(page.locator(".ins-card")).not.toContainText(/Gaming PC|Laptop/);
  await choose(page, "Back to home");
  await expect(page.getByRole("button", { name: "Pair a PC" })).toBeVisible();
});

test("a declined request keeps the last disconnect, but invalidated cleanup after approval does not", async ({
  page,
  context,
}) => {
  await approve(page);
  await choose(page, "Laptop", "Disconnect");
  await page.clock.runFor(750);
  await choose(page, "Connect");
  await page.clock.runFor(750);
  await choose(page, "Review on gaming PC", "Decline", "Last session");
  await expect(page.getByRole("heading", { name: "Disconnected" })).toBeVisible();
  await expect(page.getByText("Interruptions").locator("..")).toContainText("0");
  await expect(page.getByText(/No local animation samples/)).toBeVisible();

  await choose(page, "Back to home", "Connect");
  await page.clock.runFor(750);
  await choose(page, "Review on gaming PC", "Approve sharing", "Stop sharing");
  const other = await context.newPage();
  await other.goto("/");
  await choose(other, "Host center", "Revoke laptop access", "Confirm revocation");
  await expect(page.getByRole("status")).toContainText("practice pairing changed");
  await page.clock.runFor(750);
  await expect(page.getByRole("button", { name: "Last session" })).toHaveCount(0);
});

test("forgetting an active share from the laptop is a voluntary end", async ({ page }) => {
  await approve(page);
  await choose(page, "Laptop", "Forget this PC", "Confirm forget");
  await page.clock.runFor(750);
  await choose(page, "Last session");
  await expect(page.getByRole("heading", { name: "PC forgotten" })).toBeVisible();
  await expect(page.getByText("Interruptions").locator("..")).toContainText("0");
});

test("approval starts the timeline while only the viewed scene contributes animation samples", async ({
  page,
}) => {
  await page.emulateMedia({ reducedMotion: "reduce" });
  await approve(page);
  await page.clock.runFor(8000);
  await choose(page, "Laptop", "View on laptop");
  await page.clock.runFor(1500);
  await choose(page, "Diagnostics");
  const dialog = page.getByRole("dialog", { name: "Diagnostics" });
  await dialog.getByRole("button", { name: "Mark a stutter" }).click();
  await expect(dialog.getByRole("status")).toContainText("Marked at 00:09");
  await expect(dialog).toContainText("Sample under 1 s before mark");
  await expect(dialog.locator(".ins-rates strong")).toHaveText("0 updates/s");
  await page.keyboard.press("Escape");
  await choose(page, "Disconnect");
  await page.clock.runFor(650);
  await choose(page, "Last session");
  await expect(page.getByText("Elapsed time").locator("..")).toContainText("00:10");
  await expect(page.getByText(/averaged 0 updates\/s over 1.0 s of samples/)).toBeVisible();
});

test("marks once without interrupting play, replaces the snapshot and returns to current readings", async ({
  page,
}) => {
  await approve(page);
  await choose(page, "View on laptop");
  const mark = page.getByRole("button", { name: "Mark a stutter" });
  const status = page.locator(".sp-mark-status");
  const dialog = page.getByRole("dialog", { name: "Diagnostics" });
  const storage = () => page.evaluate(() => JSON.stringify([localStorage, sessionStorage]));
  const before = await storage();
  await status.evaluate((node) => {
    const observer = new MutationObserver(() => {
      node.dataset.changes = String(Number(node.dataset.changes ?? 0) + 1);
    });
    observer.observe(node, { childList: true, characterData: true, subtree: true });
  });
  await page.getByRole("button", { name: "Pause motion" }).focus();
  await page.keyboard.press("Tab");
  await expect(mark).toBeFocused();
  await page.keyboard.down("Enter");
  await page.clock.runFor(1200);
  await page.keyboard.down("Enter");
  await page.keyboard.up("Enter");
  await expect(mark).toBeFocused();
  await expect(status).toContainText("Marked at 00:00");
  await expect(status).toHaveAttribute("data-changes", "1");
  await expect(dialog).toHaveCount(0);
  await choose(page, "Diagnostics");
  await expect(dialog).toContainText("No sample yet");
  await expect(dialog).toContainText("Unknown · missing");
  await expect(dialog).toContainText("Insufficient data");
  await page.keyboard.press("Escape");
  await page.clock.runFor(1000);
  await mark.press("Space");
  await expect(mark).toBeFocused();
  await expect(status).toContainText("Marked at 00:02");
  await page.clock.runFor(1500);
  await expect(status).toHaveAttribute("data-changes", "2");
  await expect(page.locator(".sp-cadence")).toContainText(/[1-9]\d* updates\/s/);
  await page.getByRole("button", { name: "Pause motion" }).press("Enter");
  await page.clock.runFor(6500);
  await choose(page, "Diagnostics");
  await expect(dialog.getByRole("status")).toContainText("Marked at 00:02");
  await expect(dialog).toContainText("Health · Unknown");
  await expect(dialog.getByRole("listitem")).toHaveCount(2);
  await expect(dialog.locator(".ins-rates strong")).toHaveText(/[1-9]\d* updates\/s/);
  await choose(page, "Return to now");
  await expect(dialog.getByRole("listitem")).toHaveCount(5);
  await expect(dialog.locator(".ins-rates strong")).toHaveText("0 updates/s");
  await page.keyboard.press("Escape");
  await expect(status).toBeEmpty();
  expect(await storage()).toBe(before);

  await mark.press("Enter");
  // The oldest interval was at 6 s. Expire it while Diagnostics is closed.
  await page.clock.fastForward(596_000);
  await expect(status).toBeEmpty();
  await expect(mark).toBeFocused();
  await mark.press("Enter");
  await expect(status).not.toBeEmpty();
  await page.keyboard.press("Tab");
  await choose(page, "Disconnect");
  await page.clock.resume();
  await choose(page, "Last session");
  await expect(page.getByRole("main")).not.toContainText("Marked at");
  await choose(page, "Back to home", "Connect", "Review on gaming PC", "Approve sharing", "View on laptop");
  await expect(status).toBeEmpty();
  await choose(page, "Diagnostics");
  await expect(dialog).not.toContainText("Marked at");
});

test("keeps the mark, simulation label and disconnect accessible in compact fullscreen", async ({
  page,
}, testInfo) => {
  await pair(page);
  await choose(page, "Return home", "Connect", "Review on gaming PC", "Approve sharing", "View on laptop");
  await page.emulateMedia({ reducedMotion: "reduce", forcedColors: "active" });
  await choose(page, "Fullscreen");
  const mark = page.getByRole("button", { name: "Mark a stutter" });
  const disconnect = page.getByRole("button", { name: "Disconnect" });
  for (const [width, height, zoom] of [
    [600, 400, 1],
    [320, 750, 1],
    [1280, 720, 2],
  ]) {
    await page.setViewportSize({ width, height });
    await page.evaluate((scale) => {
      document.documentElement.style.zoom = String(scale);
    }, zoom);
    await mark.press("Enter");
    await expect(mark).toBeFocused();
    await expect(mark).toBeInViewport({ ratio: 1 });
    await expect(page.getByRole("button", { name: "Resume motion" })).toBeVisible();
    const label = page.getByText("Simulated play", { exact: true });
    await expect(label).toBeInViewport({ ratio: 1 });
    const badge = (await label.boundingBox())!;
    const simulate = page.getByRole("button", { name: "Simulate", exact: true });
    expect((await simulate.boundingBox())!.x).toBeGreaterThan(badge.x + badge.width);
    await expect(page.locator(".sp-mark-status")).toContainText("Marked at");
    expect(await page.locator(".sp-live").evaluate((node) => node.scrollWidth <= node.clientWidth)).toBe(
      true,
    );
    for (let i = 0; i < 4; i++) await page.keyboard.press("Tab");
    await expect(disconnect).toBeFocused();
    await expect(disconnect).toBeInViewport({ ratio: 1 });
    await page.screenshot({ path: testInfo.outputPath(`mark-fullscreen-${width}.png`) });
  }
  await page.keyboard.press("Enter");
  await expect(page.getByRole("button", { name: "Connect", exact: true })).toBeVisible();
});

test("keeps keyboard focus in view when marking a stutter at 200% zoom", async ({ page }) => {
  await page.setViewportSize({ width: 1366, height: 768 });
  await pair(page);
  await page.addStyleTag({ content: "html { zoom: 2 }" });
  await choose(
    page,
    "Return home",
    "Connect",
    "Review on gaming PC",
    "Approve sharing",
    "View on laptop",
    "Fullscreen",
    "Exit fullscreen",
    "Diagnostics",
  );
  const dialog = page.getByRole("dialog", { name: "Diagnostics" });
  const close = dialog.getByRole("button", { name: "Close diagnostics" });
  const mark = dialog.getByRole("button", { name: "Mark a stutter" });
  await expect(close).toBeFocused();
  await page.keyboard.press("Tab");
  await expect(dialog.getByRole("combobox", { name: "View" })).toBeFocused();
  await page.keyboard.press("Tab");
  await expect(dialog.getByText("Video measurements", { exact: true })).toBeFocused();
  await page.keyboard.press("Tab");
  await expect(mark).toBeFocused();
  await expect(mark).toBeInViewport({ ratio: 1 });
  await page.keyboard.press("Enter");
  await expect(dialog.getByRole("status")).toContainText("Marked at");
  // Chromium may visit browser chrome and the scrollable dialog before its first control.
  for (let i = 0; i < 3; i++) {
    await page.keyboard.press("Tab");
    if (await dialog.evaluate((el) => document.hasFocus() && document.activeElement !== el)) break;
  }
  await expect(close).toBeFocused();
  await expect(close).toBeInViewport({ ratio: 1 });
  await page.keyboard.press("Enter");
  await expect(page.getByRole("button", { name: "Diagnostics" })).toBeFocused();
});

test("marks the preview, inspects separate examples and clears a private summary", async ({ page }) => {
  await page.emulateMedia({ reducedMotion: "reduce" });
  await pair(page);
  await choose(
    page,
    "Return home",
    "Connect",
    "Review on gaming PC",
    "Approve sharing",
    "View on laptop",
    "Diagnostics",
  );
  const dialog = page.getByRole("dialog", { name: "Diagnostics" });
  const view = dialog.getByRole("combobox", { name: "View" });
  await expect(dialog).toContainText("0 updates/s");
  await dialog.getByRole("button", { name: "Mark a stutter" }).click();
  await expect(dialog).toContainText("Insufficient data");
  await expect(dialog.getByRole("status")).toContainText("Marked at");
  await choose(page, "Return to now");
  await view.selectOption("Presentation stall");
  await expect(dialog).toContainText("Scripted example");
  await expect(dialog).toContainText("Presentation stalled");
  await dialog.getByText("Video measurements", { exact: true }).click();
  await expect(dialog.getByText("0 frames/s", { exact: true }).last()).toBeVisible();
  await page.setViewportSize({ width: 320, height: 750 });
  await page.emulateMedia({ forcedColors: "active", reducedMotion: "reduce" });
  await view.selectOption("Missing measurements");
  await expect(dialog).toContainText("Unknown · missing");
  expect(await dialog.evaluate((el) => el.scrollWidth <= el.clientWidth)).toBe(true);
  await view.selectOption("Stale measurements");
  await expect(dialog).toContainText("Unknown · stale");
  await page.keyboard.press("Escape");
  await expect(page.getByRole("button", { name: "Diagnostics" })).toBeFocused();
  await choose(page, "Disconnect", "Last session");
  await expect(page.getByRole("heading", { name: "Last session" })).toBeFocused();
  await expect(page.getByRole("heading", { name: "Disconnected" })).toBeVisible();
  await expect(page.getByText(/averaged 0 updates\/s/)).toBeVisible();
  await expect(page.getByText("Unavailable", { exact: true })).toHaveCount(3);
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBe(320);
  await choose(page, "Back to home", "Last session", "Clear");
  await expect(page.getByRole("button", { name: "Last session" })).toHaveCount(0);
});

test("reports a short interruption, then replaces it on a fresh synthetic test", async ({ page }) => {
  await pair(page);
  await choose(
    page,
    "Return home",
    "Connect",
    "Review on gaming PC",
    "Approve sharing",
    "View on laptop",
    "Simulate",
    "Lost connection",
    "Back to home",
    "Last session",
  );
  await expect(page.getByRole("heading", { name: "Connection lost" })).toBeVisible();
  await expect(page.getByText("Interruptions").locator("..")).toContainText("1");
  await choose(page, "Back to home", "Test your setup", "Cancel test", "Last session");
  await expect(page.getByText("Synthetic setup test")).toBeVisible();
  await expect(page.getByRole("heading", { name: "Test cancelled" })).toBeVisible();
  await expect(page.getByText("Interruptions").locator("..")).toContainText("0");
  await page.reload();
  await choose(page, "Everyday play");
  await expect(page.getByRole("button", { name: "Last session" })).toHaveCount(0);
});
