import { deepEqual, match, rejects } from "node:assert/strict";
import { test } from "node:test";

import { exerciseSmoke, type Mode } from "./smoke.ts";

function mockSmoke(mode: Mode, accessibility = "0", invalidReceipt?: string) {
  const commands: string[] = [];
  const output: string[] = [];
  const result = exerciseSmoke(
    mode,
    "123.4.5.6",
    async (command) => {
      commands.push(command);
      if (command === "ax") return accessibility;
      if (command === invalidReceipt) return "no";
      if (/^(discover$|webview$|marker |receipt |title )/.test(command)) return "yes";
      return "ok";
    },
    (line) => output.push(line),
  );
  return { commands, output, result };
}

test("default accessibility is skipped only after a normal owned close", async () => {
  const unavailable = mockSmoke("default", "timeout");
  match(await unavailable.result, /^NOT RUN: owned shell closed/);
  deepEqual(unavailable.commands, ["discover", "ax", "connection", "close"]);
  deepEqual(unavailable.output, ["Scoped accessibility worker timed out before the close request."]);

  const wrongContent = mockSmoke("default", "22");
  await rejects(wrongContent.result, /did not match the native connection page/);
  deepEqual(wrongContent.commands, ["discover", "ax", "connection", "close"]);
});

test("geometry waits for restored rectangles, issues the owned menu proof and reads final receipts", async () => {
  const geometry = mockSmoke("layout");
  match(await geometry.result, /^PASS hosted Tauri split layout initial-resized-minimized-restored/);
  deepEqual(geometry.commands, [
    "discover",
    "marker tauri-layout-receipt",
    "ax",
    "geometry",
    "marker tauri-native-intent-receipt",
    "close",
    "receipt tauri-layout-receipt PASS hosted Tauri split layout initial-resized-minimized-restored",
    "receipt tauri-native-intent-receipt PASS native menu intent start-busy-stop-idle-start-stop",
  ]);
});

test("fixed media runs every action before checking exact receipts after close", async () => {
  const media = mockSmoke("media");
  match(await media.result, /^PASS hosted fixed-media pending stop\/stale join/);
  const close = media.commands.indexOf("close");
  deepEqual(media.commands.slice(0, close), [
    "discover",
    "ax",
    "play",
    "marker media-worker-pending",
    "stop",
    "marker media-pending-stopped",
    "play",
    "marker media-pending-restart-denied",
    "marker media-stale-joined",
    "play",
    "marker media-first-painted",
    "stop",
    "marker media-stopped",
    "play",
    "marker media-restart-first",
    "resize",
    "marker media-resized",
    "minimize",
    "marker media-minimized",
    "restore",
    "marker media-restored",
    "marker media-completed",
    "play",
    "marker media-setup-failed",
    "play",
    "marker media-close-active",
  ]);
  const receipts = media.commands.slice(close + 1);
  deepEqual(receipts.length, 14);
  for (const receipt of receipts) match(receipt, /^receipt media-[a-z-]+ .+/);
  const finalReceipt = "receipt media-closed worker_joined=1 cache_released=1 timer_disarmed=1";
  deepEqual(receipts.at(-1), finalReceipt);

  const invalid = mockSmoke("media", "0", finalReceipt);
  await rejects(invalid.result, /Invalid owned fixed-media receipt/);
});

test("private preview checks read-only diagnostics in every phase and closes while playing", async () => {
  const preview = mockSmoke("private-preview");
  match(await preview.result, /^PASS private normal app binary/);
  deepEqual(preview.commands, [
    "discover",
    "webview",
    "ax",
    "title ready",
    "diagnostics Idle",
    "play",
    "title playing",
    "stop",
    "title stopped",
    "diagnostics Stopped",
    "play",
    "title complete",
    "diagnostics Complete",
    "play",
    "title playing",
    "diagnostics Playing",
    "close",
  ]);
});

test("one-way status requires the scoped audit to observe both texts", async () => {
  const status = mockSmoke("status");
  match(await status.result, /^PASS hosted one-way WebView2 status/);
  deepEqual(status.commands, ["discover", "webview", "ax", "close"]);

  const missingPlaying = mockSmoke("status", "39");
  await rejects(missingPlaying.result, /did not receive both exact finite statuses/);
  deepEqual(missingPlaying.commands, ["discover", "webview", "ax", "close"]);
});
