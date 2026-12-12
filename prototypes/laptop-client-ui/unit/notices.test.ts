import { readFileSync } from "node:fs";
import { build } from "vite";
import { expect, test } from "vitest";

function license(name: string) {
  return readFileSync(`node_modules/${name}/LICENSE`, "utf8").trim();
}

test.each([
  { mode: "production", configFile: "vite.config.ts" },
  { mode: "accounts", configFile: "vite.accounts.config.ts" },
])("preserves third-party notices in the $mode assets", { timeout: 30000 }, async ({ mode, configFile }) => {
  // Exercise Vite's normal minification without overwriting either preview directory.
  const bundle = await build({ mode, configFile, logLevel: "silent", build: { write: false } });
  if (Array.isArray(bundle) || !("output" in bundle)) throw new Error("Expected one client bundle");
  const scripts = bundle.output
    .filter((file) => file.type === "chunk")
    .map((file) => file.code)
    .join("\n");
  const hasTailwindBanner = bundle.output.some(
    (file) =>
      file.type === "asset" &&
      file.fileName.endsWith(".css") &&
      String(file.source).includes("MIT License | https://tailwindcss.com"),
  );
  expect(hasTailwindBanner).toBe(true);
  for (const name of ["react", "react-dom", "scheduler", "tailwindcss"]) {
    expect(scripts.includes(license(name)), `${name} license`).toBe(true);
  }
  if (mode === "accounts") {
    expect(scripts.includes(license("qrcode.react"))).toBe(true);
    expect(scripts.includes("Copyright (c) Project Nayuki.")).toBe(true);
  } else {
    expect(/qrcode\.react|Project Nayuki|\/api\/auth\//.test(scripts)).toBe(false);
  }
});
