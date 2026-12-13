import { spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import { copyFileSync, readFileSync, rmSync } from "node:fs";
import { join, resolve } from "node:path";
import { isDeepStrictEqual } from "node:util";

const app = join(import.meta.dirname, "../..");
const tauri = join(app, "src-tauri");
const auditDist = "../hosted-status-assets/dist";
const auditTitle = "Stream I/O Hosted Status Audit";
const windowsTarget = "x86_64-pc-windows-msvc";

function execute(command: string, arguments_: string[], cwd: string, env = process.env) {
  const result = spawnSync(command, arguments_, { cwd, env, stdio: "inherit" });
  if (result.error) throw result.error;
  if (result.status !== 0)
    throw new Error(`${command} exited with status ${result.status ?? result.signal}.`);
}

function json(path: string) {
  return JSON.parse(readFileSync(path, "utf8"));
}

function verifyMetadata() {
  const result = spawnSync("cargo", ["metadata", "--locked", "--no-deps", "--format-version", "1"], {
    cwd: tauri,
    encoding: "utf8",
    stdio: ["ignore", "pipe", "inherit"],
  });
  if (result.error) throw result.error;
  if (result.status !== 0) throw new Error("Cargo metadata failed.");
  const metadata = JSON.parse(result.stdout) as {
    packages: {
      name: string;
      default_run: string;
      targets: { name: string; "required-features"?: string[] }[];
      features: Record<string, string[]>;
    }[];
  };
  const manifest = metadata.packages.find(({ name }) => name === "stream-io-laptop-shell");
  const requiredFeatures = {
    "stream-io-laptop-shell": ["native-session"],
    "stream-io-layout-probe": ["hosted-layout-probe"],
    "stream-io-media-probe": ["hosted-media-probe"],
    "stream-io-status-proof": ["hosted-status-proof"],
    "stream-io-setup-window": ["setup-window"],
  };
  if (
    manifest?.default_run !== "stream-io-laptop-shell" ||
    Object.entries(requiredFeatures).some(([target, expected]) => {
      const match = manifest.targets.find(({ name }) => name === target);
      return !isDeepStrictEqual(match?.["required-features"], expected);
    }) ||
    !isDeepStrictEqual(manifest.features["private-fixed-preview"], ["native-session", "tauri/unstable"]) ||
    !isDeepStrictEqual(manifest.features.default, ["native-session"])
  ) {
    throw new Error("Unexpected default connection target or implicit setup or probe feature.");
  }
}

function verifyAuditBoundary() {
  const base = json(join(tauri, "tauri.conf.json"));
  const audit = json(join(tauri, "tauri.hosted-status.conf.json"));
  // The generated fixture directory and the two display names are the only
  // permitted overrides. Preserve the default origin, CSP and capability boundary.
  const allowed = structuredClone(base);
  allowed.productName = auditTitle;
  allowed.build.frontendDist = auditDist;
  allowed.app.windows[0].title = auditTitle;
  if (!isDeepStrictEqual(audit, allowed)) {
    throw new Error("Status audit config differs from the exact allowed fixture overrides.");
  }
  if (
    !isDeepStrictEqual(base.app.security, audit.app.security) ||
    audit.app.withGlobalTauri !== false ||
    audit.app.windows.length !== 1 ||
    audit.app.windows[0].label !== "main" ||
    audit.app.windows[0].useHttpsScheme !== true ||
    audit.app.windows[0].url !== "index.html"
  ) {
    throw new Error("Status audit must retain the exact default origin, CSP and capability boundary.");
  }
  return audit;
}

function prepareAuditAssets() {
  const assets = join(app, "hosted-status-assets");
  const dist = join(assets, "dist");
  rmSync(dist, { recursive: true, force: true });
  execute(
    process.execPath,
    [join(app, "node_modules/typescript/bin/tsc"), "--project", join(assets, "tsconfig.json")],
    app,
  );
  // Pin the reviewed tsconfig output that the Rust executable later compares
  // with the exact script embedded in the Tauri context.
  const expected = readFileSync(join(assets, "audit.sha256"), "utf8").trim();
  const actual = createHash("sha256")
    .update(readFileSync(join(dist, "audit.js")))
    .digest("hex");
  if (actual !== expected)
    throw new Error("Generated status audit script does not match the reviewed fixture.");
  copyFileSync(join(assets, "index.html"), join(dist, "index.html"));
}

function buildAudit(targetDir: string) {
  const audit = verifyAuditBoundary();
  prepareAuditAssets();
  execute(
    "cargo",
    [
      "build",
      "--frozen",
      "--release",
      "--target",
      windowsTarget,
      "--no-default-features",
      "--features",
      "hosted-status-proof",
      "--bin",
      "stream-io-status-proof",
    ],
    tauri,
    {
      ...process.env,
      TAURI_CONFIG: JSON.stringify(audit),
      CARGO_TARGET_DIR: targetDir,
    },
  );
  execute("git", ["diff", "--exit-code", "--", "Cargo.lock"], tauri);
}

const [, , command, argument, ...extra] = process.argv;
if (command === "build-audit" && argument && extra.length === 0) {
  buildAudit(resolve(argument));
} else if (command === "prepare-audit" && !argument) {
  verifyAuditBoundary();
  prepareAuditAssets();
} else if (command === "verify-metadata" && !argument) {
  verifyMetadata();
} else {
  throw new Error("Usage: node build-assets.ts <verify-metadata|prepare-audit|build-audit <target-dir>>");
}
