import { appendFileSync } from "node:fs";

const sha = process.env.GITHUB_SHA;
const output = process.env.GITHUB_ENV;
if (!sha || !/^[0-9a-f]{40}$/.test(sha) || !output) {
  throw new Error("Expected a full lowercase GitHub SHA and environment file");
}
appendFileSync(output, `TAG=hardware-preview-${sha.slice(0, 12)}\n`);
