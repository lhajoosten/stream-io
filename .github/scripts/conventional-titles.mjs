import { execFileSync, spawnSync } from "node:child_process";
import { readFileSync } from "node:fs";

const TITLE = /^(?:feat|fix|perf|revert|docs|build|chore|ci|refactor|style|test)(?:\([^()\r\n]+\))?!?: ([^\r\n]+)/;
const SHA = /^[0-9a-f]{40}$/;
const MAX_COMMITS = 250;
const MAX_COMMIT_BYTES = 1_048_576;
const GIT_DEADLINE = { timeout: 30_000, killSignal: "SIGKILL" };
// Keep a leading BOM in the subject so it is checked against the title grammar.
const utf8 = new TextDecoder("utf-8", { fatal: true, ignoreBOM: true });

function validTitle(title) {
  const match = TITLE.exec(title);
  return match !== null && match[0] === title && match[1].trim().length > 0;
}

function validSha(sha) {
  return typeof sha === "string" && sha.length === 40 && SHA.test(sha);
}

function git(...args) {
  return execFileSync("git", args, {
    ...GIT_DEADLINE,
    maxBuffer: 4 * MAX_COMMIT_BYTES,
    stdio: ["ignore", "pipe", "pipe"],
  });
}

function isAncestor(old, next) {
  const result = spawnSync("git", ["merge-base", "--is-ancestor", old, next], {
    ...GIT_DEADLINE,
    stdio: "ignore",
  });
  if (result.error) {
    throw result.error;
  }
  return result.status === 0;
}

function fail(message) {
  console.error(message);
  process.exitCode = 1;
}

function checkCommitTitles() {
  const event = JSON.parse(utf8.decode(readFileSync(process.env.GITHUB_EVENT_PATH)), (key, value, context) => {
    // A pull request number must be a JSON integer literal.
    if (key === "number" && typeof value === "number" && !/^[1-9][0-9]*$/.test(context.source)) {
      return null;
    }
    return value;
  });
  const { action, before, pull_request: pull } = event;
  const base = pull?.base?.sha;
  const head = pull?.head?.sha;
  if (!["opened", "reopened", "synchronize"].includes(action) || !validSha(base) || !validSha(head)) {
    return fail("Cannot identify the exact pull request commit range.");
  }

  // The event's base SHA can lag the target used by GitHub's test merge.
  // Verify the exact merge, submitted head and ancestry of the recorded base.
  const { number } = pull;
  const { GITHUB_EVENT_NAME: eventName, GITHUB_REF: ref, GITHUB_SHA: merge } = process.env;
  if (
    eventName !== "pull_request" ||
    !Number.isSafeInteger(number) || number < 1 ||
    ref !== "refs/pull/" + number + "/merge" ||
    !validSha(merge)
  ) {
    return fail("Cannot identify the pull request test merge.");
  }
  const checkout = git("rev-list", "--parents", "-1", "HEAD").toString().trim().split(/\s+/);
  if (checkout.length !== 3 || checkout[0] !== merge || checkout[2] !== head) {
    return fail("Checkout does not match the pull request test merge.");
  }
  const target = checkout[1];
  if (!isAncestor(base, target)) {
    return fail("Cannot verify the test merge target against the recorded base.");
  }

  // Exclude the verified target and, on fast-forward updates, the previous head.
  // Submitted merges still need valid subjects.
  const exclude = [target];
  if (action === "synchronize") {
    if (!validSha(before) || !isAncestor(before, head)) {
      return fail("Cannot verify the previous pull request head. Use a fast-forward update.");
    }
    exclude.push(before);
  }

  const list = git("rev-list", "--max-count=" + (MAX_COMMITS + 1), head, "--not", ...exclude)
    .toString().trimEnd();
  const commits = list ? list.split("\n") : [];
  if (commits.length > MAX_COMMITS) {
    return fail("Commit title check is limited to 250 commits; split the pull request.");
  }

  const invalid = [];
  for (const sha of commits) {
    if (!validSha(sha)) {
      return fail("Cannot safely read a commit message in the submitted range.");
    }
    const bytes = Number(git("cat-file", "-s", sha).toString().trim());
    if (!Number.isSafeInteger(bytes) || bytes <= 0 || bytes > MAX_COMMIT_BYTES) {
      return fail("Cannot safely read a commit message in the submitted range.");
    }

    const message = git("show", "-s", "--format=%B", sha);
    const newline = message.indexOf(0x0a);
    const subject = newline === -1 ? message : message.subarray(0, newline);
    let title;
    try {
      title = utf8.decode(subject);
    } catch (error) {
      if (!(error instanceof TypeError)) {
        throw error;
      }
      invalid.push(sha.slice(0, 12));
      continue;
    }
    if (!validTitle(title)) {
      invalid.push(sha.slice(0, 12));
    }
  }
  if (invalid.length > 0) {
    return fail("Nonconventional commit subject(s): " + invalid.join(", "));
  }
  console.log(commits.length + " newly submitted commit subject(s) are valid.");
}

checkCommitTitles();
