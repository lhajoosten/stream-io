import { deepEqual, equal } from "node:assert/strict";
import { createHash } from "node:crypto";
import { readFileSync } from "node:fs";
import { test } from "node:test";
import { runInNewContext } from "node:vm";

const assets = new URL("../../hosted-status-assets/", import.meta.url);
const script = readFileSync(new URL("dist/audit.js", assets), "utf8");

function audit(address = "https://tauri.localhost/index.html") {
  let hooked: ((event: { data: unknown }) => void) | undefined;
  let accesses = 0;
  const items: { textContent: string; label?: string }[] = [];
  const listener = { hidden: true };
  const list = {
    append(item: (typeof items)[number]) {
      items.push(item);
    },
    get childElementCount() {
      return items.length;
    },
  };
  runInNewContext(script, {
    location: new URL(address),
    document: {
      getElementById(id: string) {
        return id === "audit" ? list : id === "audit-listening" ? listener : null;
      },
      createElement(tag: string) {
        equal(tag, "li");
        return {
          textContent: "",
          label: "",
          setAttribute(name: string, value: string) {
            equal(name, "aria-label");
            this.label = value;
          },
        };
      },
    },
    window: {
      get chrome() {
        accesses += 1;
        return {
          webview: {
            addEventListener(type: string, callback: NonNullable<typeof hooked>) {
              equal(type, "message");
              equal(hooked, undefined);
              hooked = callback;
            },
          },
        };
      },
    },
  });

  return { items, listener, accesses, send: (data: unknown) => hooked?.({ data }) };
}

test("generated audit bytes match the reviewed fixture hash", () => {
  const expected = readFileSync(new URL("audit.sha256", assets), "utf8").trim();
  equal(createHash("sha256").update(script).digest("hex"), expected);
});

test("audit accepts only one ordered Ready and Playing status", () => {
  const { items, listener, send } = audit();
  equal(listener.hidden, false);
  const ready = { type: "streamio.fixed-preview.status", state: "ready" };
  const playing = { ...ready, state: "playing" };
  for (const invalid of [null, [], "ready", playing, { ...ready, command: "start" }, Object.create(ready)]) {
    send(invalid);
  }
  equal(items.length, 0);
  send(ready);
  send(ready);
  send(playing);
  send(playing);
  deepEqual(
    items.map((item) => [item.textContent, item.label]),
    [
      ["Received fixed preview ready", "Received fixed preview ready"],
      ["Received fixed preview playing", "Received fixed preview playing"],
    ],
  );
});

test("unexpected origins or URLs never open the one-way listener", () => {
  for (const address of [
    "http://tauri.localhost/",
    "https://other.invalid/",
    "https://tauri.localhost/other",
    "https://tauri.localhost/?next=main",
    "https://tauri.localhost/#seen",
  ]) {
    const { accesses, listener, items } = audit(address);
    equal(accesses, 0);
    equal(listener.hidden, true);
    equal(items.length, 0);
  }
});
