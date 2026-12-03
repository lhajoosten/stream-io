import { expect, test, type Page } from "@playwright/test";

async function blockExternalRequests(page: Page) {
  const externalRequests: string[] = [];
  await page.route("**/*", (route) => {
    const url = new URL(route.request().url());
    if (url.origin === "http://127.0.0.1:4173") return route.continue();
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

test("cancels a single pending demo, reconnects to the same host and switches via the picker", async ({ page }) => {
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
