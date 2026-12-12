import { expect, test, type Page } from "@playwright/test";

const button = (page: Page, name: string) => page.getByRole("button", { name, exact: true });
const target = (page: Page) => page.getByRole("application", { name: "Local practice picture" });
const marker = (page: Page) => page.locator(".sp-marker");
const picture = (page: Page) => page.locator("svg.sp-picture");

async function choose(page: Page, ...actions: string[]) {
  for (const action of actions) await button(page, action).click();
}

async function pair(page: Page) {
  await page.goto("./");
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

async function play(page: Page) {
  await pair(page);
  await choose(page, "Return home", "Connect", "Review on gaming PC");
  const input = page.getByRole("checkbox", { name: "Allow input" });
  await expect(input).not.toBeChecked();
  await input.check();
  await choose(page, "Approve sharing", "View on laptop");
  await expect(picture(page)).toBeVisible();
  await expect(target(page)).toHaveCount(0);
}

async function start(page: Page) {
  await choose(page, "Start practice");
  await expect(target(page)).toBeFocused();
  await expect(page.getByText("Local practice on")).toBeVisible();
}

async function position(page: Page) {
  const box = (await picture(page).boundingBox())!;
  const dot = (await marker(page).boundingBox())!;
  expect(dot.x).toBeGreaterThanOrEqual(box.x);
  expect(dot.y).toBeGreaterThanOrEqual(box.y);
  expect(dot.x + dot.width).toBeLessThanOrEqual(box.x + box.width);
  expect(dot.y + dot.height).toBeLessThanOrEqual(box.y + box.height);
  return {
    x: (dot.x + dot.width / 2 - box.x) / box.width,
    y: (dot.y + dot.height / 2 - box.y) / box.height,
  };
}

test("setup test and play without permission have no input surface", async ({ page }) => {
  await pair(page);
  await choose(page, "Test your setup");
  await expect(button(page, "Start practice")).toHaveCount(0);
  await expect(target(page)).toHaveCount(0);
  const widths = await page
    .locator(".sp-test > *")
    .evaluateAll((items) => items.map((item) => item.clientWidth));
  expect(widths[0]).toBe(widths[1]);
  await choose(page, "Cancel test", "Connect", "Review on gaming PC", "Approve sharing", "View on laptop");
  await expect(page.getByText("Input off at host")).toBeVisible();
  await expect(button(page, "Start practice")).toHaveCount(0);
  await picture(page).click();
  await page.keyboard.press("ArrowRight");
  await expect(marker(page)).toHaveCount(0);
});

test("host approvals keep keyboard focus in view and compact playback shows both grants", async ({
  page,
}) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await pair(page);
  await choose(page, "Return home", "Connect", "Review on gaming PC");
  await page.getByRole("combobox", { name: "Selected display" }).focus();
  for (const name of ["Allow audio", "Allow input"]) {
    await page.keyboard.press("Tab");
    const grant = page.getByRole("checkbox", { name });
    await expect(grant).toBeFocused();
    const box = (await grant.boundingBox())!;
    expect(box.y + box.height + 6).toBeLessThanOrEqual(844);
    await page.keyboard.press("Space");
  }
  await choose(page, "Approve sharing", "View on laptop");
  await button(page, "Start practice").focus();
  for (const zoom of [1, 2]) {
    await page.setViewportSize({ width: 320 * zoom, height: 300 * zoom });
    await page.evaluate((scale) => {
      document.documentElement.style.zoom = String(scale);
    }, zoom);
    for (const text of [
      "Input approved",
      "Audio approved",
      "Balanced requested · Actual profile unavailable",
    ]) {
      await expect(page.getByText(text, { exact: true })).toBeInViewport({ ratio: 1 });
    }
    await expect(button(page, "Unmute")).toBeInViewport({ ratio: 1 });
  }
});

