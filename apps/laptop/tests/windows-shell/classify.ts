import { spawnSync } from "node:child_process";
import { appendFileSync } from "node:fs";

const sha = /^[0-9a-f]{40}$/;
const prosePath = "apps/laptop/README.md";

function git(arguments_: string[]) {
  const result = spawnSync("git", arguments_, { encoding: "buffer" });
  if (result.status !== 0 || result.error || result.stderr.length !== 0) return null;
  return result.stdout;
}

function reviewedProseOnly(base: string, head: string) {
  if (!sha.test(base) || !sha.test(head)) return false;
  const mergeBaseOutput = git(["merge-base", "--all", base, head]);
  if (!mergeBaseOutput) return false;
  // Accept exactly one full SHA, with only Git's terminating newline.
  const bases = mergeBaseOutput.toString("latin1").split("\n");
  if (bases.length !== 2 || bases[1] !== "" || !sha.test(bases[0])) return false;
  const diff = git(["diff", "--raw", "--no-renames", "-z", bases[0], head, "--"]);
  if (!diff) return false;

  // Latin-1 maps each byte to a distinct code point, so arbitrary path bytes
  // cannot be decoded into an accidentally allowed filename.
  const records = diff.toString("latin1").split("\0");
  if (records.pop() !== "" || records.length === 0 || records.length % 2 !== 0) return false;
  for (let index = 0; index < records.length; index += 2) {
    if (!/^:100644 100644 [0-9a-f]+ [0-9a-f]+ M$/.test(records[index]) || records[index + 1] !== prosePath) {
      return false;
    }
  }
  return true;
}

const skip = reviewedProseOnly(process.env.BASE_SHA ?? "", process.env.HEAD_SHA ?? "");
console.log(skip ? "CI decision: reviewed prose only" : "CI decision: run full suite");
const output = process.env.GITHUB_OUTPUT;
if (!output) throw new Error("Missing GitHub output path.");
appendFileSync(output, `run_heavy=${!skip}\n`);
