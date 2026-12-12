import { expect, test, type Page } from "@playwright/test";

async function blockExternalRequests(page: Page) {
  const externalRequests: string[] = [];
  const origin = new URL(test.info().project.use.baseURL!).origin;
  await page.route("**/*", (route) => {
    const url = new URL(route.request().url());
    if (url.origin === origin && !url.pathname.startsWith("/api/")) return route.continue();
    externalRequests.push(url.origin);
    return route.abort();
  });
  return externalRequests;
}

test("selects a demo host, opens the local preview and disconnects by keyboard", async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 720 });
  const externalRequests = await blockExternalRequests(page);

  await page.goto("/");
  await expect(page.getByText("Offline demo")).toBeVisible();
  await expect(page.getByRole("heading", { name: "No preview open" })).toBeVisible();

  const readyHost = page.getByRole("button", { name: "Windows desktop" });
  const offlineHost = page.getByRole("button", { name: "Spare desktop" });
  const connect = page.getByRole("button", { name: "Connect to demo" });
  await expect(readyHost).toHaveAttribute("aria-pressed", "true");
  await expect(connect).toBeInViewport({ ratio: 1 });
  await offlineHost.focus();
  await page.keyboard.press("Enter");
  await expect(offlineHost).toHaveAttribute("aria-pressed", "true");
  await expect(page.getByRole("status")).toHaveText("Demo host unavailable");
  await expect(connect).toBeDisabled();

  await readyHost.focus();
  await page.keyboard.press("Enter");
  await page.keyboard.press("Tab");
  await expect(offlineHost).toBeFocused();
  await page.keyboard.press("Tab");
  await expect(page.getByRole("button", { name: "Living room demo PC" })).toBeFocused();
  await page.keyboard.press("Tab");
  await expect(connect).toBeFocused();
  await page.keyboard.press("Enter");
  await expect(page.getByRole("status")).toHaveText("Demo preview active");
  await expect(page.getByText("SYNTHETIC SCENE", { exact: true })).toBeVisible();
  await expect(page.getByTestId("preview").locator(".artwork")).toBeVisible();
  await expect(offlineHost).toBeDisabled();

  const disconnect = page.getByRole("button", { name: "Disconnect" });
  await expect(disconnect).toBeFocused();
  await expect(disconnect).toBeInViewport({ ratio: 1 });
  await page.keyboard.press("Enter");
  await expect(page.getByRole("status")).toHaveText("Ready to preview");
  await expect(page.getByTestId("preview").locator(".artwork")).toHaveCount(0);
  expect(externalRequests).toEqual([]);
});

test("fits the host selection and controls on a narrow screen", async ({ page }) => {
  await page.setViewportSize({ width: 320, height: 750 });
  await page.goto("/");
  await page.getByRole("button", { name: "Connect to demo" }).click();
  await expect(page.getByRole("status")).toHaveText("Demo preview active");
  await expect(page.getByRole("button", { name: "Disconnect" })).toBeVisible();
  await page.getByRole("button", { name: "Connection actions" }).click();
  await expect(page.getByRole("button", { name: "Switch host" })).toBeVisible();
  const width = await page.evaluate(() => document.documentElement.scrollWidth);
  expect(width).toBe(320);
});

