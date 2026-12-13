import { spawn } from "node:child_process";
import { once } from "node:events";
import { appendFileSync } from "node:fs";
import { join } from "node:path";
import { createInterface } from "node:readline";
import { setTimeout as sleep } from "node:timers/promises";

export const modes = ["default", "layout", "media", "private-preview", "status"] as const;
export type Mode = (typeof modes)[number];

const notRun = {
  desktop: "NOT RUN: runner has no accessible current interactive input desktop.",
  runtime: "NOT RUN: installed Evergreen WebView2 runtime version could not be verified.",
  override: "NOT RUN: preexisting WebView2 override would make the smoke ambiguous.",
};

const layoutReceipt = "PASS hosted Tauri split layout initial-resized-minimized-restored";
const intentReceipt = "PASS native menu intent start-busy-stop-idle-start-stop";

const mediaSteps = [
  ["play", "media-worker-pending", "synthetic_worker_pending=1 paints=0"],
  ["stop", "media-pending-stopped", "worker_pending_during_stop=1 paints=0"],
  ["play", "media-pending-restart-denied", "restart_denied=1 worker_pending=1"],
  [null, "media-stale-joined", "worker_joined=1 stale_discarded=1 paints=0 restart_available=1"],
  ["play", "media-first-painted", "native_first_paint=1 pts=0"],
  ["stop", "media-stopped", "stopped=1 pane_released=1"],
  ["play", "media-restart-first", "native_restart_first=1 pts=0"],
  ["resize", "media-resized", "native_resized_split=1 paints=1"],
  ["minimize", "media-minimized", "native_minimized=1 paints=1"],
  ["restore", "media-restored", "native_restored_split=1 paints_before_resume=1"],
  [null, "media-completed", "fresh_paints=4 ordered_pts=0,333333,666666,1000000 pane_released=1"],
  ["play", "media-setup-failed", "setup_failed_after_attach=1 paints=0 pane_released=1"],
  ["play", "media-close-active", "native_active_at_close=1 pts=0"],
] as const;

export function runnerTemp() {
  const temp = process.env.RUNNER_TEMP;
  if (!temp) throw new Error("Missing verified hosted PE receipt.");
  return temp;
}

export function nativeHelper() {
  return join(runnerTemp(), "stream-io-shell-harness", "smoke-native.exe");
}

export function binaryPath(mode: Mode) {
  const output =
    mode === "status"
      ? "stream-io-tauri-status"
      : mode === "private-preview"
        ? "stream-io-tauri-private-ui"
        : "stream-io-tauri";
  const name =
    mode === "status"
      ? "stream-io-status-proof"
      : mode === "media"
        ? "stream-io-media-probe"
        : mode === "layout"
          ? "stream-io-layout-probe"
          : "stream-io-laptop-shell";
  return join(runnerTemp(), output, "x86_64-pc-windows-msvc", "release", name + ".exe");
}

class NativeSmoke {
  private child;
  private lines;
  private closed;

  constructor(mode: Mode, sha: string) {
    this.child = spawn(nativeHelper(), [mode, sha], { stdio: ["pipe", "pipe", "inherit"] });
    this.child.stdin.on("error", () => {
      // The exit status and stderr carry the native failure if it closes its pipe.
    });
    this.lines = createInterface({ input: this.child.stdout, crlfDelay: Infinity })[Symbol.asyncIterator]();
    this.closed = once(this.child, "close") as Promise<[number | null, NodeJS.Signals | null]>;
    void this.closed.catch(() => {
      // Awaited by the caller during cleanup, including failed launches.
    });
  }

  async next() {
    const reply = await this.lines.next();
    if (reply.done) throw new Error("Hosted native smoke stopped before replying.");
    return reply.value;
  }

  async send(command: string) {
    this.child.stdin.write(command + "\n");
    return this.next();
  }

  async finish(expectCleanup: boolean) {
    if (expectCleanup) this.child.stdin.end("quit\n");
    else this.child.stdin.end();
    const [exit, signal] = await this.closed;
    if (exit !== 0) throw new Error(`Hosted native smoke exited with status ${exit ?? signal}.`);
    if (expectCleanup && (await this.next()) !== "stopped") {
      throw new Error("Hosted native smoke did not confirm temporary profile cleanup.");
    }
  }
}

type Request = (command: string) => Promise<string>;

async function check(request: Request, command: string) {
  const response = await request(command);
  if (response !== "yes" && response !== "no") {
    throw new Error("Unexpected hosted native smoke check response.");
  }
  return response === "yes";
}

async function action(request: Request, command: string) {
  if ((await request(command)) !== "ok") {
    throw new Error("Unexpected hosted native smoke action response.");
  }
}

async function until(request: Request, command: string, interval: number, deadline: number, message: string) {
  while (performance.now() < deadline) {
    if (await check(request, command)) return;
    await sleep(interval);
  }
  throw new Error(message);
}

async function privatePreview(request: Request) {
  const waitTitle = (phase: string) =>
    until(
      request,
      `title ${phase}`,
      50,
      performance.now() + 6_000,
      "Private preview did not publish the expected finite native status.",
    );

  await waitTitle("ready");
  await action(request, "diagnostics Idle");
  await action(request, "play");
  await waitTitle("playing");
  await action(request, "stop");
  await waitTitle("stopped");
  await action(request, "diagnostics Stopped");
  await action(request, "play");
  await waitTitle("complete");
  await action(request, "diagnostics Complete");
  await action(request, "play");
  await waitTitle("playing");
  await action(request, "diagnostics Playing");
}

