import { expect, test, type Page } from "@playwright/test";

const button = (page: Page, name: string) => page.getByRole("button", { name, exact: true });
const heading = (page: Page) => page.getByRole("heading", { level: 1 });
const practiceKey = "stream-io.rehearsal.v1";
const pairSteps = [
  "Everyday play",
  "Pair a PC",
  "Continue on gaming PC",
  "Compare on laptop",
  "Confirm PC",
  "Switch to gaming PC",
  "Confirm laptop",
];

async function choose(page: Page, ...actions: string[]) {
  for (const action of actions) await button(page, action).click();
}

async function start(page: Page) {
  await page.clock.install({ time: new Date("2026-01-02T00:00:00Z") });
  await page.goto("/");
  await page.clock.pauseAt(new Date("2026-01-02T00:00:05Z"));
}

async function connect(page: Page) {
  await choose(page, "Connect");
  await expect(button(page, "Cancel")).toBeFocused();
  await page.clock.runFor(751);
  await expect(heading(page)).toHaveText("Waiting for Gaming PC to approve");
  await expect(button(page, "Cancel")).toBeFocused();
  await choose(page, "Review on gaming PC");
  await expect(page.getByText("Request pending · Sharing off")).toBeVisible();
  for (const name of ["Allow audio", "Allow input"]) {
    await expect(page.getByRole("checkbox", { name })).not.toBeChecked();
  }
}

test("guided setup explains each role, resumes only confirmed steps and keeps the demo separate", async ({
  page,
  baseURL,
}) => {
  const requests: string[] = [];
  await page.route("**/*", (route) => {
    if (new URL(route.request().url()).origin === baseURL) return route.continue();
    requests.push(new URL(route.request().url()).origin);
    return route.abort();
  });
  await start(page);
  await button(page, "Host center").press("Enter");
  await expect(heading(page)).toBeFocused();
  await expect(page.getByText("Idle", { exact: true })).toBeVisible();
  await choose(page, "Start on laptop");
  await expect(page.getByText(/supported decoder/)).toBeVisible();
  await choose(page, "Cancel setup", "Resume setup");
  await page.getByRole("combobox").selectOption("Den PC");
  await choose(page, "Continue on gaming PC");
  await expect(page.getByText(/supported encoder/)).toBeVisible();
  await choose(page, "Cancel setup");
  await page.reload();
  await choose(page, "Everyday play", "Resume setup");
  await expect(heading(page)).toHaveText("Prepare your gaming PC");
  await page.getByRole("combobox").selectOption("Travel laptop");
  await choose(page, "Compare on laptop");
  await expect(page.getByRole("heading", { name: /Den PC · Host at endpoint A/ })).toBeVisible();
  await choose(page, "Confirm PC", "Cancel setup", "Resume setup");
  await expect(heading(page)).toHaveText("Waiting for confirmation on the gaming PC");
  await choose(page, "Switch to gaming PC", "Cancel setup", "Resume setup", "Switch to gaming PC");
  await expect(heading(page)).toHaveText("Check the laptop");
  await choose(page, "Confirm laptop");
  await expect(button(page, "Test your setup")).toBeVisible();
  await expect(button(page, "Connect")).toHaveCount(0);
  await choose(page, "Return home", "Offline demo");
  await expect(page.getByRole("heading", { name: "Demo hosts" })).toBeVisible();
  await expect(button(page, "Everyday play")).toBeFocused();
  await expect(page.getByText("Den PC")).toHaveCount(0);
  await page.reload();
  await choose(page, "Everyday play");
  await expect(page.getByText("Den PC", { exact: true })).toBeVisible();
  await expect(page.getByText(/Not checked/)).toBeVisible();
  await button(page, "Connect").focus();
  await page.clock.runFor(3000);
  await expect(button(page, "Connect")).toBeFocused();
  await choose(page, "Host center");
  await expect(page.getByText("Paired · Not connected")).toBeVisible();
  await expect(page.getByText("Travel laptop", { exact: true })).toBeVisible();
  await expect(button(page, "Approve sharing")).toHaveCount(0);
  expect(requests).toEqual([]);
});

