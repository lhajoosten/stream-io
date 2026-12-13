import { spawnSync } from "node:child_process";
import { appendFileSync, closeSync, mkdirSync, openSync } from "node:fs";
import { constants } from "node:os";

function run(command: string, args: string[], stdout: "inherit" | "ignore" | number): number {
  const result = spawnSync(command, args, { stdio: ["inherit", stdout, "inherit"] });
  if (result.error) {
    console.error(result.error.message);
    return result.error.code === "ENOENT" ? 127 : 126;
  }
  return result.status ?? (result.signal ? 128 + constants.signals[result.signal] : 1);
}

function inventory(summary: string): number {
  const versionStatus = run("bin/upkeep", ["--version"], "inherit");
  if (versionStatus !== 0) return versionStatus;

  mkdirSync("reports");
  for (const [command, ...options] of [
    ["scan", "--format", "json"],
    ["inventory"],
    ["workflow-pins"],
  ]) {
    const report = `reports/${command}.json`;
    const output = openSync(report, "w");
    let status: number;
    try {
      status = run("bin/upkeep", [command, "--path", "consumer", ...options], output);
    } finally {
      closeSync(output);
    }

    if (status !== 0 && status !== 4) return status;
    if (status === 4) {
      console.log(`::warning::Incomplete ${command} coverage. Review the report.`);
    }
    const jsonStatus = run("jq", ["-e", 'type == "object"', report], "ignore");
    if (jsonStatus !== 0) return jsonStatus;
    appendFileSync(summary, `- ${command} coverage: ${status === 4 ? "partial" : "complete"}\n`);
  }
  return 0;
}

const summary = process.env.GITHUB_STEP_SUMMARY;
if (!summary) throw new Error("GITHUB_STEP_SUMMARY is required.");
process.exitCode = inventory(summary);
