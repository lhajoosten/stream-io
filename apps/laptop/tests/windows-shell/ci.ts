import { spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import { appendFileSync, copyFileSync, readFileSync, readdirSync, rmSync } from "node:fs";
import { join } from "node:path";
import { isDeepStrictEqual } from "node:util";

import { binaryPath, modes, nativeHelper, runnerTemp, runSmoke, type Mode } from "./smoke.ts";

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

function buildNativePage() {
  const expectedNode = "v" + readFileSync(join(app, ".nvmrc"), "utf8").trim();
  if (process.version !== expectedNode) throw new Error("Unexpected Node version");

  // The runner provides npm as a CMD shim on Windows. The commands here are fixed.
  const npm = process.platform === "win32" ? "npm.cmd" : "npm";
  const version = spawnSync(npm, ["--version"], {
    cwd: app,
    encoding: "utf8",
    shell: process.platform === "win32",
  });
  if (version.error) throw version.error;
  if (version.status !== 0 || version.stdout.trim() !== json(join(app, "package.json")).engines.npm) {
    throw new Error("Unexpected npm version");
  }
  for (const arguments_ of [
    ["ci", "--prefer-offline", "--ignore-scripts", "--no-audit", "--no-fund"],
    ["run", "build:native"],
  ]) {
    const result = spawnSync(npm, arguments_, {
      cwd: app,
      stdio: "inherit",
      shell: process.platform === "win32",
    });
    if (result.error) throw result.error;
    if (result.status !== 0) throw new Error(`npm exited with status ${result.status ?? result.signal}.`);
  }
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
    throw new Error("Hosted audit config differs from the exact allowed fixture overrides.");
  }
  if (
    !isDeepStrictEqual(base.app.security, audit.app.security) ||
    audit.app.withGlobalTauri !== false ||
    audit.app.windows.length !== 1 ||
    audit.app.windows[0].label !== "main" ||
    audit.app.windows[0].useHttpsScheme !== true ||
    audit.app.windows[0].url !== "index.html"
  ) {
    throw new Error("Hosted audit must retain the exact default origin, CSP and capability boundary.");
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
    throw new Error("Generated hosted audit script does not match the reviewed fixture.");
  copyFileSync(join(assets, "index.html"), join(dist, "index.html"));
}

function buildAudit() {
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
      CARGO_TARGET_DIR: join(runnerTemp(), "stream-io-tauri-status"),
    },
  );
  execute("git", ["diff", "--exit-code", "--", "Cargo.lock"], tauri);
}

function verifyPe(mode: Mode) {
  if (mode === "status") verifyAuditBoundary();
  const pe = readFileSync(binaryPath(mode));
  const header = pe.length >= 0x40 ? pe.readInt32LE(0x3c) : -1;
  if (
    header < 0 ||
    header + 94 > pe.length ||
    pe.readUInt16LE(0) !== 0x5a4d ||
    pe.readUInt32LE(header) !== 0x4550 ||
    pe.readUInt16LE(header + 4) !== 0x8664 ||
    pe.readUInt16LE(header + 24) !== 0x20b ||
    pe.readUInt16LE(header + 92) !== 2
  ) {
    throw new Error("Expected an AMD64 PE32+ Windows GUI binary");
  }
  if (
    mode === "default" &&
    readdirSync(join(runnerTemp(), "stream-io-tauri"), { recursive: true, encoding: "utf8" }).some((path) =>
      /(?:^|[\\/])bundle$|\.msi[x]?$/i.test(path),
    )
  ) {
    throw new Error("Build must not produce an installer or bundle");
  }
  const hash = createHash("sha256").update(pe).digest("hex").toUpperCase();
  const prefix = {
    default: "SHA-256",
    layout: "Geometry PE SHA-256",
    media: "Fixed-media PE SHA-256",
    "private-preview": "Private normal app SHA-256",
    status: "Hosted one-way audit SHA-256",
  };
  console.log(`${prefix[mode]} ${hash}`);
  return hash;
}

function readMode(input: string | undefined): Mode {
  const mode = modes.find((candidate) => candidate === input);
  if (!mode) throw new Error("Unexpected hosted probe mode.");
  return mode;
}

async function main() {
  const [, , command, argument, ...extra] = process.argv;
  if (extra.length !== 0) throw new Error("Unexpected hosted Windows CI arguments.");
  switch (command) {
    case "require-session":
      execute(nativeHelper(), ["--session"], app);
      return;
    case "build-native-page":
      buildNativePage();
      return;
    case "verify-metadata":
      verifyMetadata();
      return;
    case "build-audit":
      buildAudit();
      return;
    case "prepare-audit":
      verifyAuditBoundary();
      prepareAuditAssets();
      return;
    case "record-default-pe": {
      const output = process.env.GITHUB_OUTPUT;
      if (!output) throw new Error("Missing GitHub output path.");
      appendFileSync(output, `sha=${verifyPe("default")}\n`);
      return;
    }
    case "smoke-default":
      process.exitCode = await runSmoke("default", process.env.EXPECTED_SHELL_SHA ?? "");
      return;
    case "verify-smoke": {
      const mode = readMode(argument);
      process.exitCode = await runSmoke(mode, verifyPe(mode));
      return;
    }
    default:
      throw new Error("Unexpected hosted Windows CI command.");
  }
}

if (import.meta.main) {
  main().catch((error: unknown) => {
    console.error(error instanceof Error ? error.message : "Hosted Windows CI failed.");
    process.exitCode = 1;
  });
}