test("explicit entry, only plain arrow presses and primary clicks, local Escape and stop", async ({
  page,
}) => {
  await play(page);
  const localData = () => page.evaluate(() => JSON.stringify(localStorage));
  const before = await localData();
  let requests = 0;
  page.on("request", () => requests++);
  await picture(page).click();
  await page.keyboard.press("ArrowLeft");
  await expect(marker(page)).toHaveCount(0);
  await button(page, "Start practice").press("Enter");
  await expect(target(page)).toBeFocused();
  const center = await position(page);
  expect(center.x).toBeCloseTo(0.5);
  expect(center.y).toBeCloseTo(0.5);
  await page.keyboard.press("w");
  await page.keyboard.press("Shift+ArrowUp");
  await target(page).click({ button: "right", position: { x: 30, y: 30 } });
  expect(await position(page)).toEqual(center);
  await page.keyboard.down("ArrowLeft");
  const once = await position(page);
  await page.keyboard.down("ArrowLeft");
  await page.keyboard.up("ArrowLeft");
  expect(await position(page)).toEqual(once);
  await page.keyboard.press("ArrowUp");
  const moved = await position(page);
  expect(moved.x).toBeLessThan(center.x);
  expect(moved.y).toBeLessThan(center.y);
  await page.keyboard.press("ArrowDown");
  await page.keyboard.press("ArrowRight");
  expect(await position(page)).toEqual(center);
  await page.keyboard.press("Escape");
  await expect(target(page)).toHaveCount(0);
  await expect(button(page, "Start practice")).toBeFocused();
  await expect(button(page, "Disconnect")).toBeVisible();
  await start(page);
  await choose(page, "Stop practice");
  await expect(target(page)).toHaveCount(0);
  await expect(button(page, "Start practice")).toBeFocused();
  expect(await localData()).toBe(before);
  expect(requests).toBe(0);
});

test("blur, Tab, menus and document changes release practice without automatic re-entry", async ({
  page,
}) => {
  await play(page);
  await start(page);
  await page.keyboard.down("ArrowUp");
  await page.evaluate(() => window.dispatchEvent(new Event("blur")));
  await expect(marker(page)).toHaveCount(0);
  await start(page);
  await page.keyboard.down("ArrowUp");
  await page.keyboard.up("ArrowUp");
  expect((await position(page)).y).toBeCloseTo(0.5);
  await page.keyboard.press("Tab");
  await expect(target(page)).toHaveCount(0);
  await start(page);
  await page.evaluate(() => document.dispatchEvent(new Event("visibilitychange")));
  await expect(target(page)).toHaveCount(0);
  for (const menu of ["Simulate", "Session settings", "Diagnostics"]) {
    await start(page);
    await choose(page, menu);
    await expect(target(page)).toHaveCount(0);
    if (menu === "Diagnostics") await page.keyboard.press("Escape");
    else {
      await expect(button(page, "Start practice")).toBeDisabled();
      await choose(page, menu);
    }
    await expect(button(page, "Start practice")).toBeEnabled();
    await expect(marker(page)).toHaveCount(0);
  }
});

test("disconnect, loss, retry and revocation never carry approval or position forward", async ({ page }) => {
  await play(page);
  for (const reason of ["Disconnect", "Lost connection", "Revoke access"]) {
    await start(page);
    expect((await position(page)).x).toBeCloseTo(0.5);
    await page.keyboard.down("ArrowRight");
    if (reason !== "Disconnect") await choose(page, "Simulate");
    await choose(page, reason);
    await expect(target(page)).toHaveCount(0);
    await expect(picture(page)).toHaveCount(0);
    await page.keyboard.up("ArrowRight");
    if (reason === "Revoke access") {
      await expect(button(page, "Return to pairing")).toBeFocused();
      await expect(button(page, "Start practice")).toHaveCount(0);
      break;
    }
    if (reason === "Lost connection") await choose(page, "Check PC");
    await choose(page, "Connect", "Review on gaming PC");
    const input = page.getByRole("checkbox", { name: "Allow input" });
    await expect(input).not.toBeChecked();
    await input.check();
    await choose(page, "Approve sharing", "View on laptop");
    await expect(target(page)).toHaveCount(0);
  }
});

