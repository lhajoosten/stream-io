"""Run with python3 .github/scripts/test_conventional_titles.py (requires Bash and Git)."""

import json
import os
from pathlib import Path
import subprocess
import tempfile
import textwrap
import unittest


WORKFLOW = Path(__file__).resolve().parents[1] / "workflows/conventional-titles.yml"
# Exercise the validation step itself, including its Python invocation.
SOURCE = WORKFLOW.read_text()
SCRIPT = textwrap.dedent(SOURCE.split("        run: |\n", 1)[1])


class Titles(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.repo = Path(tmp.name)
        self.event = self.repo / "event.json"
        self.env = {k: v for k, v in os.environ.items() if not k.startswith(("GIT_", "GITHUB_"))}
        self.env.update(GITHUB_EVENT_NAME="pull_request", GITHUB_EVENT_PATH=str(self.event),
                        GITHUB_REF="refs/pull/42/merge")
        for role in ("AUTHOR", "COMMITTER"):
            self.env[f"GIT_{role}_NAME"] = "Fixture"
            self.env[f"GIT_{role}_EMAIL"] = "fixture@example.invalid"
            self.env[f"GIT_{role}_DATE"] = "2025-01-01T00:00:00Z"
        self.git("init", "-q")
        self.tree = self.git("mktree")
        self.base = self.commit("base")

    def git(self, *args, data=""):
        return subprocess.check_output(
            ["git", *args], cwd=self.repo, env=self.env, input=data, text=True
        ).strip()

    def commit(self, title, *parents):
        args = [arg for parent in parents for arg in ("-p", parent)]
        return self.git("commit-tree", self.tree, *args, data=title + "\n")

    def check(self, action, head, *, target=None, before=None, checkout=None, merge=None,
              count=None, error=None):
        pull = {"number": 42, "base": {"sha": self.base}, "head": {"sha": head}}
        self.event.write_text(json.dumps({"action": action, "before": before, "pull_request": pull}))
        env = self.env.copy()
        merge = merge or self.commit("test merge", target or self.base, head)
        self.git("update-ref", "--no-deref", "HEAD", checkout or merge)
        env["GITHUB_SHA"] = merge
        result = subprocess.run(
            ["bash", "-eo", "pipefail", "-c", SCRIPT], cwd=self.repo, env=env,
            capture_output=True, text=True, timeout=30
        )
        if error:
            self.assertEqual(result.returncode, 1, result.stdout)
            self.assertIn(error, result.stderr)
        else:
            self.assertEqual(result.returncode, 0, result.stderr)
            expected = f"{count} newly submitted"
            self.assertTrue(result.stdout.startswith(expected), result.stdout)

    def test_synchronize_excludes_integrated_history_and_prior_head(self):
        prior = self.commit("prior submission", self.base)
        side = self.commit("feat: accepted", self.base)
        target = self.commit("Merge pull request", self.base, side)
        head = self.commit("chore: update", target, prior)
        self.check("synchronize", head, before=prior, target=target, count=1)
        bad = self.commit("Merge submitted work", target, prior)
        self.check("synchronize", bad, before=prior, target=target, error=bad[:12])

    def test_open_and_reopen_check_all_submitted_history(self):
        first = self.commit("feat: first", self.base)
        valid = self.commit("fix: second", first)
        bad = self.commit("invalid", first)
        merged = self.commit("chore: merge", valid, bad)
        for action in ("opened", "reopened"):
            self.check(action, valid, count=2)
            self.check(action, merged, error=bad[:12])

    def test_synchronize_requires_previous_head(self):
        head = self.commit("fix: rewritten", self.base)
        for before in (None, "HEAD", "0" * 40, self.commit("fix: old", self.base)):
            self.check("synchronize", head, before=before, error="fast-forward")

    def test_unverified_merge_or_base_fails_closed(self):
        head = self.commit("fix: submitted", self.base)
        other = self.commit("fix: unrelated", self.base)
        for merge in (head, self.commit("wrong head", self.base, other),
                      self.commit("extra parent", self.base, head, other)):
            self.check("opened", head, merge=merge, error="Checkout does not match")
        self.check("opened", head, target=self.commit("unrelated"), error="recorded base")
        self.check("opened", head, checkout=head, error="Checkout does not match")
        self.env["GITHUB_REF"] = "refs/pull/43/merge"
        self.check("opened", head, error="Cannot identify the pull request test merge")

    def test_shared_title_check_and_commit_event_filter(self):
        self.assertIn("types: [opened, synchronize, reopened, edited, ready_for_review]", SOURCE)
        self.assertRegex(
            SOURCE,
            r"  title:\n    permissions:\n      contents: read\n      pull-requests: read\n"
            r"    uses: lhajoosten/rolling-release/\.github/workflows/pr-title\.yml@[0-9a-f]{40}\n",
        )
        self.assertIn("    if: github.event.action != 'edited' && github.event.action != 'ready_for_review'", SOURCE)

    def test_commit_scope_stays_optional(self):
        head = self.commit("fix(core)!: example", self.commit("fix: example", self.base))
        self.check("opened", head, count=2)
        bad = self.commit("fix(): example", head)
        self.check("opened", bad, error=bad[:12])

    def test_submission_limits(self):
        head = self.base
        for _ in range(250):
            head = self.commit("fix: next", head)
        self.check("opened", head, count=250)
        self.check("opened", self.commit("fix: extra", head), error="limited to 250")
        large = self.commit("fix: " + "x" * 1_048_576, self.base)
        self.check("opened", large, error="Cannot safely read")


if __name__ == "__main__":
    unittest.main()
