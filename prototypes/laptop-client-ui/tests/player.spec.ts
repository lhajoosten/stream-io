import { expect, test, type Page } from "@playwright/test";

const button = (page: Page, name: string) => page.getByRole("button", { name, exact: true });
const scene = (page: Page) => page.locator("svg.sp-picture");

async function select(page: Page, ...actions: string[]) {
  for (const action of actions) await button(page, action).click();
}

async function setup(page: Page, kind: "test" | "play" = "play", audio = false) {
  await page.clock.install({ time: new Date("2026-01-02T00:00:00Z") });
  await page.goto("./");
  if (kind === "test") await page.clock.pauseAt(new Date("2026-01-02T00:00:10Z"));
  await select(
    page,
    "Everyday play",
    "Pair a PC",
    "Continue on gaming PC",
    "Compare on laptop",
    "Confirm PC",
    "Switch to gaming PC",
    "Confirm laptop",
  );
  if (kind === "test") await select(page, "Test your setup");
  else {
    await select(page, "Return home", "Connect", "Review on gaming PC");
    if (audio) await page.getByRole("checkbox", { name: "Allow audio" }).check();
    await select(page, "Approve sharing", "View on laptop");
  }
  await expect(scene(page)).toBeVisible();
}

async function interrupt(page: Page, cause: string) {
  await select(page, "Simulate", cause);
  await expect(scene(page)).toHaveCount(0);
  await expect(button(page, "Diagnostics")).toHaveCount(0);
  await expect(button(page, "Disconnect")).toHaveCount(0);
  await expect(button(page, "Check PC")).toHaveCount(0);
  await page.clock.fastForward(800);
}

test("a bounded local scene neither passes a LAN test nor starts play", async ({ page }) => {
  await setup(page, "test");
  const stages = page.getByRole("region", { name: "LAN test stages" });
  await expect(stages.getByText("Unverified", { exact: true })).toHaveCount(4);
  await expect(page.getByText("Local test scene")).toBeVisible();
  await expect(button(page, "Unmute")).toHaveCount(0);
  await page.clock.runFor(1100);
  await expect(page.getByText(/[1-9]\d* updates\/s/)).toBeVisible();
  await select(page, "Pause motion");
  await expect(button(page, "Resume motion")).toBeVisible();
  const flock = scene(page).locator("g[transform]").last();
  const paused = await flock.getAttribute("transform");
  await page.clock.runFor(250);
  expect(await flock.getAttribute("transform")).toBe(paused);
  await select(page, "Resume motion");
  await page.clock.runFor(250);
  expect(await flock.getAttribute("transform")).not.toBe(paused);
  await page.clock.fastForward(15_000);
  // Closing mounts a separate cleanup timer. Let React commit that phase first.
  await expect(page.getByRole("heading", { name: "Closing session…" })).toBeVisible();
  await page.clock.runFor(800);
  await expect(page.getByRole("heading", { name: "Test complete" })).toBeVisible();
  await expect(scene(page)).toHaveCount(0);
  await expect(stages.getByText("Unverified", { exact: true })).toHaveCount(4);
  await expect(stages).toContainText("No profile recommendation");
  await select(page, "Back to PC picker", "Test your setup", "Cancel test");
  await page.clock.fastForward(800);
  await page.clock.fastForward(20_000);
  await expect(button(page, "Connect")).toBeVisible();
  await expect(scene(page)).toHaveCount(0);
});

test("simulated failure results distinguish missing host, software fallback and a stall", async ({
  page,
}) => {
  await setup(page, "test");
  for (const [cause, stage, remaining] of [
    ["Missing host", "Connection", 3],
    ["Software fallback", "Encoding", 2],
    ["Stalled presentation", "Presentation", 0],
  ] as const) {
    await interrupt(page, cause);
    const stages = page.getByRole("region", { name: "LAN test stages" });
    await expect(stages.locator("dl > div").filter({ hasText: stage })).toContainText("Failed (simulated)");
    await expect(stages.getByText("Not run")).toHaveCount(remaining);
    await expect(button(page, "Back to PC picker")).toBeFocused();
    await select(page, "Back to PC picker");
    if (remaining) await select(page, "Test your setup");
  }
});

