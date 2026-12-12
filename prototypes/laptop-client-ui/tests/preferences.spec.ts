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

test("Devices points each role to its own pairing confirmation", async ({ page }) => {
  await page.goto("/");
  await go(page, "Everyday play");
  await pair(page);
  await go(page, "Preferences");
  await tab(page, "Devices").click();
  const panel = page.getByRole("tabpanel", { name: "Devices" });
  await expect(panel).toContainText("laptop home screen and choose Forget this PC");
  await expect(panel).toContainText("saved quality presets");
  await go(page, "Back", "Forget this PC");
  await expect(button(page, "Confirm forget")).toBeVisible();
  await go(page, "Cancel", "Host center", "Preferences");
  await tab(page, "Devices").click();
  await expect(panel).toContainText("Host center and choose Revoke laptop access");
  await expect(panel).toContainText("pair again to reconnect");
  await expect(panel).not.toContainText("Forget");
  await go(page, "Back", "Revoke laptop access");
  await expect(button(page, "Confirm revocation")).toBeVisible();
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

test("session reset keeps approvals, output and current request while restoring local defaults", async ({
  page,
}) => {
  await page.goto("/");
  await go(page, "Everyday play");
  await pair(page);
  await go(page, "Preferences");
  await tab(page, "Streaming").click();
  await page.getByRole("radio", { name: "Low Latency" }).check();
  await go(page, "Back", "Connect", "Review on gaming PC", "Theme: Ocean Depths");
  await page.getByText("Mint Breeze").click();
  await page.keyboard.press("Escape");
  await page.getByRole("checkbox", { name: "Allow audio" }).check();
  await page.getByRole("checkbox", { name: "Allow input" }).check();
  await go(page, "Approve sharing", "View on laptop", "Theme: Ocean Depths");
  await page.getByText("Sunset Drift").click();
  await page.keyboard.press("Escape");
  await volume(page).press("End");
  await go(page, "Unmute", "Session settings", "Use Headphones", "Save as working");
  const preview = button(page, "Preview reset");
  await preview.press("Enter");
  const dialog = page.getByRole("dialog", { name: "Reset Laptop preferences?" });
  await expect(dialog).toContainText("70% volume, muted now");
  await expect(dialog).toContainText("Balanced at next start, saved preset cleared now");
  await expect(dialog).toContainText("same request (Low Latency) and audio output");
  await expect(button(page, "Cancel")).toBeFocused();
  await page.keyboard.press("Enter");
  await expect(preview).toBeFocused();
  await expect(button(page, "Theme: Sunset Drift")).toBeVisible();
  await expect(button(page, "Saved for this pair")).toBeVisible();
  await expect(volume(page)).toHaveValue("100");
  await expect(page.getByText("Headphones · Unmuted")).toBeVisible();

  await preview.press("Enter");
  await page.keyboard.press("Tab");
  await expect(button(page, "Restore defaults")).toBeFocused();
  await page.keyboard.press("Enter");
  await expect(preview).toBeFocused();
  await expect(page.getByText("Laptop preferences restored.")).toBeVisible();
  await expect(button(page, "Theme: Ocean Depths")).toBeVisible();
  await expect(volume(page)).toHaveValue("70");
  await expect(page.getByText("Headphones · Muted locally")).toBeVisible();
  await expect(button(page, "Using Headphones")).toBeVisible();
  await expect(
    page.getByText("This session · Requested · Low Latency · 1080p · 60 fps · 5 Mb/s"),
  ).toBeVisible();
  await expect(page.getByText("Low Latency requested · Actual profile unavailable")).toBeVisible();
  await expect(page.getByText("Next session · Balanced · 1080p · 60 fps · 8 Mb/s")).toBeVisible();
  await expect(button(page, "Save as working")).toHaveCount(0);
  await expect(button(page, "Saved for this pair")).toHaveCount(0);
  await go(page, "Close menu", "Start practice");
  await expect(button(page, "Stop practice")).toBeVisible();
  await go(page, "Disconnect", "Host center");
  await expect(button(page, "Theme: Mint Breeze")).toBeVisible();

  await page.reload();
  await go(page, "Everyday play", "Preferences");
  await expect(button(page, "Theme: Ocean Depths")).toBeVisible();
  await tab(page, "Streaming").click();
  await expect(page.getByRole("radio", { name: "Balanced" })).toBeChecked();
  await expect(page.getByText("Saved for this pair · None")).toBeVisible();
  await go(page, "Back");
  await play(page, true);
  await expect(page.getByText("Choose an output · Muted locally")).toBeVisible();
  await expect(volume(page)).toHaveValue("70");
  await go(page, "Session settings", "Save as working");
  await expect(button(page, "Saved for this pair")).toBeVisible();
  await expect(page.getByText(/This session · Requested · Balanced/)).toBeVisible();
});

test("reset leaves host audio and input off and never saves a declined preset", async ({ page }) => {
  await page.goto("/");
  await go(page, "Everyday play");
  await pair(page);
  await go(page, "Preferences");
  await tab(page, "Streaming").click();
  await page.getByRole("radio", { name: "High Quality" }).check();
  await page.getByRole("checkbox", { name: /8 Mb/ }).check();
  await go(page, "Back");
  await play(page);
  await go(page, "Session settings", "Preview reset", "Restore defaults");
  await expect(page.getByText("Host audio off")).toBeVisible();
  await expect(page.getByText("Input off at host")).toBeVisible();
  await expect(button(page, "Start practice")).toHaveCount(0);
  await expect(button(page, "Unmute")).toHaveCount(0);
  await expect(button(page, "Use Headphones")).toHaveCount(0);
  await expect(volume(page)).toHaveCount(0);
  await expect(page.getByText(/No preset applied/)).toContainText("Balanced will be requested next session");
  await expect(page.getByText(/This session · Requested · High Quality/)).toBeVisible();
  await expect(button(page, "Save as working")).toHaveCount(0);
  await go(page, "Disconnect", "Preferences");
  await tab(page, "Streaming").click();
  await expect(page.getByRole("checkbox", { name: /8 Mb/ })).toBeChecked();
  await expect(page.getByText("Saved for this pair · None")).toBeVisible();
});

test("fullscreen preview stays readable at small sizes and Escape cancels only the dialog", async ({
  page,
}) => {
  await page.goto("/");
  await go(page, "Everyday play");
  await pair(page);
  await play(page, true);
  await go(page, "Unmute", "Fullscreen");
  await expect(button(page, "Exit fullscreen")).toBeVisible();
  await go(page, "Session settings");
  const preview = button(page, "Preview reset");
  for (const [width, height, zoom] of [
    [320, 480, "100%"],
    [800, 600, "200%"],
  ] as const) {
    await page.setViewportSize({ width, height });
    await page.emulateMedia({ forcedColors: width === 320 ? "active" : "none" });
    await page.evaluate((scale) => {
      document.documentElement.style.zoom = scale;
    }, zoom);
    await preview.press("Enter");
    const dialog = page.getByRole("dialog");
    await expect(button(page, "Cancel")).toBeFocused();
    await expect(button(page, "Restore defaults")).toBeInViewport({ ratio: 1 });
    await expect(dialog.getByRole("heading")).toBeInViewport({ ratio: 1 });
    expect(await dialog.evaluate((el) => el.scrollWidth <= el.clientWidth)).toBe(true);
    await page.keyboard.press("Shift+Tab");
    await page.keyboard.press("End");
    await expect(dialog.getByText(/Pairing, permissions/)).toBeInViewport({ ratio: 1 });
    await page.keyboard.press("Escape");
    await expect(preview).toBeFocused();
    await expect(preview).toBeInViewport({ ratio: 1 });
    await expect(button(page, "Mute")).toBeVisible();
    await expect(button(page, "Exit fullscreen")).toBeVisible();
  }
  await go(page, "Preview reset", "Restore defaults");
  await expect(preview).toBeFocused();
  await expect(preview).toBeInViewport({ ratio: 1 });
  await expect(button(page, "Unmute")).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(button(page, "Session settings")).toBeFocused();
  await expect(button(page, "Exit fullscreen")).toBeVisible();
});

test("a failed reset write applies safe choices in memory and warns about reload", async ({ page }) => {
  await page.goto("/");
  await go(page, "Everyday play");
  await pair(page);
  await play(page, true);
  await volume(page).press("Home");
  await go(page, "Unmute", "Session settings", "Use Laptop speakers");
  await page.evaluate(() => {
    Storage.prototype.setItem = () => {
      throw new Error("quota");
    };
  });
  await go(page, "Preview reset", "Restore defaults");
  await expect(page.getByText(/Defaults applied here/)).toBeVisible();
  await expect(page.getByText(/Playback preferences may only last/)).toBeVisible();
  await expect(page.getByText(/Theme couldn’t be saved/)).toBeVisible();
  await expect(volume(page)).toHaveValue("70");
  await expect(page.getByText("Laptop speakers · Muted locally")).toBeVisible();
  await page.reload();
  await go(page, "Everyday play", "Preferences");
  await tab(page, "Audio").click();
  await expect(volume(page)).toHaveValue("0");
  await expect(button(page, "Mute")).toBeVisible();
});

test("an interrupted preview discards pending confirmation when the pairing changes", async ({
  page,
  context,
}) => {
  await page.goto("/");
  await go(page, "Everyday play");
  await pair(page);
  await play(page, true);
  await volume(page).press("Home");
  await go(page, "Unmute", "Session settings", "Preview reset");
  await expect(button(page, "Cancel")).toBeFocused();
  const other = await context.newPage();
  await other.goto("/");
  await go(other, "Everyday play", "Forget this PC", "Confirm forget");
  await expect(page.getByRole("dialog")).toHaveCount(0);
  await expect(page.getByRole("group", { name: "Simulated play" })).toHaveCount(0);
  await expect(button(page, "Pair a PC")).toBeVisible();
  await go(page, "Preferences");
  await tab(page, "Audio").click();
  await expect(volume(page)).toHaveValue("0");
  await expect(button(page, "Mute")).toBeVisible();
});