test("rejects mismatches, expired confirmations and stale resumes", async ({ page }) => {
  await start(page);
  await choose(page, ...pairSteps.slice(0, 4));
  await page.getByText("Simulation controls").click();
  await choose(page, "Simulate mismatch");
  await expect(page.getByRole("status")).toContainText("don’t match");
  await choose(page, ...pairSteps.slice(1, 5));
  await page.clock.runFor(120_000);
  await expect(page.getByRole("status")).toContainText("expired");
  await expect(button(page, "Confirm laptop")).toHaveCount(0);
  await choose(page, ...pairSteps.slice(1, 5), "Cancel setup");
  await page.clock.runFor(120_001);
  await choose(page, "Resume setup");
  await expect(page.getByRole("status")).toContainText("expired");
  await choose(page, ...pairSteps.slice(1, 5), "Cancel setup");
  await page.evaluate((key) => localStorage.removeItem(key), practiceKey);
  await choose(page, "Resume setup");
  await expect(button(page, "Pair a PC")).toBeVisible();
  await expect(button(page, "Connect")).toHaveCount(0);
});

test("the laptop waits for the PC and either role can end a request by keyboard", async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await start(page);
  await choose(page, ...pairSteps.slice(0, 3));
  await page.getByRole("combobox").selectOption("Travel laptop");
  await choose(page, "Compare on laptop", "Confirm PC");
  await expect(heading(page)).toBeFocused();
  await expect(button(page, "Confirm laptop")).toHaveCount(0);
  await page.keyboard.press("Tab");
  await expect(button(page, "Switch to gaming PC")).toBeFocused();
  await page.keyboard.press("Enter");
  await expect(heading(page)).toHaveText("Check the laptop");
  await page.keyboard.press("Tab");
  await expect(button(page, "Confirm laptop")).toBeFocused();
  await page.keyboard.press("Enter");
  await choose(page, "Return home", "Connect");
  await page.clock.runFor(2500);
  await expect(button(page, "Cancel")).toBeFocused();
  await expect(button(page, "Cancel")).toBeInViewport({ ratio: 1 });
  await expect(button(page, "Approve sharing")).toHaveCount(0);
  await page.keyboard.press("Enter");
  await expect(page.getByRole("status")).toContainText("canceled");
  await choose(page, "Connect");
  await page.clock.runFor(751);
  await page.keyboard.press("Tab");
  await expect(button(page, "Review on gaming PC")).toBeFocused();
  await page.keyboard.press("Enter");
  await expect(heading(page)).toHaveText("Request from Travel laptop");
  await expect(heading(page)).toBeFocused();
  await expect(button(page, "Stop sharing")).toHaveCount(0);
  await page.keyboard.press("Tab");
  await expect(button(page, "Decline")).toBeFocused();
  await expect(button(page, "Decline")).toBeInViewport({ ratio: 1 });
  await page.getByRole("checkbox", { name: "Allow audio" }).press("Space");
  await page.keyboard.press("Tab");
  await page.keyboard.press("Space");
  await expect(page.getByRole("checkbox", { name: "Allow input" })).toBeChecked();
  await button(page, "Decline").press("Enter");
  await expect(page.getByRole("status")).toContainText("declined");
  await expect(button(page, "Last session")).toHaveCount(0);
  await expect(heading(page)).toBeFocused();
  await connect(page);
  await choose(page, "Laptop", "Cancel", "Host center");
  await expect(button(page, "Approve sharing")).toHaveCount(0);
  await expect(page.getByText("Paired · Not connected")).toBeVisible();
});

