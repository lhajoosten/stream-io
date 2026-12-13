import { execFileSync } from "node:child_process";
import { appendFileSync, lstatSync, readFileSync } from "node:fs";

function read(path: string): string {
  return readFileSync(path, "utf8").replace(/^\uFEFF/, "");
}

const manifest = JSON.parse(read("package.json")) as {
  engines?: { node?: string; npm?: string; pnpm?: string };
  packageManager?: string;
};
const exactVersion = /^\d+\.\d+\.\d+$/;
const nodeVersion = read(".nvmrc").replace(/\r?\n$/, "");
if (!exactVersion.test(nodeVersion) || process.version !== `v${nodeVersion}` || manifest.engines?.node !== nodeVersion) {
  throw new Error("Unexpected Node version");
}

const manager = manifest.packageManager?.startsWith("pnpm@") ? "pnpm" : "npm";
const version = manifest.engines?.[manager];
if (
  typeof version !== "string" ||
  !exactVersion.test(version) ||
  version.trim() !== version ||
  (manifest.packageManager !== undefined && manifest.packageManager !== `${manager}@${version}`)
) {
  throw new Error("Expected a pinned frontend package manager");
}

const mode = process.argv[2];
if (mode === "--select") {
  const lock = manager === "pnpm" ? "pnpm-lock.yaml" : "package-lock.json";
  const files = ["package.json", ".nvmrc", lock];
  const { GITHUB_OUTPUT } = process.env;
  if (!GITHUB_OUTPUT || !files.every((file) => lstatSync(file).isFile())) {
    throw new Error("Expected GitHub Actions output and regular frontend input files");
  }
  execFileSync("git", ["ls-files", "--error-unmatch", "--", ...files]);
  execFileSync("git", ["diff", "--exit-code", "HEAD", "--", ...files]);
  appendFileSync(GITHUB_OUTPUT, `manager=${manager}\nversion=${version}\n`);
} else {
  if (mode !== undefined && mode !== "--install" && mode !== "--install-native") {
    throw new Error("Expected --select, --install or --install-native");
  }
  const env = { ...process.env, PNPM_CONFIG_PM_ON_FAIL: "error" };
  const program = process.platform === "win32" ? (process.env.ComSpec ?? "cmd.exe") : manager;
  function args(command: string[]): string[] {
    // All tokens come from the fixed commands below.
    return process.platform === "win32" ? ["/d", "/c", [manager, ...command].join(" ")] : command;
  }
  const installed = execFileSync(program, args(["--version"]), { encoding: "utf8", env }).trim();
  if (installed !== version) {
    throw new Error(`Unexpected ${manager} version`);
  }
  if (mode) {
    const install = manager === "pnpm"
      ? ["install", "--frozen-lockfile", "--ignore-scripts"]
      : ["ci", "--ignore-scripts", "--no-audit", "--no-fund"];
    execFileSync(program, args(install), { env, stdio: "inherit" });
    if (mode === "--install-native") {
      execFileSync(program, args(["run", "build:native"]), { env, stdio: "inherit" });
    }
  }
}
