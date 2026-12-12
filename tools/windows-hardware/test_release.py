"""Offline publication rehearsal on a disposable Git history with an in-memory GitHub API."""

from contextlib import chdir
from importlib import import_module
from io import BytesIO
import json
import os
from pathlib import Path
import sys
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
release = import_module("windows-hardware.release")
from packages import CHECKSUMS, HOST, LAPTOP as LAPTOP_APP, LEGACY_HOST, LEGACY_LAPTOP, REPOSITORY, TARGET
from packages import checksums, digest, git

TAG = "v1.2.3"
DESKTOP = "Stream-IO-Desktop.exe"
LAPTOP = "Stream-IO-Laptop.exe"


class FakeGitHub:
    def __init__(self, sha):
        self.release = dict(id=19, tag_name=TAG, name=TAG, draft=False, prerelease=False,
                            target_commitish=sha, immutable=False, author={"login": release.AUTHORS[0]})
        self.ref = dict(ref=f"refs/tags/{TAG}", object=dict(type="commit", sha=sha))
        self.assets = [{"name": "unrelated.md"}]
        self.posts = []
        self.reads = []

    def __call__(self, path, body=None):
        if body is not None:
            prefix = "releases/19/assets?name="
            if not path.startswith(prefix):
                raise AssertionError("Unexpected write endpoint")
            name = path.removeprefix(prefix)
            self.posts.append(name)
            item = dict(name=name, state="uploaded", size=len(body), digest="sha256:" + digest(body))
            self.assets.append(item)
            return item
        self.reads.append(path)
        return {
            f"releases/tags/{TAG}": self.release,
            f"git/ref/tags/{TAG}": self.ref,
            "releases/19/assets?per_page=100&page=1": self.assets,
        }[path]


