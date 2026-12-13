import { execFileSync } from "node:child_process";
import { readFileSync } from "node:fs";

function read(path: string): string {
  return readFileSync(path, "utf8").replace(/^\uFEFF/, "");
}

if (process.version !== `v${read(".nvmrc").replace(/\r?\n$/, "")}`) {
  throw new Error("Unexpected Node version");
}

const manifest = JSON.parse(read("package.json")) as { engines?: { npm?: string } };
const npmVersion = (
  process.platform === "win32"
    ? execFileSync(process.env.ComSpec ?? "cmd.exe", ["/d", "/c", "npm --version"], { encoding: "utf8" })
    : execFileSync("npm", ["--version"], { encoding: "utf8" })
).replace(/\r?\n$/, "");
if (npmVersion !== manifest.engines?.npm) {
  throw new Error("Unexpected npm version");
}