test("the player identifies the simulated host action and explains disconnect before activation", async ({
  page,
}) => {
  await setup(page);
  const disconnect = button(page, "Disconnect");
  const help = page.getByText("Disconnect ends sharing. Your game stays open.");
  await expect(disconnect).toHaveAccessibleDescription("Disconnect ends sharing. Your game stays open.");
  await expect(button(page, "Simulate host stop")).toBeVisible();
  await expect(button(page, "Stop sharing")).toHaveCount(0);
  await disconnect.hover();
  await expect(help).toBeInViewport({ ratio: 1 });
  await scene(page).hover();
  await expect(help).toBeHidden();
  await page.setViewportSize({ width: 320, height: 300 });
  await page.emulateMedia({ forcedColors: "active", reducedMotion: "reduce" });
  await page.clock.fastForward(5500);
  await page.keyboard.press("Shift+Tab");
  await expect(disconnect).toBeFocused();
  await expect(help).toBeInViewport({ ratio: 1 });
  await expect(page.getByText("Host audio off")).toBeInViewport({ ratio: 1 });
  await expect(page.getByText("Input off at host")).toBeInViewport({ ratio: 1 });
  await expect(button(page, "Unmute")).toHaveCount(0);
  await expect(scene(page)).toBeVisible();
});

test("controls survive idle, fullscreen, resizing and keyboard navigation", async ({ page }) => {
  await setup(page, "play", true);
  await page.clock.fastForward(5500);
  await expect(button(page, "Disconnect")).toHaveCount(0);
  await scene(page).hover();
  await expect(button(page, "Disconnect")).toBeVisible();
  for (const height of [720, 800]) {
    await page.setViewportSize({ width: 1280, height });
    await button(page, "Fullscreen").press("Enter");
    await expect(button(page, "Exit fullscreen")).toBeVisible();
    await page.clock.fastForward(5500);
    await expect(button(page, "Exit fullscreen")).toBeVisible();
    await expect(button(page, "Exit fullscreen")).toBeFocused();
    await expect(button(page, "Disconnect")).toBeVisible();
    await expect
      .poll(async () => {
        const picture = await scene(page).boundingBox();
        return picture && picture.width / picture.height;
      })
      .toBeCloseTo(16 / 9, 2);
    await page.keyboard.press("Escape");
    await expect(button(page, "Fullscreen")).toBeFocused();
  }
  await page.keyboard.press("Tab");
  await button(page, "Simulate").press("Enter");
  await page.clock.fastForward(5500);
  await expect(button(page, "Lost connection")).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(button(page, "Simulate")).toBeFocused();
  await button(page, "Diagnostics").press("Enter");
  await expect(page.getByRole("dialog")).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(button(page, "Diagnostics")).toBeFocused();
  await button(page, "Disconnect").press("Enter");
  await expect(page.getByRole("heading", { name: "Disconnecting…" })).toBeVisible();
  await page.clock.fastForward(800);
  await expect(button(page, "Connect")).toBeVisible();
});

test("unknown cleanup blocks connection and a cancelled retry cannot reopen play", async ({ page }) => {
  await setup(page);
  await interrupt(page, "Unconfirmed cleanup");
  await expect(button(page, "Retry cleanup")).toBeFocused();
  await expect(button(page, "Last session")).toHaveCount(0);
  await expect(button(page, "Connect")).toHaveCount(0);
  await expect(button(page, "Exit simulation")).toBeVisible();
  await select(page, "Retry cleanup");
  await page.clock.fastForward(800);
  await expect(button(page, "Last session")).toBeFocused();
  await page.keyboard.press("Tab");
  await expect(button(page, "Check PC")).toBeFocused();
  await select(page, "Check PC", "Cancel retry");
  await page.clock.fastForward(3000);
  await expect(button(page, "Back to home")).toBeFocused();
  await expect(button(page, "Check PC")).toHaveCount(0);
  await expect(scene(page)).toHaveCount(0);
  await select(page, "Back to home");
  await expect(button(page, "Connect")).toBeVisible();
});

