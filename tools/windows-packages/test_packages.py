"""Offline Windows package rehearsals with synthetic headers and an in-memory GitHub API."""

from contextlib import chdir
from dataclasses import replace
from io import BytesIO
import json
import os
from pathlib import Path
import struct
import sys
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import patch
from zipfile import ZipFile

import build
from packages import (
    CHECKSUMS, HOST, LAPTOP, LEGACY_HOST, LEGACY_LAPTOP, PROGRAMS, REPOSITORY, TARGET, Preview,
    archive, checksums, digest, git, laptop_inputs, source_crates, verify,
)
import release


def image(name):
    data = bytearray(512)
    data[:2] = b"MZ"
    struct.pack_into("<I", data, 60, 64)
    data[64:70] = b"PE\0\0\x64\x86"
    struct.pack_into("<HHH", data, 84, 240, 2, 0x20B)
    struct.pack_into("<H", data, 88 + 68, 3 if name == "stream-io-host.exe" else 2)
    return bytes(data)


class FakeGitHub:
    def __init__(self, preview):
        self.release = dict(id=17, tag_name=preview.tag, name=preview.tag, draft=False,
                            prerelease=False, immutable=False, target_commitish=preview.revision)
        self.ref = dict(ref=f"refs/tags/{preview.tag}", object=dict(type="commit", sha=preview.revision))
        self.assets = []
        self.posts = []

    def __call__(self, path, body=None):
        if body is not None:
            prefix = "releases/17/assets?name="
            if not path.startswith(prefix):
                raise AssertionError("Unexpected write endpoint")
            name = path.removeprefix(prefix)
            self.posts.append(name)
            item = dict(name=name, size=len(body), state="uploaded", digest="sha256:" + digest(body))
            self.assets.append(item)
            return item
        return {
            "releases/tags/v1.2.3": self.release,
            "git/ref/tags/v1.2.3": self.ref,
            "releases/17/assets?per_page=100&page=1": self.assets,
        }[path]


