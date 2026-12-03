import { expect, test } from "@playwright/test";

test("selects a demo host, opens the local preview and disconnects by keyboard", async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 720 });
  const externalRequests: string[] = [];
  await page.route("**/*", (route) => {
    const url = new URL(route.request().url());
    if (url.origin === "http://127.0.0.1:4173") return route.continue();
    externalRequests.push(url.origin);
    return route.abort();
  });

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
  const width = await page.evaluate(() => document.documentElement.scrollWidth);
  expect(width).toBe(320);
});
