import assert from "node:assert/strict";
import { execFileSync, spawnSync } from "node:child_process";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";

const WORKFLOW = new URL("../workflows/conventional-titles.yml", import.meta.url);
const VALIDATOR = fileURLToPath(new URL("./conventional-titles.mjs", import.meta.url));

function fixture(t) {
  const cwd = mkdtempSync(join(tmpdir(), "stream-io-titles-"));
  t.after(() => rmSync(cwd, { recursive: true, force: true }));
  const eventPath = join(cwd, "event.json");
  const env = Object.fromEntries(
    Object.entries(process.env)
      .filter(([name]) => !name.startsWith("GIT_") && !name.startsWith("GITHUB_")),
  );
  Object.assign(env, {
    GITHUB_EVENT_NAME: "pull_request",
    GITHUB_EVENT_PATH: eventPath,
    GITHUB_REF: "refs/pull/42/merge",
  });
  for (const role of ["AUTHOR", "COMMITTER"]) {
    env["GIT_" + role + "_NAME"] = "Fixture";
    env["GIT_" + role + "_EMAIL"] = "fixture@example.invalid";
    env["GIT_" + role + "_DATE"] = "2025-01-01T00:00:00Z";
  }

  function git(args, input = "") {
    return execFileSync("git", args, { cwd, env, input, encoding: "utf8", timeout: 30_000 }).trim();
  }

  git(["init", "-q", "--object-format=sha1"]);
  const tree = git(["mktree"]);

  function commit(title, ...parents) {
    return git(["commit-tree", tree, ...parents.flatMap((parent) => ["-p", parent])], title + "\n");
  }

  const base = commit("base");

  function rawCommit(subject, parent = base) {
    const identity = "Fixture <fixture@example.invalid> 1735689600 +0000";
    const header = "tree " + tree + "\nparent " + parent +
      "\nauthor " + identity + "\ncommitter " + identity + "\n\n";
    const raw = Buffer.concat([Buffer.from(header), Buffer.from(subject), Buffer.from("\n")]);
    return git(["hash-object", "-t", "commit", "-w", "--stdin"], raw);
  }

  function check(action, head, { target = base, before, checkout, merge, numberSource = "42", count, error }) {
    const pull_request = { number: 42, base: { sha: base }, head: { sha: head } };
    const event = JSON.stringify({ action, before, pull_request });
    writeFileSync(eventPath, event.replace('"number":42', '"number":' + numberSource));
    const mergeSha = merge ?? commit("test merge", target, head);
    git(["update-ref", "--no-deref", "HEAD", checkout ?? mergeSha]);
    const result = spawnSync(process.execPath, [VALIDATOR], {
      cwd,
      env: { ...env, GITHUB_SHA: mergeSha },
      encoding: "utf8",
      timeout: 30_000,
    });
    assert.ifError(result.error);
    if (error) {
      assert.equal(result.status, 1, result.stdout);
      assert.ok(result.stderr.includes(error), result.stderr);
    } else {
      assert.equal(result.status, 0, result.stderr);
      assert.equal(result.stdout, count + " newly submitted commit subject(s) are valid.\n");
    }
  }

  return { base, check, commit, env, rawCommit };
}

test("synchronize excludes integrated history and the previous head", (t) => {
  const { base, check, commit } = fixture(t);
  const prior = commit("prior submission", base);
  const side = commit("feat: accepted", base);
  const target = commit("Merge pull request", base, side);
  const head = commit("chore: update", target, prior);
  check("synchronize", head, { before: prior, target, count: 1 });
  const bad = commit("Merge submitted work", target, prior);
  check("synchronize", bad, { before: prior, target, error: bad.slice(0, 12) });
  check("synchronize", prior, { before: prior, target, count: 0 });
});

test("open and reopen check all submitted history", (t) => {
  const { base, check, commit } = fixture(t);
  const first = commit("feat: first", base);
  const valid = commit("fix: second", first);
  const bad = commit("invalid", first);
  const merged = commit("chore: merge", valid, bad);
  for (const action of ["opened", "reopened"]) {
    check(action, valid, { count: 2 });
    check(action, merged, { error: bad.slice(0, 12) });
  }
});

test("synchronize requires an ancestral full previous-head SHA", (t) => {
  const { base, check, commit } = fixture(t);
  const head = commit("fix: rewritten", base);
  for (const before of [null, "HEAD", "0".repeat(40), commit("fix: old", base), base + "\n"]) {
    check("synchronize", head, { before, error: "fast-forward" });
  }
});

test("unverified merge or base fails closed", (t) => {
  const { base, check, commit, env } = fixture(t);
  const head = commit("fix: submitted", base);
  const other = commit("fix: unrelated", base);
  const matchError = "Checkout does not match the pull request test merge.";
  const mergeError = "Cannot identify the pull request test merge.";
  for (const merge of [head, commit("wrong head", base, other), commit("extra parent", base, head, other)]) {
    check("opened", head, { merge, error: matchError });
  }
  check("opened", head, { target: commit("unrelated"), error: "recorded base" });
  check("opened", head, { checkout: head, error: matchError });
  check("opened", head, { merge: head + "\n", checkout: head, error: mergeError });
  for (const numberSource of ["0", '"42"', "42.0", "4.2e1"]) {
    check("opened", head, { numberSource, error: mergeError });
  }
  env.GITHUB_REF = "refs/pull/43/merge";
  check("opened", head, { error: mergeError });
});

test("the workflow retains the shared title check and calls the Node validator", () => {
  const source = readFileSync(WORKFLOW, "utf8");
  assert.ok(source.includes("types: [opened, synchronize, reopened, edited, ready_for_review]"));
  assert.match(
    source,
    /  title:\n    permissions:\n      contents: read\n      pull-requests: read\n    uses: lhajoosten\/rolling-release\/\.github\/workflows\/pr-title\.yml@[0-9a-f]{40}\n/,
  );
  assert.ok(source.includes("    if: github.event.action != 'edited' && github.event.action != 'ready_for_review'"));
  assert.match(source, /      - name: Validate new commit subjects\n        run: node \.github\/scripts\/conventional-titles\.mjs\n/);
});

test("subjects retain optional scope, strict UTF-8 and JavaScript whitespace rules", (t) => {
  const { base, check, commit, rawCommit } = fixture(t);
  const head = commit("fix(core)!: example", commit("fix: example", base));
  check("opened", head, { count: 2 });
  check("opened", rawCommit("fix: \u0085"), { count: 1 });
  check("opened", rawCommit("fix: first line\nbody"), { count: 1 });
  for (const subject of [
    "fix(): example",
    "fix: example\r",
    "fix: \ufeff",
    "\ufefffix: example",
    Buffer.concat([Buffer.from("fix: bad byte "), Buffer.from([0xff])]),
  ]) {
    const bad = rawCommit(subject, head);
    check("opened", bad, { error: "Nonconventional commit subject(s): " + bad.slice(0, 12) });
  }
});

test("commit count and message size limits are enforced", (t) => {
  const { base, check, commit } = fixture(t);
  let head = base;
  for (let i = 0; i < 250; i += 1) {
    head = commit("fix: next", head);
  }
  check("opened", head, { count: 250 });
  check("opened", commit("fix: extra", head), { error: "limited to 250" });
  check("opened", commit("fix: " + "x".repeat(1_048_000), base), { count: 1 });
  const large = commit("fix: " + "x".repeat(1_048_576), base);
  check("opened", large, { error: "Cannot safely read" });
});
