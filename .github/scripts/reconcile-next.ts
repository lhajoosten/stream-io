import { createHash } from "node:crypto";

const repo = "lhajoosten/stream-io";
const bot = "rolling-release-log[bot]";
const head = "release/next";
const orphan = "0a8b8a1d43a0cf1687496b3b5792cfc1adf9149e";
const title = "chore(release): prepare v0.4.0";
const { APP_TOKEN, GITHUB_SHA } = process.env;

function check(ok: unknown, message: string): asserts ok {
  if (!ok) throw new Error(message);
}

async function api(path: string, proposal?: object) {
  const response = await fetch(`https://api.github.com/repos/${repo}/${path}`, {
    method: proposal ? "POST" : "GET",
    redirect: "error",
    signal: AbortSignal.timeout(15000),
    headers: {
      Authorization: `Bearer ${APP_TOKEN}`,
      Accept: "application/vnd.github+json",
      "Content-Type": "application/json",
    },
    body: JSON.stringify(proposal),
  });
  check(response.status === (proposal ? 201 : 200), `GitHub returned HTTP ${response.status}`);
  return response.json();
}

check(APP_TOKEN && GITHUB_SHA && /^[a-f0-9]{40}$/.test(GITHUB_SHA), "Missing dispatch credentials or SHA");

// Read only the pinned changelog as data. Preserve the final newline of the provider's head notes.
const file = await api(`contents/CHANGELOG.md?ref=${orphan}`);
check(file.type === "file" && file.encoding === "base64", "Unexpected changelog");
const changelog = Buffer.from(file.content, "base64").toString("utf8");
const prefix = "# Changelog\n\n";
const end = changelog.indexOf("\n## v0.3.0\n");
check(changelog.startsWith(prefix) && end > prefix.length, "Unexpected changelog boundaries");
const body = changelog.slice(prefix.length, end);
check(createHash("sha256").update(body).digest("hex") ===
  "5e195dc31d7949dff712fb215c34c2db56f714cd698fdef4415943135b3618d0", "Unexpected proposal notes");

const release = await api("releases/latest");
check(release.id === 480406029 && release.tag_name === "v0.4.1" &&
  release.draft === false && release.prerelease === false, "Stable release changed");
const tag = await api("git/ref/tags/v0.4.1");
check(tag.ref === "refs/tags/v0.4.1" && tag.object.type === "commit" &&
  tag.object.sha === "3ddc7bf1f9213d391164a32351e11b0540acacca", "Stable tag changed");

const query = "pulls?head=lhajoosten%3Arelease%2Fnext&sort=created&direction=desc&per_page=1";
const open = await api(`${query}&state=open`);
check(Array.isArray(open) && open.length === 0, "Open proposal exists");
const latest = await api(`${query}&state=all`);
check(Array.isArray(latest) && latest.length === 1, "Missing proposal history");
const previous = latest[0];
check(previous.number === 257 && previous.state === "closed" && previous.merged_at &&
  previous.merge_commit_sha === "1504970ca6c84def391529fec9c0413dc4fc121f" &&
  previous.user.login === bot && previous.base.ref === "main" && previous.base.repo.full_name === repo &&
  previous.head.ref === head && previous.head.repo.full_name === repo &&
  previous.head.sha === "056e6ff9f62afe30c83ac68bb4fda9374891ccb9", "Proposal history changed");

const main = await api("branches/main");
check(main.name === "main" && main.protected === true && main.commit.sha === GITHUB_SHA &&
  main.commit.parents.length === 1 && main.commit.parents[0].sha ===
  "aa442c5135c2ff5a155c36477368f049194c737b", "Unexpected main revision or protection");
const branch = await api("git/ref/heads/release/next");
check(branch.ref === "refs/heads/release/next" && branch.object.type === "commit" &&
  branch.object.sha === orphan, "Orphaned branch moved");

// Creation takes ref names. Verify the resolved pair and never retry or repair a mismatch.
const draft = await api("pulls", { head, base: "main", title, body, draft: true });
check(draft.draft === true && draft.state === "open" && draft.user.login === bot &&
  draft.head.repo.full_name === repo && draft.head.ref === head && draft.head.sha === orphan &&
  draft.base.repo.full_name === repo && draft.base.ref === "main" && draft.base.sha === GITHUB_SHA &&
  draft.title === title && draft.body === body, "Inspect the created proposal before proceeding");