test("cancel blocks stale completion, changed endpoint needs new pairing, corrupt data cannot connect", async ({
  page,
}) => {
  await start(page);
  await choose(page, ...pairSteps, "Return home", "Connect", "Cancel");
  await page.clock.runFor(2000);
  await expect(button(page, "Approve sharing")).toHaveCount(0);
  await expect(page.getByRole("status")).toContainText("canceled");
  await page.getByText("Simulation controls").click();
  await choose(page, "Change PC address");
  await page.reload();
  await choose(page, "Everyday play");
  await expect(page.getByText(/PC address changed/)).toBeVisible();
  await expect(button(page, "Connect")).toHaveCount(0);
  await expect(button(page, "Pair a PC")).toBeVisible();
  await choose(page, ...pairSteps.slice(1, 4));
  await expect(page.getByRole("heading", { name: /Host at endpoint B/ })).toBeVisible();
  await page.evaluate((key) => localStorage.setItem(key, "broken"), practiceKey);
  await page.reload();
  await choose(page, "Everyday play");
  await expect(page.getByText(/Unreadable practice pairing/)).toBeVisible();
  await expect(button(page, "Connect")).toHaveCount(0);
});

test("host approvals are independent, stop closes once, and display loss requires a fresh selection", async ({
  page,
}) => {
  await start(page);
  await choose(page, ...pairSteps, "Return home");
  await connect(page);
  await page.getByRole("combobox").selectOption("Display 2");
  await page.getByRole("checkbox", { name: "Allow audio" }).check();
  await button(page, "Approve sharing").press("Enter");
  await expect(page.getByText("Viewing Display 2")).toBeVisible();
  await expect(page.getByText("Allowed", { exact: true })).toHaveCount(1);
  await expect(page.getByText("Off", { exact: true })).toHaveCount(1);
  await expect(button(page, "Stop sharing")).toBeFocused();
  await page.keyboard.press("Enter");
  await page.keyboard.press("Enter");
  await expect(heading(page)).toHaveText("Stopping session…");
  await expect(button(page, "Connect")).toHaveCount(0);
  await page.clock.runFor(751);
  await expect(page.getByRole("status")).toContainText("Game still running");
  await choose(page, "Laptop");
  await connect(page);
  await page.getByRole("checkbox", { name: "Allow input" }).check();
  await choose(page, "Approve sharing");
  await page.getByText("Simulation controls").click();
  await page.getByLabel("Delay cleanup confirmation").check();
  await choose(page, "Remove selected display");
  await page.clock.runFor(751);
  await expect(heading(page)).toHaveText("Cleanup unconfirmed");
  await expect(button(page, "Connect")).toHaveCount(0);
  await expect(button(page, "Retry cleanup")).toBeFocused();
  await choose(page, "Retry cleanup");
  await page.clock.runFor(751);
  await expect(page.getByRole("status")).toContainText("Display removed");
  await expect(page.getByRole("combobox")).toHaveValue("");
  await choose(page, "Laptop");
  await connect(page);
  await expect(button(page, "Approve sharing")).toBeDisabled();
  await page.getByRole("combobox").selectOption("Display 1");
  await choose(page, "Approve sharing");
  await expect(page.getByText("Viewing Display 1")).toBeVisible();
  await expect(page.getByText("Off", { exact: true })).toHaveCount(2);
  await page.reload();
  await choose(page, "Host center");
  await expect(page.getByText("Paired · Not connected")).toBeVisible();
  await expect(button(page, "Stop sharing")).toHaveCount(0);
});

test("forget is confirmed, cancellable, and closes sharing before removing this PC", async ({ page }) => {
  await start(page);
  await choose(page, ...pairSteps, "Return home", "Forget this PC");
  await expect(button(page, "Cancel")).toBeFocused();
  await page.keyboard.press("Escape");
  await expect(button(page, "Forget this PC")).toBeFocused();
  await connect(page);
  await choose(page, "Approve sharing", "Laptop", "Forget this PC", "Confirm forget");
  await expect(heading(page)).toHaveText("Stopping session…");
  await expect(button(page, "Pair a PC")).toHaveCount(0);
  await page.clock.runFor(751);
  await expect(heading(page)).toBeFocused();
  await expect(button(page, "Pair a PC")).toBeVisible();
  await page.reload();
  await choose(page, "Everyday play");
  await expect(button(page, "Connect")).toHaveCount(0);
  await expect(button(page, "Pair a PC")).toBeVisible();
});