class Packages(unittest.TestCase):
    def setUp(self):
        self.folder = Path(self.enterContext(TemporaryDirectory()))
        self.preview = Preview("v1.2.3", "a" * 40, "b" * 40, "42", b"License",
                               {role: digest(role.encode()) for role in PROGRAMS},
                               {"host": HOST, "client": f"{LAPTOP}/src-tauri"})
        self.api = FakeGitHub(self.preview)
        self.assets = {}
        for role, names in PROGRAMS.items():
            binaries = {name: image(name) for name in names}
            files = self.preview.files(role, binaries, b"Third-party notices\nrustls 1")
            self.assets[self.preview.filename(role)] = archive(files)
        self.save()

    def save(self):
        for name, data in self.assets.items():
            (self.folder / name).write_bytes(data)
        sums = checksums(self.assets)
        (self.folder / CHECKSUMS).write_bytes(sums)
        self.checksum = digest(sums)

    def publish(self):
        release.publish(self.api, self.preview, 17, self.checksum, self.folder)

    def test_both_zip_guides_cover_the_native_menu_and_local_revocation(self):
        for role in PROGRAMS:
            archive_bytes = self.assets[self.preview.filename(role)]
            with self.subTest(role=role), ZipFile(BytesIO(archive_bytes)) as package:
                guide = " ".join(package.read("README.txt").decode().split())
                for obsolete in ("Approve or revoke pairing", "Approve or recover pairing",
                                 "OpenSSL", "certificate", "fingerprint"):
                    self.assertNotIn(obsolete.lower(), guide.lower())
                self.assertIn("require an existing pair approved on both devices", guide)
                self.assertIn("do not include First Run", guide)
                self.assertIn("use First Run from the same reviewed revision on both devices", guide)
                self.assertIn(f"/blob/{self.preview.revision}/{HOST}/WINDOWS-LAB.md", guide)
                self.assertIn("Choose No to keep the pairing", guide)
                self.assertIn("Native session (no media) > Refresh local pairing", guide)
                self.assertIn("Pairing instructions and recovery", guide)
                self.assertIn("Rename this PC changes only the local display name", guide)
                self.assertIn("PC availability unchecked", guide)
                self.assertIn("starts idle", guide)
                wait = guide.index("Wait for laptop")
                deadline = guide.index("60 seconds")
                connect = guide.index("Connect to paired gaming PC")
                self.assertLess(wait, deadline)
                self.assertLess(deadline, connect)
                self.assertLess(connect, guide.index("Disconnect"))
                self.assertLess(guide.index("Disconnect"), guide.index("Forget this PC"))
                self.assertIn("disconnect first and wait for all laptop sessions to end", guide)
                self.assertIn("No is the default", guide)
                self.assertIn("revokes approval on this laptop only", guide)
                self.assertIn("clears the local name", guide)
                self.assertIn('From "Approval saved here", choose Yes to review revocation', guide)
                self.assertIn("revoke on both devices and use First Run with a fresh code", guide)

    def test_only_three_assets_identical_retry_and_resume(self):
        self.publish()
        expected = [*self.assets, CHECKSUMS]
        self.assertEqual(self.api.posts, expected)
        self.publish()
        self.assertEqual(self.api.posts, expected)
        self.api.assets.pop()
        self.publish()
        self.assertEqual(self.api.posts, [*expected, CHECKSUMS])

    def test_preflight_catches_last_asset_conflict_before_first_post(self):
        for collision in [dict(digest="sha256:" + "0" * 64), dict(state="starter"),
                          dict(name=CHECKSUMS.lower()), dict(digest=None)]:
            data = (self.folder / CHECKSUMS).read_bytes()
            asset = dict(name=CHECKSUMS, state="uploaded", size=len(data), digest="sha256:" + digest(data))
            self.api.assets = [asset | collision]
            with self.assertRaises(ValueError):
                self.publish()
        self.assertEqual(self.api.posts, [])

    def test_refuse_release_changes(self):
        for field, value in [("id", 18), ("immutable", True), ("draft", True), ("prerelease", True),
                             ("tag_name", "v2.0.0"), ("target_commitish", "b" * 40)]:
            with patch.dict(self.api.release, {field: value}), self.assertRaises(ValueError):
                self.publish()
        self.api.ref["object"]["sha"] = "b" * 40
        with self.assertRaises(ValueError):
            self.publish()
        self.assertEqual(self.api.posts, [])

    def test_tag_move_between_uploads_stops_publication(self):
        def move(path, body=None):
            result = self.api(path, body)
            if body is not None:
                self.api.ref["object"]["sha"] = "c" * 40
            return result
        with self.assertRaises(ValueError):
            release.publish(move, self.preview, 17, self.checksum, self.folder)
        self.assertEqual(self.api.posts, [self.preview.filename("host")])

    def test_archive_tampering_even_with_recalculated_download_hashes(self):
        name = self.preview.filename("host")
        with ZipFile(BytesIO(self.assets[name])) as package:
            files = {path: package.read(path) for path in package.namelist()}
        host = "stream-io-host.exe"
        for changed in [{"../key.pem": b"private"}, {"other.pdb": b"debug"},
                        {host: b"bad"}, {host: image(host) + b"changed"},
                        {host: image("stream-io-pair.exe")}, {"BUILD.json": b"{}"},
                        {"THIRD-PARTY-NOTICES.txt": b""}, {"LICENSE.md": b""}]:
            self.assets[name] = archive(files | changed)
            self.save()
            with self.assertRaises(ValueError):
                self.publish()
        self.assertEqual(self.api.posts, [])

    def test_reject_arm64_and_signed_candidates_before_packaging(self):
        name = "stream-io-laptop-shell.exe"
        for offset, value in [(68, 0xAA64), (88 + 144, 1)]:
            data = bytearray(image(name))
            struct.pack_into("<H", data, offset, value)
            with self.assertRaises(ValueError):
                self.preview.files("client", {name: data}, b"Third-party notices\nrustls 1")

    def test_wrong_workflow_source_version_or_run(self):
        for changes in [dict(tools="c" * 40), dict(run="43"), dict(revision="d" * 40), dict(tag="v1.2.4")]:
            with self.assertRaises(ValueError):
                verify(replace(self.preview, **changes), self.folder, self.checksum)

    def test_bad_transfer_or_extra_file(self):
        with self.assertRaises(ValueError):
            verify(self.preview, self.folder, "0" * 64)
        (self.folder / CHECKSUMS).write_bytes(b"bad")
        with self.assertRaises(ValueError):
            self.publish()
        self.save()
        (self.folder / self.preview.filename("host")).write_bytes(b"tampered")
        with self.assertRaises(ValueError):
            self.publish()
        self.save()
        (self.folder / "pair.next").write_bytes(b"bad")
        with self.assertRaises(ValueError):
            self.publish()
        self.assertEqual(self.api.posts, [])

    def test_explicit_opt_in_and_reviewed_main_only(self):
        env = dict(GITHUB_EVENT_NAME="workflow_dispatch", GITHUB_REPOSITORY=REPOSITORY,
                   GITHUB_REF="refs/heads/main", GITHUB_REF_PROTECTED="true", DEFAULT_BRANCH="main",
                   TAG=self.preview.tag, SOURCE_SHA=self.preview.revision, PUBLISH="no", OPT_IN="")
        self.assertEqual(release.validate_dispatch(env, False), (self.preview.tag, self.preview.revision))
        with self.assertRaises(ValueError):
            release.validate_dispatch(env | {"PUBLISH": "yes"}, False)
        env.update(PUBLISH="yes", OPT_IN="true")
        release.validate_dispatch(env, True)
        for key, value in [("GITHUB_REF", "refs/heads/Main"), ("GITHUB_REF_PROTECTED", "false"),
                           ("DEFAULT_BRANCH", "dev"), ("GITHUB_EVENT_NAME", "pull_request"),
                           ("GITHUB_REPOSITORY", "other/repo"), ("OPT_IN", ""), ("PUBLISH", "no"),
                           ("SOURCE_SHA", "main"), ("TAG", "v1.02.3"), ("TAG", "v1.2.3/../ref")]:
            with self.assertRaises(ValueError):
                release.validate_dispatch(env | {key: value}, True)


