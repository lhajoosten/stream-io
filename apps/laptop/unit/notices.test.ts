import { readFileSync } from "node:fs";
import { createRequire } from "node:module";
import { dirname, join } from "node:path";
import { build } from "vite";
import { expect, test } from "vitest";

const builds = [
  { entry: "accounts", names: [/^assets\/index-.*\.css$/, /^assets\/index-.*\.js$/, /^index\.html$/] },
  { entry: "setup", names: [/^index\.html$/, /^setup\.css$/, /^setup\.js$/] },
  { entry: "native", names: [/^index\.html$/, /^session\.css$/] },
];

const appRequire = createRequire(import.meta.url);
const reactDomRequire = createRequire(appRequire.resolve("react-dom/package.json"));

function license(name: string) {
  const directory =
    name === "scheduler"
      ? dirname(reactDomRequire.resolve("scheduler/package.json"))
      : join("node_modules", name);
  return readFileSync(join(directory, "LICENSE"), "utf8").trim();
}

test.each(builds)(
  "isolates the $entry entry and keeps its legal notices",
  { timeout: 30000 },
  async ({ entry, names }) => {
    // Exercise Vite's normal minification without overwriting production assets.
    const bundle = await build({
      configFile: `vite.${entry}.config.ts`,
      logLevel: "silent",
      build: { write: false },
    });
    if (Array.isArray(bundle) || !("output" in bundle)) throw new Error("Expected one client bundle");
    expect(bundle.output).toHaveLength(names.length);
    expect(bundle.output.map((file) => file.fileName)).toEqual(
      expect.arrayContaining(names.map((name) => expect.stringMatching(name))),
    );

    const scripts = bundle.output
      .filter((file) => file.type === "chunk")
      .map((file) => file.code)
      .join("\n");
    const stylesheet = bundle.output.find((file) => file.type === "asset" && file.fileName.endsWith(".css"));
    if (stylesheet?.type !== "asset") throw new Error("Expected a client stylesheet");
    expect(String(stylesheet.source)).toContain("MIT License | https://tailwindcss.com");

    if (entry === "native") {
      expect(String(stylesheet.source)).toContain(license("tailwindcss"));
    } else {
      for (const name of ["react", "react-dom", "scheduler", "tailwindcss"]) {
        expect(scripts, `${name} license`).toContain(license(name));
      }
    }
    if (entry === "accounts") {
      expect(scripts).toContain(license("qrcode.react"));
      expect(scripts).toContain("Copyright (c) Project Nayuki.");
      expect(scripts).toContain("/api/auth/");
      expect(scripts).not.toContain("setup_start");
    } else {
      expect(scripts).not.toMatch(/qrcode\.react|Project Nayuki|\/api\/auth\//);
    }
    for (const file of bundle.output) {
      const source = file.type === "chunk" ? file.code : String(file.source);
      expect(source).not.toMatch(/Offline demo|Everyday play|Pair a PC|Connect to demo/);
    }
  },
);