test("revocation immediately blocks a relaunch during teardown", async ({ page }) => {
  await start(page);
  await choose(page, ...pairSteps, "Return home");
  await connect(page);
  await choose(page, "Approve sharing", "Revoke laptop access", "Confirm revocation");
  await expect(heading(page)).toHaveText("Stopping session…");
  await page.reload();
  await choose(page, "Everyday play");
  await expect(button(page, "Connect")).toHaveCount(0);
  await expect(button(page, "Pair a PC")).toBeVisible();
});

test("blocked storage is explicit, playback and practice start from safe defaults on reload", async ({
  page,
}) => {
  await page.addInitScript(() => {
    Object.defineProperty(window, "localStorage", {
      get() {
        throw new DOMException("Unavailable", "SecurityError");
      },
    });
  });
  await start(page);
  await choose(page, ...pairSteps, "Return home");
  await expect(page.getByText(/Storage unavailable\. Changes apply here only/)).toBeVisible();
  await expect(page.getByText("Balanced", { exact: true })).toBeVisible();
  await page.reload();
  await choose(page, "Everyday play");
  await expect(button(page, "Pair a PC")).toBeVisible();
});

test("setup and host controls fit across themes and keep keyboard focus under forced colors", async ({
  page,
}) => {
  await start(page);
  await choose(page, "Everyday play");
  await page.emulateMedia({ reducedMotion: "reduce" });
  for (const name of ["Arctic Bloom", "Sunset Drift", "Mint Breeze", "Ocean Depths"]) {
    await page.getByRole("button", { name: /^Theme:/ }).click();
    await page.getByRole("radio", { name }).press("Space");
    await page.keyboard.press("Escape");
    for (const width of [320, 375, 640, 780, 781, 1280]) {
      await page.setViewportSize({ width, height: 750 });
      expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBe(width);
      await expect(button(page, "Pair a PC")).toBeInViewport({ ratio: 1 });
    }
  }
  await page.setViewportSize({ width: 320, height: 750 });
  await page.emulateMedia({ reducedMotion: "reduce", forcedColors: "active" });
  for (const label of [...pairSteps.slice(1), "Return home"]) {
    await button(page, label).press("Enter");
    expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBe(320);
  }
  await connect(page);
  await button(page, "Approve sharing").press("Enter");
  await expect(button(page, "Stop sharing")).toBeFocused();
  await expect(button(page, "Stop sharing")).toHaveCSS("outline-style", "solid");
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBe(320);
});

test("an interrupted forget stays blocked until the laptop finishes removal", async ({ page }) => {
  await start(page);
  await choose(page, ...pairSteps, "Return home");
  await connect(page);
  await choose(page, "Laptop", "Forget this PC", "Confirm forget");
  await page.reload();
  await choose(page, "Everyday play");
  await expect(button(page, "Connect")).toHaveCount(0);
  await choose(page, "Finish removal");
  await expect(button(page, "Pair a PC")).toBeVisible();
});

test("saved pairing cannot replace a fresh check when another window has revoked access", async ({
  page,
  context,
}) => {
  await start(page);
  await choose(page, ...pairSteps, "Return home");
  const other = await context.newPage();
  await other.goto("/");
  await choose(other, "Host center");
  await connect(page);
  await choose(page, "Approve sharing");
  await choose(other, "Revoke laptop access", "Confirm revocation");
  await expect(page.getByRole("status")).toContainText("practice pairing changed");
  await expect(button(page, "Pair a PC")).toBeVisible();
  await expect(button(page, "View on laptop")).toHaveCount(0);
});

