import { expect, test, type Page } from "@playwright/test";

const button = (page: Page, name: string) => page.getByRole("button", { name, exact: true });
const scene = (page: Page) => page.locator(".sp-picture");
const badge = (page: Page) => page.getByText("Simulated play", { exact: true });

async function play(page: Page, freezeAtStart = false) {
  await page.clock.install({ time: new Date("2026-01-02T00:00:00Z") });
  await page.goto("/");
  for (const step of [
    "Everyday play",
    "Pair a PC",
    "Continue on gaming PC",
    "Compare on laptop",
    "Confirm PC",
    "Switch to gaming PC",
    "Confirm laptop",
    "Return home",
    "Connect",
    "Review on gaming PC",
  ])
    await button(page, step).click();
  await page.getByRole("checkbox", { name: "Allow input" }).check();
  await page.getByRole("checkbox", { name: "Allow audio" }).check();
  if (freezeAtStart) await page.clock.pauseAt(new Date("2026-01-02T00:01:00Z"));
  await button(page, "Approve sharing").click();
  await button(page, "View on laptop").click();
  await expect(page.locator(".topbar")).toHaveCount(0);
}

async function expectFittedScene(page: Page) {
  const { width, height } = page.viewportSize()!;
  const fit = Math.min(width / 16, height / 9);
  const box = (await scene(page).boundingBox())!;
  expect(Math.abs(box.width - 16 * fit)).toBeLessThan(1);
  expect(Math.abs(box.height - 9 * fit)).toBeLessThan(1);
  expect(Math.abs(box.x + box.width / 2 - width / 2)).toBeLessThan(1);
  expect(Math.abs(box.y + box.height / 2 - height / 2)).toBeLessThan(1);
  await expect(badge(page)).toBeInViewport({ ratio: 1 });
  return box;
}

async function expectControls(page: Page, fullscreen: boolean) {
  const label = (await badge(page).boundingBox())!;
  const practice = (await button(page, "Start practice").boundingBox())!;
  expect(practice.x).toBeGreaterThan(label.x + label.width);
  for (const name of [
    "Mark a stutter",
    "Diagnostics",
    "Simulate host stop",
    "Disconnect",
    fullscreen ? "Exit fullscreen" : "Fullscreen",
  ]) {
    const control = button(page, name);
    await expect(control).toBeInViewport({ ratio: 1 });
    expect(
      await control.evaluate((node) => {
        const area = node.getBoundingClientRect();
        return node.contains(document.elementFromPoint(area.x + area.width / 2, area.y + area.height / 2));
      }),
      name,
    ).toBe(true);
  }
}

test("approved controls overlay the entire picture in compact windows and fullscreen at zoom", async ({
  page,
}, testInfo) => {
  await page.emulateMedia({ reducedMotion: "reduce" });
  await play(page);
  for (const fullscreen of [false, true]) {
    if (fullscreen) {
      await button(page, "Fullscreen").click();
      await expect(button(page, "Exit fullscreen")).toBeVisible();
    }
    for (const [width, height, zoom] of [
      [400, 300, 1],
      [320, 320, 1],
      [480, 320, 1],
      [800, 600, 2],
      [1280, 720, 1],
    ]) {
      await page.setViewportSize({ width, height });
      await page.evaluate((scale) => {
        document.documentElement.style.zoom = String(scale);
      }, zoom);
      await page.mouse.move(width / 2, height / 2);
      const box = await expectFittedScene(page);
      await expectControls(page, fullscreen);
      await page.screenshot({
        path: testInfo.outputPath(`${fullscreen ? "fullscreen" : "window"}-${width}.png`),
      });
      await button(page, "Start practice").press("Enter");
      const target = page.getByRole("application", { name: "Local practice picture" });
      await expect(target).toBeFocused();
      expect(await target.boundingBox()).toEqual(box);
      await page.keyboard.press("Escape");
      await expect(button(page, "Start practice")).toBeFocused();
    }
  }
});

for (const [width, height, zoom] of [
  [1366, 768, 2],
  [800, 600, 2],
  [320, 300, 1],
] as const) {
  test(`Diagnostics keeps keyboard focus visible as samples arrive at ${width}px and ${zoom * 100}% zoom`, async ({
    page,
  }) => {
    await page.setViewportSize({ width, height });
    await play(page, true);
    await page.evaluate((scale) => {
      document.documentElement.style.zoom = String(scale);
    }, zoom);
    await button(page, "Fullscreen").click();
    await button(page, "Exit fullscreen").click();
    await button(page, "Diagnostics").click();
    const dialog = page.getByRole("dialog", { name: "Diagnostics" });
    const mark = dialog.getByRole("button", { name: "Mark a stutter" });
    await expect(button(page, "Close diagnostics")).toBeFocused();
    for (let i = 0; i < 3; i++) await page.keyboard.press("Tab");
    await expect(dialog).toContainText("No sample yet");
    for (let samples = 0; samples <= 5; samples++) {
      if (samples) await page.clock.runFor(1000);
      await expect(dialog.getByRole("listitem")).toHaveCount(samples < 2 ? 0 : samples);
      await expect(mark).toBeFocused();
      await expect(mark).toBeInViewport({ ratio: 1 });
      await expect(dialog.getByRole("status")).toBeInViewport({ ratio: 1 });
    }
  });
}