test("marker stays on the 16:9 picture across resizing, forced colors and fullscreen", async ({
  page,
}, testInfo) => {
  await page.emulateMedia({ reducedMotion: "reduce" });
  await play(page);
  await start(page);
  for (const [width, height] of [
    [1280, 720],
    [320, 750],
    [960, 1000],
  ] as const) {
    await page.setViewportSize({ width, height });
    if (width === 320) await page.emulateMedia({ reducedMotion: "reduce", forcedColors: "active" });
    await expect(target(page)).toBeFocused();
    expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBe(width);
    const box = (await picture(page).boundingBox())!;
    expect(await target(page).boundingBox()).toEqual(box);
    expect(box.width / box.height).toBeCloseTo(16 / 9);
    await target(page).click({ position: { x: box.width * 0.75, y: box.height * 0.25 } });
    const moved = await position(page);
    expect(moved.x).toBeCloseTo(0.75);
    expect(moved.y).toBeCloseTo(0.25);
    if (width !== 960) await page.screenshot({ path: testInfo.outputPath(`practice-${width}.png`) });
    // Stay inside the rounded corners, then step to the extreme edge.
    await target(page).click({ position: { x: 12, y: 12 } });
    const edge = await position(page);
    await page.keyboard.press("ArrowUp");
    await page.keyboard.press("ArrowLeft");
    expect(await position(page)).toEqual(edge);
    await page.keyboard.press("ArrowRight");
    expect((await position(page)).x).toBeGreaterThan(edge.x);
  }
  await choose(page, "Fullscreen");
  await expect(button(page, "Exit fullscreen")).toBeFocused();
  await expect(target(page)).toHaveCount(0);
  await start(page);
  await expect(target(page)).toBeInViewport({ ratio: 0.99 });
  await page.screenshot({ path: testInfo.outputPath("practice-fullscreen.png") });
  expect(await target(page).boundingBox()).toEqual(await picture(page).boundingBox());
  await page.keyboard.press("Escape");
  await expect(target(page)).toHaveCount(0);
  await expect(button(page, "Exit fullscreen")).toBeVisible();
});

test("changing themes exits practice and all palettes keep the ring visible", async ({ page }) => {
  await play(page);
  const picker = page.getByRole("button", { name: /^Theme:/ });
  for (const name of ["Ocean Depths", "Arctic Bloom", "Sunset Drift", "Mint Breeze"]) {
    await picker.click();
    await expect(target(page)).toHaveCount(0);
    await page.locator("#themes label").filter({ hasText: name }).click();
    await expect(page.getByRole("radio", { name })).toBeChecked();
    await page.keyboard.press("Escape");
    await start(page);
    const colors = await marker(page).evaluate((item) => {
      const css = getComputedStyle(item);
      return [css.backgroundColor, css.borderColor];
    });
    expect(colors[0]).not.toBe(colors[1]);
  }
});

test("practice survives idle, can mark without moving the ring and ends at the letterbox", async ({
  page,
}) => {
  await page.clock.install();
  await page.setViewportSize({ width: 1440, height: 720 });
  await play(page);
  await start(page);
  await page.clock.fastForward(6000);
  await expect(button(page, "Stop practice")).toBeHidden();
  await expect(button(page, "Disconnect")).toBeHidden();
  await expect(target(page)).toBeFocused();
  await target(page).hover();
  await expect(button(page, "Stop practice")).toBeVisible();
  await expect(button(page, "Disconnect")).toBeVisible();
  await expect(target(page)).toBeFocused();
  const before = await position(page);
  await choose(page, "Mark a stutter");
  expect(await position(page)).toEqual(before);
  await expect(target(page)).toBeFocused();
  await expect(page.locator(".sp-mark-status")).toContainText("Marked at");
  const screen = page.locator(".sp-screen");
  const { width, height } = (await screen.boundingBox())!;
  expect(width - (await picture(page).boundingBox())!.width).toBeGreaterThan(40);
  await screen.click({ position: { x: 10, y: height / 2 } });
  await expect(target(page)).toHaveCount(0);
  await page.keyboard.press("ArrowDown");
  await expect(marker(page)).toHaveCount(0);
});