async function panelBounds(page: Page, selector: string, widths: number[], breakpoint = 780) {
  const panels = page.locator(selector);
  await expect(panels).toHaveCount(2);
  for (const width of widths) {
    await page.setViewportSize({ width, height: 720 });
    const [left, right] = await panels.evaluateAll((nodes) =>
      nodes.map((node) => {
        const { x, y, width, bottom, right } = node.getBoundingClientRect();
        return { x, y, width, bottom, right };
      }),
    );
    const context = selector + " at " + width + "px";
    expect(left.width, context).toBeGreaterThan(0);
    expect(left.width, context).toBeCloseTo(right.width, 1);
    expect(await page.evaluate(() => document.documentElement.scrollWidth), context).toBe(width);
    if (width > breakpoint) {
      expect(left.right, context).toBeLessThanOrEqual(right.x);
      expect(left.y, context).toBeCloseTo(right.y, 1);
      expect(left.bottom, context).toBeCloseTo(right.bottom, 1);
    } else {
      expect(left.x, context).toBeCloseTo(right.x, 1);
      expect(left.bottom, context).toBeLessThanOrEqual(right.y);
    }
  }
}

const sizes = [320, 780, 781, 1024, 1440, 1280];
const cards = ".ep-layout > :is(section, aside, form)";

test("demo panel edges match through selection, preview and expanded actions", async ({ page }) => {
  await start(page);
  const panels = ".workspace > section";
  await panelBounds(page, panels, sizes);
  await choose(page, "Living room demo PC", "Connect to demo");
  await panelBounds(page, panels, [1280]);
  await page.clock.runFor(651);
  await panelBounds(page, panels, sizes);
  await choose(page, "Connection actions");
  await panelBounds(page, panels, sizes);
  await expect(button(page, "Simulate interruption")).toBeInViewport({ ratio: 1 });
});

test("setup, saved PC and host cards have equal bounds with separate simulation controls", async ({
  page,
}) => {
  await start(page);
  await choose(page, ...pairSteps.slice(0, 2));
  await panelBounds(page, cards, sizes);
  await choose(page, ...pairSteps.slice(2, 4));
  await panelBounds(page, cards, sizes);
  await page.getByText("Simulation controls").click();
  await panelBounds(page, cards, [1280]);
  await choose(page, "Confirm PC");
  await panelBounds(page, cards, sizes);
  await choose(page, ...pairSteps.slice(5), "Return home");
  await panelBounds(page, cards, sizes);
  await choose(page, "Host center");
  await panelBounds(page, cards, sizes);
  await choose(page, "Laptop", "Connect");
  await page.clock.runFor(751);
  await panelBounds(page, cards, sizes);
  await choose(page, "Review on gaming PC");
  await panelBounds(page, cards, sizes);
  await choose(page, "Approve sharing");
  await panelBounds(page, cards, sizes);
  await page.getByText("Simulation controls").click();
  await panelBounds(page, cards, [320, 1280]);
});

test("preferences and test stages share equal space on wide screens", async ({ page }) => {
  await start(page);
  await choose(page, ...pairSteps, "Return home", "Preferences");
  await panelBounds(page, ".pref-layout > :visible", sizes);
  await page.getByRole("tab", { name: "Streaming" }).click();
  await panelBounds(page, ".pref-layout > :visible", sizes);
  await choose(page, "Back", "Test your setup");
  await panelBounds(page, ".sp-test > *", [320, 900, 901, 1280], 900);
  await page.clock.fastForward(15_000);
  await expect(heading(page)).toHaveText("Closing session…");
  await page.clock.fastForward(800);
  await expect(heading(page)).toHaveText("Test complete");
  await panelBounds(page, ".sp-outcome > *", [320, 900, 901, 1280], 900);
});