test("delayed fullscreen entry and exit preserve a newer mark focus", async ({ page }) => {
  await play(page);
  const mark = button(page, "Mark a stutter");
  for (const entering of [true, false]) {
    // Let Chromium switch modes but hold the notification until the player marks a stutter.
    const pending = await page.evaluateHandle(() => ({
      change: new Promise<void>((resolve) => {
        window.addEventListener(
          "fullscreenchange",
          (event) => {
            event.stopImmediatePropagation();
            resolve();
          },
          { capture: true, once: true },
        );
      }),
    }));
    if (entering) await button(page, "Fullscreen").click();
    else await page.keyboard.press("Escape");
    await mark.press("Enter");
    await expect(mark).toBeFocused();
    await expect(mark).toHaveAttribute("data-marked", "true");
    await pending.evaluate(async ({ change }) => {
      await change;
      // The captured event can still be dispatching when this promise settles.
      document.dispatchEvent(new Event("fullscreenchange", { bubbles: true }));
    });
    await pending.dispose();
    await expect(button(page, entering ? "Exit fullscreen" : "Fullscreen")).toBeVisible();
    await expect(mark).toBeFocused();
  }
});

test("mouse fullscreen releases both bars, keyboard focus and menus keep them open", async ({
  page,
}, testInfo) => {
  await page.setViewportSize({ width: 1280, height: 720 });
  await play(page);
  const box = await expectFittedScene(page);
  const disconnect = button(page, "Disconnect");
  await button(page, "Fullscreen").click();
  await expect(button(page, "Exit fullscreen")).toBeVisible();
  await scene(page).hover();
  await page.clock.fastForward(5500);
  await expect(button(page, "Simulate host stop")).toBeHidden();
  await expect(disconnect).toBeHidden();
  expect(await expectFittedScene(page)).toEqual(box);
  await page.screenshot({ path: testInfo.outputPath("idle.png") });
  await page.keyboard.press("Shift+Tab");
  await expect(disconnect).toBeFocused();
  await page.clock.fastForward(5500);
  await expect(disconnect).toBeFocused();
  await expect(button(page, "Simulate host stop")).toBeVisible();
  await button(page, "Session settings").press("Enter");
  await page.clock.fastForward(5500);
  await expect(button(page, "Use Headphones")).toBeVisible();
  expect(await scene(page).boundingBox()).toEqual(box);
  await page.keyboard.press("Escape");
  await expect(button(page, "Session settings")).toBeFocused();
  await page.keyboard.press("Escape");
  await expect(button(page, "Fullscreen")).toBeFocused();
  await page.keyboard.press("Escape");
  await expect(disconnect).toBeHidden();
  await page.keyboard.press("Tab");
  await expect(button(page, "Start practice")).toBeFocused();
  await button(page, "Diagnostics").press("Enter");
  await expect(button(page, "Close diagnostics")).toBeFocused();
  expect(await scene(page).boundingBox()).toEqual(box);
  await page.keyboard.press("Escape");
  await expect(button(page, "Diagnostics")).toBeFocused();
  await disconnect.press("Enter");
  await expect(scene(page)).toHaveCount(0);
  await expect(button(page, "Connect")).toBeVisible();
});

test("compact settings keep volume keyboard-accessible while muted at 200% zoom", async ({ page }) => {
  await play(page);
  await page.setViewportSize({ width: 800, height: 600 });
  await page.evaluate(() => {
    document.documentElement.style.zoom = "200%";
  });
  await button(page, "Fullscreen").press("Enter");
  await expect(button(page, "Exit fullscreen")).toBeFocused();
  await button(page, "Session settings").press("Enter");
  await page.keyboard.press("Tab");
  await expect(button(page, "Close menu")).toBeFocused();
  await page.keyboard.press("Tab");
  const volume = page.getByRole("slider", { name: "Playback volume" });
  await expect(volume).toBeFocused();
  await expect(volume).toBeInViewport({ ratio: 1 });
  await page.keyboard.press("End");
  await expect(volume).toHaveValue("100");
  await expect(button(page, "Unmute")).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(button(page, "Session settings")).toBeFocused();
  await button(page, "Theme: Ocean Depths").press("Enter");
  await page.clock.fastForward(5500);
  await expect(page.locator("#themes")).toBeInViewport({ ratio: 1 });
  await page.keyboard.press("Escape");
  await expect(button(page, "Exit fullscreen")).toBeVisible();
  await button(page, "Start practice").press("Enter");
  await page.clock.fastForward(5500);
  await expect(button(page, "Stop practice")).toBeHidden();
  await page.keyboard.press("Escape");
  await expect(button(page, "Start practice")).toBeFocused();
  await expect(button(page, "Exit fullscreen")).toBeVisible();
});