test("cancels a single pending demo, reconnects to the same host and switches via the picker", async ({
  page,
}) => {
  await page.setViewportSize({ width: 1280, height: 720 });
  const externalRequests = await blockExternalRequests(page);
  await page.clock.install({ time: new Date("2026-01-01T12:00:00Z") });
  await page.goto("/");
  await page.clock.pauseAt(new Date("2026-01-01T12:00:10Z"));
  const status = page.getByRole("status");
  const connect = page.getByRole("button", { name: "Connect to demo" });
  const cancel = page.getByRole("button", { name: "Cancel" });
  const desktop = page.getByRole("button", { name: "Windows desktop" });
  const spare = page.getByRole("button", { name: "Spare desktop" });
  const livingRoom = page.getByRole("button", { name: "Living room demo PC" });
  const artwork = page.getByTestId("preview").locator(".artwork");

  await connect.dblclick();
  await expect(cancel).toBeFocused();
  await expect(status).toHaveText("Connecting to demo host: Windows desktop");
  await expect(spare).toBeDisabled();
  await expect(artwork).toHaveCount(0);
  await page.clock.runFor(400);
  await cancel.press("Enter");
  await expect(status).toHaveText("Demo connection canceled");
  await expect(connect).toBeFocused();

  await livingRoom.press("Enter");
  await expect(livingRoom).toHaveAttribute("aria-pressed", "true");
  await expect(status).toHaveText("Ready to preview");
  await connect.press("Enter");
  await expect(status).toHaveText("Connecting to demo host: Living room demo PC");
  // Cross the canceled Windows-desktop attempt's scheduled completion, but
  // not the later living-room attempt's completion.
  await page.clock.runFor(300);
  await expect(status).toHaveText("Connecting to demo host: Living room demo PC");
  await expect(artwork).toHaveCount(0);
  await page.clock.runFor(400);
  await expect(status).toHaveText("Demo preview active");
  await expect(page.getByText("Living room demo PC · Local illustration, not video")).toBeVisible();

  const disconnect = page.getByRole("button", { name: "Disconnect" });
  const disclosure = page.getByRole("button", { name: "Connection actions" });
  const reconnect = page.getByRole("button", { name: "Reconnect to Living room demo PC" });
  const switchHost = page.getByRole("button", { name: "Switch host" });
  await expect(disconnect).toBeInViewport({ ratio: 1 });
  await disclosure.press("Enter");
  await expect(disclosure).toHaveAttribute("aria-expanded", "true");
  await page.keyboard.press("Tab");
  await expect(reconnect).toBeFocused();
  await reconnect.press("Escape");
  await expect(disclosure).toBeFocused();
  await expect(disclosure).toHaveAttribute("aria-expanded", "false");
  await expect(status).toHaveText("Demo preview active");

  await disclosure.press("Enter");
  await reconnect.press("Enter");
  await expect(status).toHaveText("Reconnecting to demo host: Living room demo PC");
  await expect(artwork).toHaveCount(0);
  await expect(cancel).toBeFocused();
  await page.clock.runFor(700);
  await expect(page.getByText("Living room demo PC · Local illustration, not video")).toBeVisible();

  await disclosure.press("Enter");
  await switchHost.press("Enter");
  await expect(status).toHaveText("Choose a demo host");
  await expect(livingRoom).toBeFocused();
  await page.clock.runFor(1000);
  await expect(artwork).toHaveCount(0);
  await desktop.press("Enter");
  await expect(status).toHaveText("Ready to preview");
  await expect(artwork).toHaveCount(0);
  await connect.press("Enter");
  await page.clock.runFor(700);
  await expect(page.getByText("Windows desktop · Local illustration, not video")).toBeVisible();
  await expect(page.getByText("Offline demo")).toBeVisible();
  expect(externalRequests).toEqual([]);
});

async function openRecoveryDemo(page: Page) {
  const requests = await blockExternalRequests(page);
  await page.clock.install({ time: new Date("2026-01-01T12:00:00Z") });
  await page.goto("/");
  await page.clock.pauseAt(new Date("2026-01-01T12:00:10Z"));
  const button = (name: string) => page.getByRole("button", { name, exact: true });
  return {
    button,
    status: page.getByRole("status"),
    artwork: page.getByTestId("preview").locator(".artwork"),
    requests,
  };
}

for (const outcome of [
  {
    start: "Simulate timeout",
    duration: 2000,
    next: "Retry Windows desktop",
    status: "Connection timed out · Windows desktop",
  },
  { start: "Connect to demo", duration: 650, next: "Disconnect", status: "Demo preview active" },
]) {
  for (const input of ["Space", "mouse", "Shift+Tab"]) {
    test(`${outcome.start} preserves intent when ${input} crosses the deadline`, async ({ page }) => {
      await page.setViewportSize({ width: 320, height: 750 });
      const { button, status, requests } = await openRecoveryDemo(page);
      const home = page.getByRole("link", { name: "Stream I/O demo home" });
      await button(outcome.start).press("Enter");
      await page.clock.runFor(outcome.duration - 100);
      await expect(button("Cancel")).toBeFocused();
      if (input === "mouse") {
        await button("Cancel").hover();
        await page.mouse.down();
      } else if (input === "Space") {
        await page.keyboard.down("Space");
      } else {
        await page.keyboard.press("Shift+Tab");
        await expect(home).toBeFocused();
      }

      await page.clock.runFor(100);
      await expect(status).toHaveText(outcome.status);
      if (input === "mouse") await page.mouse.up();
      if (input === "Space") await page.keyboard.up("Space");
      await expect(input === "Shift+Tab" ? home : button(outcome.next)).toBeFocused();
      await expect(status).toHaveText(outcome.status);
      expect(requests).toEqual([]);
    });
  }
}

