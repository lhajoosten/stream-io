import { spawnSync } from "node:child_process";
import { statSync } from "node:fs";
import { isAbsolute, join } from "node:path";

function verifyCheckout(workspace: string, directory: string, pin: string) {
  const expected = process.env[pin];
  if (expected?.length !== 40 || !/^[0-9a-f]{40}$/.test(expected)) {
    throw new Error(`${pin} must be a full lowercase Git commit SHA.`);
  }

  const revision = spawnSync("git", ["-C", join(workspace, directory), "rev-parse", "HEAD"], {
    encoding: "utf8",
  });
  if (revision.error) throw revision.error;
  if (revision.status !== 0 || revision.stdout.trim() !== expected) {
    throw new Error(`Wrong ${directory} checkout.`);
  }
}

const workspace = process.env.GITHUB_WORKSPACE;
if (!workspace || !isAbsolute(workspace)) {
  throw new Error("GITHUB_WORKSPACE must be an absolute path.");
}
verifyCheckout(workspace, "source", "SOURCE_SHA");
verifyCheckout(workspace, "tools-revision", "TOOLS_SHA");

const programFiles = process.env["ProgramFiles(x86)"];
// installer.iss checks the actual compiler version during each build.
if (!programFiles || !isAbsolute(programFiles) ||
    !statSync(join(programFiles, "Inno Setup 6", "ISCC.exe"), { throwIfNoEntry: false })?.isFile()) {
  throw new Error("Expected hosted Inno Setup 6.");
}
