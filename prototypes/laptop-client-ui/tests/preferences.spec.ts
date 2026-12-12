import { expect, test, type Page } from "@playwright/test";

function button(page: Page, name: string) {
  return page.getByRole("button", { name, exact: true });
}

async function go(page: Page, ...steps: string[]) {
  for (const step of steps) await button(page, step).click();
}

function tab(page: Page, name: string) {
  return page.getByRole("tab", { name });
}

function volume(page: Page) {
  return page.getByRole("slider", { name: "Playback volume" });
}

async function pair(page: Page) {
  await go(
    page,
    "Pair a PC",
    "Continue on gaming PC",
    "Compare on laptop",
    "Confirm PC",
    "Switch to gaming PC",
    "Confirm laptop",
    "Return home",
  );
}

async function play(page: Page, audio = false) {
  await go(page, "Connect", "Review on gaming PC");
  const allow = page.getByRole("checkbox", { name: "Allow audio" });
  await expect(allow).not.toBeChecked();
  await expect(page.getByRole("checkbox", { name: "Allow input" })).not.toBeChecked();
  if (audio) await allow.check();
  await go(page, "Approve sharing", "View on laptop");
}

test("enlarged keyboard focus stays visible when the paired Streaming panel grows", async ({ page }) => {
  await page.setViewportSize({ width: 1366, height: 768 });
  await page.goto("/");
  await go(page, "Everyday play");
  await pair(page);
  await go(page, "Preferences");
  await page.evaluate(() => {
    document.documentElement.style.zoom = "200%";
  });
  await tab(page, "General").press("ArrowDown");
  await expect(tab(page, "Streaming")).toBeFocused();
  await expect(tab(page, "Streaming")).toBeInViewport({ ratio: 1 });
});

test("keyboard navigation, preview and reset affect only the current role", async ({ page }) => {
  await page.goto("/");
  await go(page, "Everyday play");
  await pair(page);
  await go(page, "Preferences");
  await expect(page.getByRole("heading", { name: "Preferences" })).toBeFocused();
  await tab(page, "General").press("ArrowDown");
  await expect(tab(page, "Streaming")).toBeFocused();
  await page.getByRole("radio", { name: "Low Latency" }).check();
  await tab(page, "Streaming").press("ArrowDown");
  await volume(page).press("Home");
  await volume(page).press("ArrowRight");
  await button(page, "Unmute").press("Enter");
  await tab(page, "Appearance").click();
  await go(page, "Choose theme");
  for (let i = 0; i < 3; i++) await page.keyboard.press("ArrowDown");
  await page.keyboard.press("Escape");
  await go(page, "Back", "Host center", "Preferences");
  await expect(button(page, "Theme: Ocean Depths")).toBeVisible();
  await tab(page, "Audio").click();
  await expect(volume(page)).toHaveCount(0);
  await tab(page, "General").click();
  await go(page, "Preview reset");
  await expect(page.getByRole("dialog")).not.toContainText("Playback");
  await go(page, "Restore defaults", "Back", "Laptop", "Preferences", "Preview reset");
  await expect(button(page, "Cancel")).toBeFocused();
  await expect(page.getByRole("dialog")).toContainText("70% volume, muted");
  await page.keyboard.press("Escape");
  await expect(button(page, "Preview reset")).toBeFocused();
  await expect(button(page, "Theme: Mint Breeze")).toBeVisible();
  await tab(page, "Audio").click();
  await expect(volume(page)).toHaveValue("1");
  await expect(button(page, "Mute")).toBeVisible();
  await tab(page, "Streaming").click();
  await expect(page.getByRole("radio", { name: "Low Latency" })).toBeChecked();
  await tab(page, "General").click();
  await go(page, "Preview reset", "Restore defaults");
  await expect(button(page, "Theme: Ocean Depths")).toBeVisible();
  await page.reload();
  await go(page, "Everyday play", "Preferences");
  await tab(page, "Audio").click();
  await expect(volume(page)).toHaveValue("70");
  await expect(button(page, "Unmute")).toBeVisible();
  await tab(page, "Streaming").click();
  await expect(page.getByRole("radio", { name: "Balanced" })).toBeChecked();
  await go(page, "Back");
  await play(page);
  await expect(page.getByText("Host audio off", { exact: true })).toBeVisible();
  await expect(button(page, "Preferences")).toHaveCount(0);
  await expect(volume(page)).toHaveCount(0);
});