test("a timeout allows just one explicit same-host retry, then only the picker", async ({ page }) => {
  const { button, status, artwork, requests } = await openRecoveryDemo(page);
  const host = button("Living room demo PC");
  const back = button("Back to host picker");
  const retry = button("Retry Living room demo PC");

  await button("Spare desktop").press("Enter");
  await expect(button("Simulate timeout")).toHaveCount(0);
  await host.press("Enter");
  await button("Simulate timeout").dblclick();
  await expect(status).toHaveText("Connecting to demo host: Living room demo PC");
  await expect(button("Cancel")).toBeFocused();
  await page.clock.runFor(1999);
  await expect(retry).toHaveCount(0);
  await page.clock.runFor(1);
  await expect(status).toHaveText("Connection timed out · Living room demo PC");
  await expect(retry).toBeFocused();
  await expect(back).toBeVisible();
  await expect(button("Windows desktop")).toBeDisabled();
  await expect(host).toHaveAttribute("aria-pressed", "true");
  await expect(artwork).toHaveCount(0);
  await page.clock.runFor(10000);
  await expect(retry).toBeFocused();

  await retry.dblclick();
  await expect(status).toHaveText("Retrying demo host: Living room demo PC");
  await expect(button("Cancel")).toBeFocused();
  await expect(back).toHaveCount(0);
  await page.clock.runFor(2000);
  await expect(status).toHaveText("Connection timed out again · Living room demo PC · No retries left");
  await expect(retry).toHaveCount(0);
  await expect(button("Connect to demo")).toHaveCount(0);
  await expect(back).toBeFocused();
  await page.clock.runFor(10000);
  await expect(back).toBeFocused();
  await expect(artwork).toHaveCount(0);

  await back.press("Enter");
  await expect(host).toBeFocused();
  await expect(status).toHaveText("Choose a demo host");
  await button("Connect to demo").press("Enter");
  await page.clock.runFor(650);
  await expect(status).toHaveText("Demo preview active");
  expect(requests).toEqual([]);
});

test("canceling a timeout retry invalidates its deadline even when reopening the same host", async ({
  page,
}) => {
  const { button, status, artwork, requests } = await openRecoveryDemo(page);
  await button("Simulate timeout").press("Enter");
  await page.clock.runFor(2000);
  await button("Retry Windows desktop").press("Space");
  await page.clock.runFor(1700);
  await button("Cancel").press("Enter");
  await expect(status).toHaveText("Demo connection canceled");
  await expect(button("Connect to demo")).toBeFocused();
  await page.keyboard.press("Enter");
  await page.clock.runFor(301);
  await expect(status).toHaveText("Connecting to demo host: Windows desktop");
  await expect(button("Cancel")).toBeFocused();
  await expect(artwork).toHaveCount(0);
  await page.clock.runFor(349);
  await expect(status).toHaveText("Demo preview active");
  await expect(artwork).toBeVisible();
  expect(requests).toEqual([]);
});