export async function exerciseSmoke(
  mode: Mode,
  runtime: string,
  request: Request,
  log: (line: string) => void = console.log,
) {
  const startup = performance.now() + 20_000;
  await until(
    request,
    "discover",
    250,
    startup,
    "Verified shell did not create an owned window before the deadline.",
  );
  if (mode === "layout") {
    // Defer content checks until the probe has remeasured both restored rectangles.
    await until(
      request,
      "marker tauri-layout-receipt",
      100,
      startup,
      "Hosted geometry did not reach restored-layout verification before the startup deadline.",
    );
  }
  if (mode === "private-preview" || mode === "status") {
    const probe = mode === "status" ? "Status proof" : "Private preview";
    const started = performance.now();
    await until(
      request,
      "webview",
      100,
      started + 45_000,
      `${probe} WebView child did not become visible within 45 seconds.`,
    );
    log(
      `${probe} WebView child visible ${Math.trunc(performance.now() - started)} ms after window discovery.`,
    );
  }

  const accessibility = await request("ax");
  let code = 20;
  if (accessibility === "timeout") {
    log("Scoped accessibility worker timed out before the close request.");
  } else {
    if (!/^[0-9]+$/.test(accessibility)) throw new Error("Invalid owned accessibility worker status.");
    code = Number(accessibility);
    log(`Scoped accessibility worker exited with status ${code}.`);
  }

  switch (mode) {
    case "default":
      await action(request, "connection");
      break;
    case "layout":
      if (code !== 0) {
        throw new Error("Hosted native intent probe requires the bundled connection instructions.");
      }
      await action(request, "geometry");
      await until(
        request,
        "marker tauri-native-intent-receipt",
        100,
        performance.now() + 5_000,
        "Expected the fixed owned native menu intent receipt.",
      );
      break;
    case "media":
      if (code !== 0) throw new Error("Hosted media probe requires the bundled connection instructions.");
      for (const [command, marker] of mediaSteps) {
        if (command) await action(request, command);
        await until(
          request,
          `marker ${marker}`,
          100,
          performance.now() + 8_000,
          `Owned fixed-media step did not finish: ${marker}.`,
        );
      }
      break;
    case "private-preview":
      if (code !== 0) throw new Error("Private preview requires the bundled connection instructions.");
      await privatePreview(request);
      break;
    case "status":
      break;
  }

  // This requests close on the original owned HWND, checks the exit code and
  // profile, and waits for every WebView2 descendant to exit before receipts.
  await action(request, "close");

  const evergreen = `(Evergreen ${runtime}).`;
  switch (mode) {
    case "status":
      if (code !== 0) throw new Error("Owned WebView2 audit did not receive both exact finite statuses.");
      return `PASS hosted one-way WebView2 status: exact main audit Ready and Playing, regular close and drained owned Job ${evergreen}`;
    case "private-preview":
      return `PASS private normal app binary: fixed native Playing, Stop, complete restart, read-only Diagnostics with four software markers and reset, and close while active with drained Job ${evergreen}`;
    case "media":
      for (const [, marker, value] of [
        ...mediaSteps,
        [null, "media-closed", "worker_joined=1 cache_released=1 timer_disarmed=1"],
      ]) {
        if (!(await check(request, `receipt ${marker} ${value}`))) {
          throw new Error("Invalid owned fixed-media receipt.");
        }
      }
      return `PASS hosted fixed-media pending stop/stale join, setup failure with zero paints, active resize/minimize/restore, ordered restart, active close, and drained Job ${evergreen}`;
    case "layout":
      if (!(await check(request, `receipt tauri-layout-receipt ${layoutReceipt}`)) || code !== 0) {
        throw new Error("Geometry probe lacked the fixed native receipt or bundled connection instructions.");
      }
      if (!(await check(request, `receipt tauri-native-intent-receipt ${intentReceipt}`))) {
        throw new Error("Unexpected owned native intent receipt.");
      }
      return `${layoutReceipt} with bundled connection instructions, verified native menu intents, natural close, and drained owned Job ${evergreen}`;
    case "default":
      if (code === 20) {
        return `NOT RUN: owned shell closed, but WebView2 document accessibility was unavailable ${evergreen}`;
      }
      if (code === 0) {
        return `PASS: exact release PE opened the bundled connection instructions, reported missing local pairing and closed normally ${evergreen}`;
      }
      throw new Error("Scoped accessibility probe failed or did not match the native connection page.");
  }
}

function report(line: string) {
  console.log(line);
  if (process.env.GITHUB_STEP_SUMMARY) appendFileSync(process.env.GITHUB_STEP_SUMMARY, line + "\n");
}

export async function runSmoke(mode: Mode, sha: string) {
  if (!/^[A-F0-9]{64}$/.test(sha)) throw new Error("Missing verified hosted PE receipt.");
  const native = new NativeSmoke(mode, sha);
  let ready = false;
  let result: string;
  let exit = 0;
  try {
    const startup = await native.next();
    const version = /^ready ([0-9]+\.[0-9]+\.[0-9]+\.[0-9]+)$/.exec(startup);
    const skip = /^skip (desktop|runtime|override)$/.exec(startup);
    if (version) {
      ready = true;
      result = await exerciseSmoke(mode, version[1], (command) => native.send(command));
    } else if (skip) {
      result = notRun[skip[1] as keyof typeof notRun];
      if (mode !== "default") exit = 78;
    } else {
      throw new Error("Unexpected hosted native smoke startup response.");
    }
  } finally {
    await native.finish(ready);
  }
  report(result);
  return exit;
}