test("timeout requires manual reconnect and renewed host approval", async ({ page }) => {
  await page.setViewportSize({ width: 683, height: 384 });
  await setup(page, "play", true);
  await interrupt(page, "Timeout");
  await expect(page.getByRole("heading", { name: "Connection timed out" })).toBeVisible();
  await expect(button(page, "Last session")).toBeFocused();
  await expect(button(page, "Last session")).toBeInViewport({ ratio: 1 });
  await page.keyboard.press("Enter");
  await expect(page.getByRole("heading", { name: "Last session" })).toBeFocused();
  await expect(page.getByRole("heading", { name: "Connection timed out" })).toBeVisible();
  await page.keyboard.press("Tab");
  await expect(button(page, "Check PC")).toBeFocused();
  await expect(button(page, "Check PC")).toBeInViewport({ ratio: 1 });
  await page.keyboard.press("Enter");
  await expect(button(page, "Cancel retry")).toBeFocused();
  await page.clock.fastForward(2000);
  await expect(button(page, "Last session")).toBeVisible();
  await select(page, "Connect", "Review on gaming PC");
  await expect(page.getByRole("checkbox", { name: "Allow audio" })).not.toBeChecked();
  await expect(scene(page)).toHaveCount(0);
  await select(page, "Approve sharing", "View on laptop", "Simulate host stop");
  await page.clock.fastForward(800);
  await expect(page.getByRole("heading", { name: "Host stopped sharing" })).toBeVisible();
  await expect(button(page, "Check PC")).toHaveCount(0);
});

test("revoked access cannot retry and disappears from practice storage", async ({ page }) => {
  await setup(page);
  await interrupt(page, "Revoke access");
  await expect(page.getByRole("heading", { name: "Access revoked" })).toBeVisible();
  await expect(button(page, "Check PC")).toHaveCount(0);
  await expect(button(page, "Return to pairing")).toBeFocused();
  await select(page, "Last session");
  await expect(button(page, "Check PC")).toHaveCount(0);
  await select(page, "Back to home");
  await expect(button(page, "Pair a PC")).toBeVisible();
  await page.reload();
  await select(page, "Everyday play");
  await expect(button(page, "Pair a PC")).toBeVisible();
});

test("small forced-color playback supports reduced motion and keyboard-only exit", async ({ page }) => {
  await page.setViewportSize({ width: 320, height: 750 });
  await page.emulateMedia({ reducedMotion: "reduce", forcedColors: "active" });
  await setup(page);
  await expect(button(page, "Resume motion")).toBeVisible();
  await page.clock.fastForward(5500);
  await page.keyboard.press("Tab");
  await expect(button(page, "Disconnect")).toBeVisible();
  await expect(button(page, "Disconnect")).toBeInViewport();
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBe(320);
  await interrupt(page, "Display loss");
  await expect(button(page, "Return to gaming PC")).toBeFocused();
  await expect(button(page, "Check PC")).toHaveCount(0);
  await select(page, "Last session", "Back to home", "Connect", "Review on gaming PC");
  await expect(button(page, "Approve sharing")).toBeDisabled();
  await expect(button(page, "Decline")).toBeEnabled();
});

test("leaving uncertain cleanup exits the simulation without starting a retry", async ({ page }) => {
  await setup(page);
  await interrupt(page, "Unconfirmed cleanup");
  await select(page, "Exit simulation");
  await page.clock.fastForward(15_000);
  await expect(button(page, "Everyday play")).toBeVisible();
  await expect(scene(page)).toHaveCount(0);
});

test("losing the connection in fullscreen clears the picture and restores recovery focus", async ({
  page,
}) => {
  await setup(page);
  await select(page, "Fullscreen");
  await expect(button(page, "Exit fullscreen")).toBeVisible();
  await interrupt(page, "Lost connection");
  await expect.poll(() => page.evaluate(() => document.fullscreenElement === null)).toBe(true);
  await expect(page.getByRole("heading", { name: "Connection lost" })).toBeVisible();
  await expect(button(page, "Last session")).toBeFocused();
  await select(page, "Back to home");
  await expect(button(page, "Connect")).toBeVisible();
});