test("an interrupted preview drops the scene until explicit retry or return to picker", async ({ page }) => {
  const { button, status, artwork, requests } = await openRecoveryDemo(page);
  const host = button("Living room demo PC");
  const interrupt = button("Simulate interruption");
  const retry = button("Retry Living room demo PC");
  await host.press("Enter");
  await button("Connect to demo").press("Enter");
  await page.clock.runFor(650);
  await expect(artwork).toBeVisible();
  await button("Connection actions").press("Enter");
  await interrupt.focus();
  await page.keyboard.down("Enter");
  await expect(retry).toBeFocused();
  await page.keyboard.down("Enter"); // Held key repeats after the focus change.
  await page.keyboard.up("Enter");
  await expect(status).toHaveText("Preview interrupted · Living room demo PC");
  await expect(artwork).toHaveCount(0);
  await expect(button("Connection actions")).toHaveCount(0);
  await expect(button("Windows desktop")).toBeDisabled();
  await page.clock.runFor(10000);
  await expect(retry).toBeFocused();

  await retry.press("Enter");
  await expect(status).toHaveText("Retrying demo host: Living room demo PC");
  await expect(button("Cancel")).toBeFocused();
  await expect(artwork).toHaveCount(0);
  await page.clock.runFor(650);
  await expect(artwork).toBeVisible();
  await expect(button("Disconnect")).toBeFocused();
  await expect(page.getByText("Living room demo PC · Local illustration, not video")).toBeVisible();

  await button("Connection actions").press("Enter");
  await interrupt.press("Space");
  await page.keyboard.press("Tab");
  await expect(button("Back to host picker")).toBeFocused();
  await page.keyboard.press("Enter");
  await expect(host).toBeFocused();
  await page.clock.runFor(10000);
  await expect(status).toHaveText("Choose a demo host");
  await expect(artwork).toHaveCount(0);
  expect(requests).toEqual([]);
});

test("recovery actions fit the viewer on laptop, narrow and intermediate layouts", async ({ page }) => {
  await page.emulateMedia({ reducedMotion: "reduce" });
  const { button, requests } = await openRecoveryDemo(page);
  await button("Living room demo PC").click();
  async function checkLayout() {
    // Above 780px the picker moves beside the viewer, narrowing it again.
    for (const width of [320, 360, 361, 494, 495, 680, 681, 803, 804, 1013, 1014, 1280]) {
      await page.setViewportSize({ width, height: width === 1280 ? 720 : 750 });
      const fits = await page.evaluate(() => {
        const panel = document.querySelector(".viewer")!.getBoundingClientRect();
        return (
          document.documentElement.scrollWidth === innerWidth &&
          [...document.querySelectorAll("footer button")].every((button) => {
            const box = button.getBoundingClientRect();
            return (
              box.left >= panel.left && box.right <= panel.right && button.scrollWidth <= button.clientWidth
            );
          })
        );
      });
      expect(fits, `actions fit at ${width}px`).toBe(true);
    }
    await page.evaluate(() => window.scrollTo(0, 0));
    for (const action of await page.locator("footer button:visible").all()) {
      await expect(action).toBeInViewport({ ratio: 1 });
    }
  }
  await checkLayout();
  await button("Connect to demo").click();
  await page.clock.runFor(650);
  await button("Connection actions").click();
  await expect(button("Simulate interruption")).toBeVisible();
  await checkLayout();
  await button("Simulate interruption").dblclick();
  await expect(button("Retry Living room demo PC")).toBeFocused();
  await expect(page.getByText("Simulated demo failure")).toBeVisible();
  await checkLayout();
  expect(requests).toEqual([]);
});