class Rehearsal(unittest.TestCase):
    def test_supplements_are_scoped_to_reviewed_versions_and_licenses(self):
        root = Path(self.enterContext(TemporaryDirectory()))
        packages = [dict(name=name, version=version, license=license_id,
                         source="registry+https://github.com/rust-lang/crates.io-index",
                         manifest_path=str(root / "Cargo.toml"))
                    for name, version, license_id in build.SUPPLEMENTS]
        text = build.notices(dict(packages=packages))
        self.assertEqual(text.count(b"Copyright (c) 2021 Bill Avery"), 3)
        self.assertIn(b"Mozilla Public License Version 2.0", text)
        self.assertIn(b"crates/selectors/0.41.0/download", text)
        self.assertIn(b"asn1-rs-impl 0.2.0 | MIT/Apache-2.0", text)
        self.assertIn(b"Copyright (c) 2017 Pierre Chifflier", text)
        for changes in [dict(version="99.0.0"), dict(license="unknown")]:
            with self.assertRaises(ValueError):
                build.notices(dict(packages=[packages[0] | changes]))

    def test_mock_windows_build_and_earlier_release(self):
        for host, app, generate_native in ((LEGACY_HOST, LEGACY_LAPTOP, False),
                                            (LEGACY_HOST, LEGACY_LAPTOP, True),
                                            (LEGACY_HOST, LAPTOP, True), (HOST, LAPTOP, True)):
            with self.subTest(host=host, app=app, generate_native=generate_native), \
                    TemporaryDirectory() as temp, chdir(temp):
                self.rehearse_windows_build(Path(temp), host, app, generate_native)

    def test_source_must_track_exactly_one_host_manifest(self):
        source = Path(self.enterContext(TemporaryDirectory()))
        git(source, "init", "-q")
        for paths in ((f"{LAPTOP}/src-tauri",), (HOST, LEGACY_HOST)):
            for path in paths:
                manifest = source / path / "Cargo.toml"
                manifest.parent.mkdir(parents=True)
                manifest.write_bytes(b"fixture")
            git(source, "add", ".")
            git(source, "-c", "user.name=Test", "-c", "user.email=test@example.invalid",
                "-c", "commit.gpgsign=false", "commit", "-q", "-m", "synthetic")
            with self.assertRaisesRegex(ValueError, "one tracked host crate"):
                source_crates(source, "HEAD")

    def rehearse_windows_build(self, root, host, app, generate_native):
        source = root / "source"
        source.mkdir()
        git(source, "init", "-q", "-b", "main")

        def commit(repo):
            git(repo, "add", ".")
            git(repo, "-c", "user.name=Test", "-c", "user.email=test@example.invalid",
                "-c", "commit.gpgsign=false", "commit", "-q", "-m", "synthetic")
            return git(repo, "rev-parse", "HEAD").decode().strip()

        (source / "LICENSE.md").write_bytes(b"License")
        crates = {"host": host, "client": f"{app}/src-tauri"}
        for role, path in crates.items():
            (source / path).mkdir(parents=True)
            (source / path / "Cargo.toml").write_bytes(b"manifest")
            (source / path / "Cargo.lock").write_bytes(f"locked {role} at {path}".encode())
        native_config = source / app / "vite.native.config.ts"
        if generate_native:
            native_config.write_bytes(b"tracked builder")
        parent = commit(source)
        (source / ".rolling-release").mkdir()
        (source / ".rolling-release/review.json").write_text(json.dumps(dict(
            source=parent, repository=REPOSITORY, branch="main", version="1.2.3")))
        sha = commit(source)
        git(root, "clone", "-q", "source", "tools-revision")
        tools = root / "tools-revision"
        (tools / "LICENSE.md").write_bytes(b"Different workflow license")
        if host == LEGACY_HOST:
            (tools / HOST).parent.mkdir()
            git(tools, "mv", host, HOST)
            untracked = source / HOST / "Cargo.toml"
            untracked.parent.mkdir(parents=True)
            untracked.write_bytes(b"wrong manifest")
        (tools / HOST / "Cargo.lock").write_bytes(b"Different tools host lock")
        # A newer tools checkout may already contain the app at the new location.
        if app == LEGACY_LAPTOP:
            (tools / LAPTOP).parent.mkdir()
            git(tools, "mv", app, LAPTOP)
            if not generate_native:
                native_config.write_bytes(b"untracked and ignored by source selection")
            # An untracked app at the preferred location must not shadow the historical source.
            untracked = source / LAPTOP / "src-tauri/Cargo.toml"
            untracked.parent.mkdir(parents=True)
            untracked.write_bytes(b"wrong manifest")
        (tools / LAPTOP / "src-tauri/Cargo.lock").write_bytes(b"Different tools client lock")
        main = commit(tools)
        with chdir(tools):
            release.check_landing("v1.2.3", sha, main)
            for tag, revision in [("v1.2.3", main), ("v1.2.3", "0" * 40), ("v1.2.4", sha)]:
                with self.assertRaises(ValueError):
                    release.check_landing(tag, revision, main)

        def simulate(args, **kwargs):
            if args[0] == "dumpbin.exe":
                return
            role = "host" if kwargs["cwd"] == source / crates["host"] else "client"
            self.assertEqual(kwargs["cwd"], source / crates[role])
            if args[1] == "fetch":
                return
            target = args[args.index("--target-dir") + 1]
            expected = ["cargo", "build", "--frozen", "--release", "--target-dir", target,
                        "--target", TARGET, "--no-default-features"]
            if role == "client":
                expected += ["--features", "native-session"]
            directory = target / TARGET / "release"
            directory.mkdir(parents=True)
            for name in PROGRAMS[role]:
                expected.extend(["--bin", name.removesuffix(".exe")])
                (directory / name).write_bytes(image(name))
            self.assertEqual(args, expected)
            for excluded in ["identity-key.der", "stream-io-setup-test.exe", "app.pdb", "probe.exe"]:
                (directory / excluded).write_bytes(b"excluded")

        crate = root / "crate"
        crate.mkdir()
        (crate / "LICENSE-MIT").write_bytes(b"Example notice")
        metadata = dict(packages=[dict(name="rustls", version="1", license="MIT",
                                      source="registry+https://github.com/rust-lang/crates.io-index",
                                      manifest_path=str(crate / "Cargo.toml"))])
        with patch.dict(os.environ, SOURCE_SHA=sha, TAG="v1.2.3", GITHUB_SHA=main, GITHUB_RUN_ID="42",
                        GITHUB_RUN_ATTEMPT="1", GITHUB_OUTPUT="outputs", RUNNER_TEMP=str(root)), \
                patch.object(build, "subprocess") as commands:
            commands.run.side_effect = simulate
            commands.check_output.return_value = json.dumps(metadata)
            self.assertEqual(laptop_inputs(source, sha), (app, generate_native))
            self.assertEqual(laptop_inputs(tools, main)[0], LAPTOP)
            self.assertEqual(source_crates(tools, sha), crates)
            self.assertEqual(source_crates(tools, main)["host"], HOST)
            with patch.object(sys, "argv", ["build.py", "source-inputs"]):
                build.main()
            generate = "yes" if generate_native else "no"
            self.assertEqual(Path("outputs").read_text(), f"laptop={app}\ngenerate_native={generate}\n")
            Path("outputs").unlink()
            with patch.dict(os.environ, SOURCE_SHA=main), self.assertRaisesRegex(ValueError, "Wrong checkout"):
                build.source_inputs(source)
            build.main()
            preview = Preview.from_source(tools)
            checksum = Path("outputs").read_text().splitlines()[0].removeprefix("checksum=")
            assets = verify(preview, Path("downloads"), checksum)
            for role in PROGRAMS:
                with ZipFile(BytesIO(assets[preview.filename(role)])) as package:
                    self.assertIn(b"Example notice", package.read("THIRD-PARTY-NOTICES.txt"))
                    self.assertEqual(package.read("LICENSE.md"), b"License")
                    instructions = package.read("README.txt")
                    self.assertIn(b"No video", instructions)
                    self.assertIn(b"LICENSE.md", instructions)
                    self.assertIn(b"brand assets", instructions)
                    self.assertIn(b"THIRD-PARTY-NOTICES.txt", instructions)
                    self.assertIn(f"/blob/{sha}/{host}/WINDOWS-LAB.md".encode(), instructions)
                    self.assertNotIn(b"excluded", assets[preview.filename(role)])
                    self.assertEqual(json.loads(package.read("BUILD.json"))["cargo_lock_sha256"],
                                     digest(f"locked {role} at {crates[role]}".encode()))

        # Simulate the publisher's fresh tools checkout with the downloaded files.
        (root / "downloads").rename(tools / "downloads")
        api = FakeGitHub(preview)
        dispatch = dict(GITHUB_EVENT_NAME="workflow_dispatch", GITHUB_REPOSITORY=REPOSITORY,
                        GITHUB_REF="refs/heads/main", GITHUB_REF_PROTECTED="true", DEFAULT_BRANCH="main",
                        TAG=preview.tag, SOURCE_SHA=sha, GITHUB_SHA=main, GITHUB_RUN_ID="42",
                        GITHUB_OUTPUT="outputs", PUBLISH="yes", OPT_IN="true")
        with chdir(tools), patch.dict(os.environ, dispatch), patch.object(release, "github", api):
            with patch.object(sys, "argv", ["release.py", "check"]):
                release.main()
            self.assertEqual(api.posts, [])
            self.assertEqual(Path("outputs").read_text(), "release_id=17\n")
            with patch.object(sys, "argv", ["release.py", "publish"]), \
                    patch.dict(os.environ, RELEASE_ID="17", CHECKSUM_SHA256=checksum):
                release.main()
            self.assertEqual(api.posts, list(assets))


if __name__ == "__main__":
    unittest.main()