test("saved quality survives restart, rejects incompatible choices and only restores by confirmation", async ({
  page,
}) => {
  await page.goto("/");
  await go(page, "Everyday play", "Preferences");
  await tab(page, "Streaming").click();
  const high = page.getByRole("radio", { name: "High Quality" });
  const fast = page.getByRole("radio", { name: "Low Latency" });
  const limit = page.getByRole("checkbox", { name: /8 Mb/ });
  await expect(high).toBeDisabled();
  await go(page, "Back");
  await pair(page);
  await go(page, "Preferences");
  await tab(page, "Streaming").click();
  await expect(page.getByText("Requested · Balanced · 1080p · 60 fps · 8 Mb/s")).toBeVisible();
  await fast.check();
  await expect(page.getByText("Requested · Low Latency · 1080p · 60 fps · 5 Mb/s")).toBeVisible();
  await go(page, "Back");
  await play(page);
  await go(page, "Session settings", "Save as working", "Disconnect");
  await go(page, "Preferences");
  await tab(page, "Streaming").click();
  await high.check();
  await page.reload();
  await go(page, "Everyday play", "Preferences");
  await tab(page, "Streaming").click();
  await expect(page.getByText("Requested · High Quality · 1080p · 60 fps · 12 Mb/s")).toBeVisible();
  await expect(page.getByText(/Actual resolution, frame rate and bitrate unavailable/)).toBeVisible();
  await limit.check();
  await expect(high).toBeDisabled();
  await go(page, "Restore Low Latency", "Cancel");
  await expect(high).toBeChecked();
  await go(page, "Back");
  await play(page);
  await expect(page.getByText(/No preset applied/)).toBeVisible();
  await go(page, "Session settings");
  await expect(button(page, "Save as working")).toHaveCount(0);
  await go(page, "Disconnect", "Preferences");
  await tab(page, "Streaming").click();
  await go(page, "Restore Low Latency", "Confirm Low Latency");
  await expect(fast).toBeChecked();
  await expect(fast).toBeFocused();
  await limit.uncheck();
  await high.check();
  await go(page, "Back");
  await play(page);
  await go(page, "Session settings", "Save as working", "Disconnect", "Preferences");
  await tab(page, "Streaming").click();
  await fast.check();
  await limit.check();
  await expect(page.getByText(/Saved preset unavailable/)).toBeVisible();
  await expect(button(page, "Restore High Quality")).toHaveCount(0);
  await expect(fast).toBeChecked();
});

test("output recovery preserves mute, video and volume without automatic rerouting", async ({ page }) => {
  await page.goto("/");
  await go(page, "Everyday play");
  await pair(page);
  await play(page, true);
  await expect(page.getByText("Choose an output · Muted locally")).toBeVisible();
  await volume(page).press("End");
  await go(page, "Session settings", "Use Headphones", "Remove output");
  await expect(page.getByText("Headphones disconnected · Muted locally")).toBeVisible();
  await expect(button(page, "Reconnect Headphones")).toBeFocused();
  await expect(button(page, "Pause motion")).toBeVisible();
  await go(page, "Use Laptop speakers", "Playback failure");
  await expect(page.getByText("Playback failed · Muted locally")).toBeVisible();
  await go(page, "Retry Laptop speakers", "Reconnect Headphones");
  await expect(page.getByText("Laptop speakers · Muted locally")).toBeVisible();
  await go(page, "Use Headphones", "Unmute", "Remove output", "Disconnect");
  await expect(button(page, "Connect")).toBeVisible();
  await page.reload();
  await go(page, "Everyday play");
  await play(page, true);
  await expect(page.getByText("Choose an output · Unmuted")).toBeVisible();
  await expect(volume(page)).toHaveValue("100");
  await go(page, "Disconnect", "Preferences");
  await tab(page, "Streaming").click();
  await page.getByRole("radio", { name: "Low Latency" }).check();
  await go(page, "Back", "Forget this PC", "Confirm forget");
  await pair(page);
  await go(page, "Preferences");
  await tab(page, "Streaming").click();
  await expect(page.getByRole("radio", { name: "Balanced" })).toBeChecked();
  await tab(page, "Audio").click();
  await expect(volume(page)).toHaveValue("100");
  await expect(button(page, "Mute")).toBeVisible();
});