test.describe("touch", () => {
  test.use({ hasTouch: true, viewport: { width: 400, height: 300 } });

  for (const [action, width, height, fullscreen] of [
    ["Disconnect", 320, 320, false],
    ["Simulate host stop", 1280, 720, true],
    ["Pause motion", 400, 300, false],
  ] as const) {
    test(`an idle tap over ${action} reveals the action and a second tap activates it`, async ({ page }) => {
      await play(page);
      await page.setViewportSize({ width, height });
      if (fullscreen) {
        await button(page, "Fullscreen").tap();
        await expect(button(page, "Exit fullscreen")).toBeVisible();
      }
      const control = button(page, action);
      const box = (await control.boundingBox())!;
      const tapHere = () => page.touchscreen.tap(box.x + box.width / 2, box.y + box.height / 2);
      await page.clock.fastForward(5500);
      await expect(control).toBeHidden();
      await tapHere();
      await expect(control).toBeVisible();
      await expect(button(page, "Pause motion")).toBeVisible();
      await tapHere();
      if (action === "Pause motion") await expect(button(page, "Resume motion")).toBeVisible();
      else await expect(scene(page)).toHaveCount(0);
    });
  }

  test("a key pressed during an idle touch cannot turn the release into a button click", async ({ page }) => {
    await play(page);
    const pause = button(page, "Pause motion");
    const box = (await pause.boundingBox())!;
    const x = box.x + box.width / 2;
    const y = box.y + box.height / 2;
    await page.clock.fastForward(5500);
    await expect(pause).toBeHidden();
    // Split a real Chromium touch sequence so we can interleave keyboard navigation.
    const input = await page.context().newCDPSession(page);
    await input.send("Input.dispatchTouchEvent", { type: "touchStart", touchPoints: [{ x, y }] });
    await input.send("Input.dispatchTouchEvent", { type: "touchMove", touchPoints: [{ x: x + 2, y }] });
    await expect(pause).toBeHidden();
    await page.keyboard.press("Tab");
    await expect(button(page, "Start practice")).toBeFocused();
    await input.send("Input.dispatchTouchEvent", { type: "touchEnd", touchPoints: [] });
    await input.detach();
    await expect(button(page, "Start practice")).toBeFocused();
    await expect(pause).toBeVisible();
  });

  test("idle taps on the picture and letterbox preserve practice focus and position", async ({ page }) => {
    await play(page);
    await button(page, "Start practice").tap();
    const picture = page.getByRole("application", { name: "Local practice picture" });
    const ring = page.locator(".sp-marker");
    const before = await ring.boundingBox();
    for (const y of [20, 150]) {
      await page.clock.fastForward(5500);
      await expect(button(page, "Stop practice")).toBeHidden();
      await page.touchscreen.tap(120, y);
      await expect(button(page, "Stop practice")).toBeVisible();
      await expect(picture).toBeFocused();
      expect(await ring.boundingBox()).toEqual(before);
    }
    await page.touchscreen.tap(120, 150);
    expect(await ring.boundingBox()).not.toEqual(before);
  });

  test("a tap restores local controls without pausing or resizing play", async ({ page }) => {
    await play(page);
    const box = await expectFittedScene(page);
    await page.clock.fastForward(5500);
    await expect(button(page, "Disconnect")).toBeHidden();
    await page.touchscreen.tap(200, 150);
    await expectControls(page, false);
    await button(page, "Mark a stutter").tap();
    await expect(page.locator(".sp-mark-status")).toContainText("Marked at");
    await expect(button(page, "Pause motion")).toBeVisible();
    await button(page, "Diagnostics").tap();
    await expect(page.getByRole("dialog")).toContainText("Health · Unknown");
    await button(page, "Close diagnostics").tap();
    expect(await scene(page).boundingBox()).toEqual(box);
    await button(page, "Simulate host stop").tap();
    await expect(scene(page)).toHaveCount(0);
    await expect(page.getByRole("heading", { name: "Host stopped sharing" })).toBeVisible();
  });
});