test("keyboard theme choices apply immediately, persist and follow the system only on request", async ({
  page,
}) => {
  const requests = await blockExternalRequests(page);
  await page.emulateMedia({ colorScheme: "light" });
  await page.goto("/");
  const picker = page.getByRole("button", { name: /^Theme:/ });
  const canvas = page.locator("html");
  const option = (name: string) => page.getByRole("radio", { name });
  await expect(picker).toHaveAccessibleName("Theme: Ocean Depths");
  await expect(canvas).toHaveCSS("color-scheme", "dark");
  await expect(canvas).toHaveCSS("background-color", "rgb(8, 17, 30)");
  await picker.press("Enter");
  await expect(option("Ocean Depths")).toBeFocused();
  const menu = page.locator("#themes");
  await expect(menu).toHaveCSS("background-color", "rgb(16, 30, 45)");
  const swatches = await menu
    .locator("[data-theme]")
    .evaluateAll((choices) => choices.map((choice) => getComputedStyle(choice).backgroundImage));
  expect(new Set(swatches).size).toBe(4);
  expect(swatches.every((image) => image.startsWith("linear-gradient("))).toBe(true);
  for (const [name, id, scheme, background, panel] of [
    ["Arctic Bloom", "arctic", "light", "rgb(241, 245, 254)", "rgb(255, 255, 255)"],
    ["Sunset Drift", "sunset", "dark", "rgb(27, 16, 28)", "rgb(41, 26, 43)"],
    ["Mint Breeze", "mint", "light", "rgb(241, 250, 246)", "rgb(255, 255, 255)"],
  ]) {
    await page.keyboard.press("ArrowDown");
    await expect(option(name)).toBeChecked();
    await expect(canvas).toHaveAttribute("data-theme", id);
    await expect(canvas).toHaveCSS("color-scheme", scheme);
    await expect(canvas).toHaveCSS("background-color", background);
    await expect(menu).toHaveCSS("background-color", panel);
  }
  await page.keyboard.press("Escape");
  await expect(picker).toBeFocused();
  await page.reload();
  await expect(picker).toHaveAccessibleName("Theme: Mint Breeze");
  await page.emulateMedia({ colorScheme: "dark" });
  await expect(canvas).toHaveAttribute("data-theme", "mint");
  await picker.click();
  await page.getByText("System", { exact: false }).click();
  await expect(canvas).toHaveAttribute("data-theme", "ocean");
  await page.reload();
  await expect(picker).toHaveAccessibleName("Theme: System");
  await page.emulateMedia({ colorScheme: "light" });
  await expect(canvas).toHaveAttribute("data-theme", "arctic");
  await page.emulateMedia({ colorScheme: "dark" });
  await expect(canvas).toHaveAttribute("data-theme", "ocean");
  await picker.click();
  await picker.click();
  await expect(option("System")).toBeHidden();
  await picker.press("Enter");
  await expect(option("System")).toBeFocused();
  await page.keyboard.press("Tab");
  await expect(page.getByRole("button", { name: "Windows desktop" })).toBeFocused();
  await expect(option("System")).toBeHidden();
  expect(requests).toEqual([]);
});

test("blocked theme storage leaves the selected host and session usable", async ({ page }) => {
  await page.addInitScript(() => {
    Object.defineProperty(window, "localStorage", {
      get() {
        throw new DOMException("Storage denied", "SecurityError");
      },
    });
  });
  const { button, status, artwork } = await openRecoveryDemo(page);
  await button("Living room demo PC").click();
  await button("Connect to demo").click();
  await page.clock.runFor(650);
  await button("Theme: Ocean Depths").click();
  await page.getByText("Sunset Drift", { exact: false }).click();
  await page.keyboard.press("Escape");
  await expect(button("Theme: Sunset Drift")).toBeFocused();
  await expect(status).toHaveText("Demo preview active");
  await expect(artwork).toBeVisible();
  await button("Disconnect").click();
  await expect(button("Living room demo PC")).toHaveAttribute("aria-pressed", "true");
  await page.reload();
  await expect(button("Theme: Ocean Depths")).toBeVisible();
});

test("the picker and main action fit small screens and retain visible forced-color focus", async ({
  page,
}) => {
  await page.goto("/");
  const picker = page.getByRole("button", { name: /^Theme:/ });
  for (const [width, height] of [
    [1280, 720],
    [375, 812],
    [320, 750],
  ]) {
    await page.setViewportSize({ width, height });
    await expect(page.getByRole("button", { name: "Connect to demo" })).toBeInViewport({ ratio: 1 });
    await picker.press("Enter");
    await expect(page.getByRole("group", { name: "Theme" })).toBeInViewport({ ratio: 1 });
    await page.keyboard.press("Escape");
    expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBe(width);
  }
  await page.emulateMedia({ forcedColors: "active", reducedMotion: "reduce" });
  await picker.press("Enter");
  await page.keyboard.press("ArrowDown");
  await expect(page.getByRole("radio", { name: "Arctic Bloom" })).toBeChecked();
  await expect(page.locator("label:has(:focus-visible)")).toHaveCSS("outline-style", "solid");
  await page.keyboard.press("Escape");
  await page.keyboard.press("Tab");
  const selected = page.getByRole("button", { name: "Windows desktop" });
  await expect(selected).toBeFocused();
  await expect(selected).toHaveCSS("outline-style", "solid");
  await expect(selected).toHaveAccessibleDescription("Available");
  await expect(page.getByRole("button", { name: "Spare desktop" })).toHaveAccessibleDescription("Offline");
});