test("storage errors keep safe defaults available without pairing or enabling anything", async ({ page }) => {
  await page.addInitScript(() => {
    Object.defineProperty(window, "localStorage", {
      get() {
        throw new Error("blocked");
      },
    });
  });
  await page.goto("/");
  await go(page, "Everyday play", "Preferences");
  await expect(page.getByText(/Playback preferences may only last/)).toBeVisible();
  await tab(page, "Audio").click();
  await expect(volume(page)).toHaveValue("70");
  await go(page, "Unmute");
  await volume(page).press("End");
  await tab(page, "General").click();
  await go(page, "Preview reset", "Restore defaults");
  await tab(page, "Audio").click();
  await expect(volume(page)).toHaveValue("70");
  await expect(button(page, "Unmute")).toBeVisible();
  await go(page, "Back");
  await expect(button(page, "Pair a PC")).toBeVisible();
});

test("preferences and keyboard focus fit narrow windows, reduced motion and forced colors", async ({
  page,
}) => {
  await page.emulateMedia({ reducedMotion: "reduce", forcedColors: "active" });
  await page.goto("/");
  await go(page, "Everyday play", "Preferences");
  for (const width of [320, 360, 361, 520, 521, 780, 781, 1280]) {
    await page.setViewportSize({ width, height: 720 });
    if (width <= 780) await page.getByRole("combobox").selectOption("Audio");
    else await tab(page, "Audio").click();
    await volume(page).press("ArrowLeft");
    await expect(volume(page)).toBeFocused();
    await expect(volume(page)).toHaveCSS("outline-width", "3px");
    expect(await volume(page).evaluate((el) => el.clientWidth)).toBeGreaterThan(74);
    expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBe(width);
  }
});

test("bad values and rejected writes cannot unmute playback or restore a stale profile", async ({ page }) => {
  await page.addInitScript(() => {
    localStorage.setItem("stream-io.laptop.audio.v1", JSON.stringify({ volume: 101, muted: false }));
    localStorage.setItem(
      "stream-io.laptop.quality.v1",
      JSON.stringify({ pairId: 1, quality: "High Quality" }),
    );
    const write = Storage.prototype.setItem;
    Storage.prototype.setItem = function (key, value) {
      if (key.startsWith("stream-io.laptop.")) throw new Error("quota");
      write.call(this, key, value);
    };
  });
  await page.goto("/");
  await go(page, "Everyday play");
  await pair(page);
  await go(page, "Preferences");
  await tab(page, "Audio").click();
  await expect(button(page, "Unmute")).toBeVisible();
  await expect(volume(page)).toHaveValue("70");
  await volume(page).press("ArrowLeft");
  await expect(volume(page)).toHaveValue("69");
  await expect(page.getByText(/Playback preferences may only last/)).toBeVisible();
  await tab(page, "Streaming").click();
  await expect(page.getByRole("radio", { name: "Balanced" })).toBeChecked();
  await page.getByRole("radio", { name: "Low Latency" }).check();
  await expect(page.getByText(/Requested · Low Latency/)).toBeVisible();
});