class Rehearsal(unittest.TestCase):
    def commit(self):
        git(".", "add", ".")
        git(".", "commit", "-q", "-m", "synthetic")
        return git(".", "rev-parse", "HEAD").decode().strip()

    def setUp(self):
        root = Path(self.enterContext(TemporaryDirectory()))
        checkout = root / "repo"
        checkout.mkdir()
        self.enterContext(chdir(checkout))
        git(".", "init", "-q", "-b", "main")
        for key, value in (("user.name", "Test"), ("user.email", "test@example.invalid"),
                           ("commit.gpgsign", "false"), ("core.autocrlf", "false")):
            git(".", "config", key, value)
        builder = Path("tools/windows-hardware/build.py")
        builder.parent.mkdir(parents=True)
        builder.write_bytes(b"fixture")
        for manifest in (Path(LEGACY_LAPTOP) / "src-tauri/Cargo.toml", Path(LEGACY_HOST) / "Cargo.toml"):
            manifest.parent.mkdir(parents=True)
            manifest.write_bytes(b"fixture")
        self.base = self.commit()
        self.review = Path(release.REVIEW)
        self.review.parent.mkdir()
        self.record = dict(repository=REPOSITORY, branch="main", source=self.base, version="1.2.3")
        self.review.write_text(json.dumps(self.record))
        self.sha = self.commit()
        Path("ordinary").write_bytes(b"later merge")
        Path(LAPTOP_APP).parent.mkdir()
        git(".", "mv", LEGACY_LAPTOP, LAPTOP_APP)
        self.laptop_move = self.commit()
        Path(HOST).parent.mkdir()
        git(".", "mv", LEGACY_HOST, HOST)
        self.main = self.commit()
        self.api = FakeGitHub(self.sha)
        self.downloads = root / "downloads"
        self.downloads.mkdir()
        self.outputs = root / "output"
        self.event_file = root / "event.json"
        self.env = dict(GITHUB_REPOSITORY=REPOSITORY, GITHUB_REF="refs/heads/main",
                        GITHUB_REF_PROTECTED="true", GITHUB_SHA=self.main, GITHUB_EVENT_NAME="workflow_run",
                        GITHUB_EVENT_PATH=str(self.event_file), GITHUB_OUTPUT=str(self.outputs))
        self.repo = dict(full_name=REPOSITORY, default_branch="main")
        self.run = dict(conclusion="success", event="push", head_branch="main", head_sha=self.sha,
                        head_repository=self.repo, path=".github/workflows/rolling-release.yaml")
        self.event = dict(repository=self.repo, action="completed", workflow_run=self.run)
        self.assets = self.stage(TAG, self.sha)

    def stage(self, tag, sha):
        files = {DESKTOP: b"MZhost", LAPTOP: b"MZlaptop"}
        lines = [f"Source {sha}", f"Tag {tag}", f"Target {TARGET}", "Unsigned hardware preview", "SHA-256"]
        for role, names in release.PAYLOAD.items():
            lines.extend(f"{digest(name.encode())}  {role}/{name}" for name in sorted(names))
        files = {**files, release.INVENTORY: ("\n".join(lines) + "\n").encode(), CHECKSUMS: checksums(files)}
        for name, data in files.items():
            (self.downloads / name).write_bytes(data)
        return files

    def cli(self, operation, **extra):
        self.event_file.write_text(json.dumps(self.event))
        args = ["release.py", operation]
        if operation != "check":
            args.append(str(self.downloads))
        with patch.object(sys, "argv", args), patch.dict(os.environ, self.env | extra), \
                patch.object(release.transport, "github", self.api):
            release.main()

    def publish(self):
        self.cli("publish", RELEASE_ID="19", MANIFEST=digest(checksums(self.assets)))

    def test_select_inspect_and_attach_four_exact_assets(self):
        self.cli("check")
        self.assertEqual(self.outputs.read_text(),
                         f"tag={TAG}\nsource={self.sha}\nhost={LEGACY_HOST}\nlaptop={LEGACY_LAPTOP}\nrelease_id=19\n")
        self.cli("inspect", TAG=TAG, SOURCE_SHA=self.sha)
        self.assertIn(f"manifest={digest(checksums(self.assets))}\n", self.outputs.read_text())
        self.assertEqual(self.api.posts, [])
        self.publish()
        self.assertEqual(self.api.posts, list(self.assets))
        self.assertEqual(self.api.assets[0], {"name": "unrelated.md"})
        self.publish()
        self.assertEqual(self.api.posts, list(self.assets))

    def test_only_exact_installer_names_are_accepted(self):
        for expected, incorrect in (
            (DESKTOP, "Stream-IO-Host.exe"),
            (DESKTOP, f"Stream-IO-Installer-Host-{TAG}-windows-x64.exe"),
            (LAPTOP, f"Stream-IO-Installer-Laptop-{TAG}-windows-x64.exe"),
            (LAPTOP, "Stream-IO-Laptop (1).exe"),
        ):
            with self.subTest(name=incorrect):
                renamed = (self.downloads / expected).rename(self.downloads / incorrect)
                with self.assertRaisesRegex(ValueError, "Unexpected hardware downloads"):
                    self.cli("inspect", TAG=TAG, SOURCE_SHA=self.sha)
                renamed.rename(self.downloads / expected)

    def test_swapped_installers_fail_even_if_transfer_checksums_are_rewritten(self):
        swapped = {DESKTOP: self.assets[LAPTOP], LAPTOP: self.assets[DESKTOP]}
        for name, data in swapped.items():
            (self.downloads / name).write_bytes(data)
        with self.assertRaisesRegex(ValueError, "Installer checksum mismatch"):
            self.cli("inspect", TAG=TAG, SOURCE_SHA=self.sha)
        (self.downloads / CHECKSUMS).write_bytes(checksums(swapped))
        with self.assertRaisesRegex(ValueError, "differs from build"):
            self.publish()
        self.assertEqual(self.api.reads, [])
        self.assertEqual(self.api.posts, [])

    def test_inventory_must_match_selected_release_even_with_valid_handoff_hashes(self):
        preview = f"hardware-preview-{self.sha[:12]}"
        for tag, sha in (("v1.2.4", self.sha), (TAG, self.main), (preview, self.sha),
                         ("v0.4.0-rc.9", self.sha)):
            with self.subTest(tag=tag, sha=sha):
                self.assets = self.stage(tag, sha)
                with self.assertRaisesRegex(ValueError, "Unexpected inventory or source"):
                    self.publish()
        self.assertEqual(self.api.reads, [])
        self.assertEqual(self.api.posts, [])

    def test_ordinary_push_skips_without_querying_or_uploading(self):
        self.run["head_sha"] = self.main
        self.cli("check")
        self.assertFalse(self.outputs.exists())
        with self.assertRaises(ValueError):
            self.publish()
        self.assertEqual(self.api.reads, [])
        self.assertEqual(self.api.posts, [])

    def test_rehearsal_selects_only_exact_same_repo_pr_head_and_cannot_publish(self):
        self.env.update(GITHUB_EVENT_NAME="pull_request", GITHUB_REF="refs/pull/42/merge",
                        GITHUB_REF_PROTECTED="false")
        head = dict(repo=self.repo, ref="o001/windows-hardware", sha=self.main)
        pr = dict(head=head, base={"ref": "o001/game-audio"})
        self.event = dict(repository=self.repo, pull_request=pr)
        tag = f"hardware-preview-{self.main[:12]}"
        for base in ("main", "o001/game-audio"):
            with patch.dict(pr["base"], ref=base):
                self.cli("check")
            self.assertEqual(self.outputs.read_text(),
                             f"tag={tag}\nsource={self.main}\nhost={HOST}\nlaptop={LAPTOP_APP}\nrelease_id=\n")
            self.outputs.unlink()
        preview = self.downloads.parent / "preview"
        preview.mkdir()
        self.downloads = preview
        self.stage(tag, self.main)
        self.cli("inspect", TAG=tag, SOURCE_SHA=self.main)
        with self.assertRaises(ValueError):
            self.publish()
        head["ref"] = "o001/panel120"
        with self.assertRaises(ValueError):
            self.cli("check")
        pr["base"]["ref"] = "main"
        self.outputs.unlink()
        self.cli("check")
        tag = "v0.4.0-rc.9"
        self.assertEqual(self.outputs.read_text(),
                         f"tag={tag}\nsource={self.main}\nhost={HOST}\nlaptop={LAPTOP_APP}\nrelease_id=\n")
        self.downloads = preview.parent / "candidate"
        self.downloads.mkdir()
        self.assets = self.stage(tag, self.main)
        self.cli("inspect", TAG=tag, SOURCE_SHA=self.main)
        self.assertIn(f"manifest={digest(checksums(self.assets))}\n", self.outputs.read_text())
        with self.assertRaises(ValueError):
            self.publish()
        for change in (dict(repo={"full_name": "fork/repo"}), dict(ref="o001/windows-hardware2"),
                       dict(ref="o001/pairing-connection"), dict(ref="o001/motion-flow"),
                       dict(ref="o001/motion-drain"), dict(ref="o001/d3d11-player"),
                       dict(ref="o001/present-pacing"), dict(ref="o001/presentation-evidence"),
                       dict(ref="o001/desktop-home"), dict(ref="o001/panel1202"),
                       dict(ref="o001/Panel120"), dict(ref="o001/idle-desktop"),
                       dict(ref="o001/code-pairing"), dict(sha=self.sha), dict(sha="main")):
            with patch.dict(head, change), self.assertRaises(ValueError):
                self.cli("check")
        self.assertEqual(self.api.reads, [])
        self.assertEqual(self.api.posts, [])

    def test_refactor_rehearsal_requires_same_repo_exact_head_and_main_base(self):
        self.env.update(GITHUB_EVENT_NAME="pull_request", GITHUB_REF="refs/pull/42/merge",
                        GITHUB_REF_PROTECTED="false")
        for branch, sha, host in (("refactor/move-laptop-app", self.laptop_move, LEGACY_HOST),
                                  ("refactor/session-layout", self.main, HOST),
                                  ("refactor/retire-offline-demo", self.main, HOST)):
            with self.subTest(branch=branch):
                git(".", "checkout", "--quiet", "--detach", sha)
                head = dict(repo=self.repo, ref=branch, sha=sha)
                pr = dict(head=head, base={"ref": "main"})
                self.event = dict(repository=self.repo, pull_request=pr)
                self.cli("check")
                tag = f"hardware-preview-{sha[:12]}"
                self.assertEqual(self.outputs.read_text(),
                                 f"tag={tag}\nsource={sha}\nhost={host}\nlaptop={LAPTOP_APP}\nrelease_id=\n")
                self.outputs.unlink()
                for change in (dict(repo={"full_name": "fork/repo"}), dict(ref=f"{branch}2"),
                               dict(ref=branch.upper()), dict(sha=self.sha)):
                    with patch.dict(head, change), self.assertRaises(ValueError):
                        self.cli("check")
                with patch.dict(pr["base"], ref="o001/game-audio"), self.assertRaises(ValueError):
                    self.cli("check")
                with self.assertRaises(ValueError):
                    self.publish()
        self.assertEqual(self.api.reads, [])
        self.assertEqual(self.api.posts, [])

    def test_candidate_inspection_requires_exact_tag_and_source(self):
        tag = "v0.4.0-rc.9"
        self.downloads = self.downloads.parent / "candidate"
        self.downloads.mkdir()
        original = self.stage(tag, self.main)[release.INVENTORY]
        for invalid in ("v0.4.0-rc", "v0.4.0-rc.8", "v0.4.0-rc.90", "v0.4.0-RC.9"):
            with self.subTest(tag=invalid), self.assertRaisesRegex(ValueError, "Expected vX.Y.Z"):
                self.cli("inspect", TAG=invalid, SOURCE_SHA=self.main)
        for old, new in ((self.main, self.sha), (tag, TAG), (tag, "v0.4.0-rc.8")):
            (self.downloads / release.INVENTORY).write_bytes(original.replace(old.encode(), new.encode()))
            with self.assertRaisesRegex(ValueError, "inventory or source"):
                self.cli("inspect", TAG=tag, SOURCE_SHA=self.main)
        self.assertFalse(self.outputs.exists())

    def test_desktop_candidate_rejected_by_rolling_release_and_dispatch(self):
        self.review.write_text(json.dumps(self.record | dict(source=self.main, version="0.4.0-rc.9")))
        sha = self.commit()
        self.run["head_sha"] = self.env["GITHUB_SHA"] = sha
        for kind in ("workflow_run", "workflow_dispatch"):
            self.env["GITHUB_EVENT_NAME"] = kind
            if kind == "workflow_dispatch":
                inputs = dict(revision=sha, tag="v0.4.0-rc.9", publish="true")
                self.event = dict(repository=self.repo, inputs=inputs)
            for operation in ("check", "publish"):
                with self.subTest(kind=kind, operation=operation), \
                        self.assertRaisesRegex(ValueError, "Expected vX.Y.Z"):
                    self.cli(operation)
        self.assertEqual(self.api.reads, [])
        self.assertEqual(self.api.posts, [])

    def test_only_successful_rolling_release_push_on_protected_default_main(self):
        for change in (dict(GITHUB_REF="refs/heads/Main"), dict(GITHUB_REF_PROTECTED="false"),
                       dict(GITHUB_REPOSITORY="fork/repo"), dict(GITHUB_EVENT_NAME="push"),
                       dict(GITHUB_SHA=self.sha)):
            with patch.dict(self.env, change), self.assertRaises(ValueError):
                self.publish()
        for change in (dict(event="pull_request"), dict(event="workflow_dispatch"), dict(head_branch="dev"),
                       dict(conclusion="failure"), dict(path=".github/workflows/other.yaml"),
                       dict(head_repository={"full_name": "fork/repo"}), dict(head_sha="--all")):
            with patch.dict(self.run, change), self.assertRaises(ValueError):
                self.publish()
        with patch.dict(self.repo, default_branch="dev"), self.assertRaises(ValueError):
            self.publish()
        self.assertEqual(self.api.reads, [])
        self.assertEqual(self.api.posts, [])

    def test_retry_requires_exact_revision_tag_and_explicit_confirmation(self):
        self.env["GITHUB_EVENT_NAME"] = "workflow_dispatch"
        inputs = dict(revision=self.sha, tag=TAG, publish="false")
        self.event = dict(repository=self.repo, inputs=inputs)
        self.cli("check")
        with self.assertRaises(ValueError):
            self.publish()
        inputs["publish"] = "true"
        for change in (dict(revision="main"), dict(revision=self.main), dict(tag="v1.02.3"),
                       dict(tag="v1.2.3\nkey=value"), dict(tag="v1.2.4"), dict(tag="v1.2.3/../ref")):
            with patch.dict(inputs, change), self.assertRaises(ValueError):
                self.publish()
        self.assertEqual(self.api.posts, [])
        self.api.release["author"]["login"] = "github-actions[bot]"
        self.publish()
        self.assertEqual(self.api.posts, list(self.assets))

    def test_wrong_parent_and_side_branch_are_not_release_landings(self):
        self.review.write_text(json.dumps(self.record | dict(source=self.sha)))
        self.run["head_sha"] = self.env["GITHUB_SHA"] = self.commit()
        with self.assertRaises(ValueError):
            self.cli("check")
        git(".", "checkout", "-q", "-b", "side", self.main)
        self.review.write_text(json.dumps(self.record | dict(source=self.main)))
        self.run["head_sha"] = self.commit()
        git(".", "checkout", "-q", "main")
        git(".", "merge", "-q", "--no-ff", "-s", "ours", "-m", "synthetic side", "side")
        self.env["GITHUB_SHA"] = git(".", "rev-parse", "HEAD").decode().strip()
        with self.assertRaises(ValueError):
            self.cli("check")
        self.assertEqual(self.api.reads, [])

    def test_release_identity_changes_and_immutable_or_unpublished_release_fail_closed(self):
        for change in (dict(id=20), dict(tag_name="v1.2.4"), dict(name="different"),
                       dict(author={"login": "unexpected"}), dict(target_commitish="main"),
                       dict(immutable=True), dict(draft=True), dict(prerelease=True)):
            with patch.dict(self.api.release, change), self.assertRaises(ValueError):
                self.publish()
        for change in (dict(type="tag"), dict(sha=self.main)):
            with patch.dict(self.api.ref["object"], change), self.assertRaises(ValueError):
                self.publish()
        self.assertEqual(self.api.posts, [])

    def test_partial_upload_can_resume_from_the_same_bytes_after_tag_recheck(self):
        original = self.api

        def moved(path, body=None):
            result = original(path, body)
            if body is not None:
                original.ref["object"]["sha"] = self.main
            return result

        self.api = moved
        with self.assertRaises(ValueError):
            self.publish()
        self.api = original
        self.assertEqual(self.api.posts, list(self.assets)[:1])
        self.api.ref["object"]["sha"] = self.sha
        self.publish()
        self.assertEqual(self.api.posts, list(self.assets))

    def test_conflicting_last_asset_blocks_first_post(self):
        data = self.assets[CHECKSUMS]
        item = dict(name=CHECKSUMS, state="uploaded", size=len(data), digest="sha256:" + digest(data))
        for change in (dict(digest=None), dict(digest="sha256:" + "0" * 64), dict(state="starter"),
                       dict(name=CHECKSUMS.lower()), dict(size=1)):
            self.api.assets = [item | change]
            with self.assertRaises(ValueError):
                self.publish()
        self.api.assets = [item, item]
        with self.assertRaises(ValueError):
            self.publish()
        self.assertEqual(self.api.posts, [])

    def test_desktop_helpers_required_only_in_the_correct_roles(self):
        inventory = self.assets[release.INVENTORY]
        self.assertLess(len(inventory), 16384)
        for helper in (f"{prefix}-{profile}.exe".encode()
                       for prefix in ("host/video-share", "laptop/video-decode")
                       for profile in ("1440", "1440-120", "1600-120", "1800-120")):
            row, = [line for line in inventory.splitlines(keepends=True) if helper in line]
            other = helper.replace(b"share", b"decode") if b"share" in helper else helper.replace(b"decode", b"share")
            for replacement in (b"", row + row, row.replace(helper, other)):
                changed = inventory.replace(row, replacement)
                self.assets[release.INVENTORY] = changed
                (self.downloads / release.INVENTORY).write_bytes(changed)
                with self.subTest(helper=helper), self.assertRaisesRegex(ValueError, "inventory|installed"):
                    self.publish()
        self.assertEqual(self.api.reads, [])
        self.assertEqual(self.api.posts, [])

    def test_transfer_tampering_and_unexpected_inventory_fail_before_api_use(self):
        host = next(iter(self.assets))
        inventory = self.assets[release.INVENTORY]
        for old, new in ((self.sha, self.main), (TAG, "v2.0.0"), ("stream-io-first-run.exe", "extra.exe"),
                         ("Stream-IO Uninstaller.exe", "unins000.exe"),
                         ("host/dxgi-routing.exe", "host/dxgi-capture-probe.exe"),
                         ("host/stream-io-input-fixture.exe", "host/unexpected.exe"),
                         ("laptop/stream-io-input-fixture.exe", "laptop/unexpected.exe"),
                         ("Unsigned", "Signed"), ("host/", "other/")):
            (self.downloads / release.INVENTORY).write_bytes(inventory.replace(old.encode(), new.encode()))
            with self.assertRaises(ValueError):
                self.cli("inspect", TAG=TAG, SOURCE_SHA=self.sha)
        (self.downloads / release.INVENTORY).write_bytes(inventory.replace(b"  host/", b"  laptop/", 1))
        with self.assertRaises(ValueError):
            self.publish()
        (self.downloads / release.INVENTORY).write_bytes(inventory)
        (self.downloads / host).write_bytes(b"MZchanged")
        with self.assertRaises(ValueError):
            self.publish()
        (self.downloads / CHECKSUMS).write_bytes(checksums({
            name: (self.downloads / name).read_bytes() for name in self.assets if name.endswith(".exe")
        }))
        with self.assertRaisesRegex(ValueError, "differs from build"):
            self.publish()
        self.stage(TAG, self.sha)
        (self.downloads / "debug.pdb").write_bytes(b"extra")
        with self.assertRaises(ValueError):
            self.publish()
        self.assertEqual(self.api.reads, [])
        self.assertEqual(self.api.posts, [])

    def test_upload_mime_types_and_fixed_github_endpoint(self):
        for ext, mime in (("exe", "application/octet-stream"), ("txt", "text/plain"),
                          ("zip", "application/zip")):
            path = "releases/19/assets?name=test." + ext
            with patch.object(release.transport, "build_opener") as opener, \
                    patch.dict(os.environ, GH_TOKEN="synthetic"):
                opener.return_value.open.return_value = BytesIO(b"{}")
                release.transport.github(path, b"synthetic")
                request = opener.return_value.open.call_args.args[0]
                self.assertEqual(request.get_method(), "POST")
                self.assertEqual(request.get_header("Content-type"), mime)
                self.assertEqual(request.full_url, f"https://uploads.github.com/repos/{REPOSITORY}/{path}")


if __name__ == "__main__":
    unittest.main()
