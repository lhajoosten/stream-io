"""Select a reviewed release, inspect the Windows handoff and append verified assets."""

from importlib import import_module
import json
import os
from pathlib import Path
import re
import sys

TOOLS = Path(__file__).resolve().parents[1]
sys.path[:0] = [str(TOOLS), str(TOOLS / "windows-packages")]
from packages import CHECKSUMS, MAX_BYTES, REPOSITORY, TARGET, checksums, digest, git, require, source_crates

# Both workflows use the same release validation and append-only transport.
transport = import_module("windows-packages.release")

AUTHORS = ("rolling-release-log[bot]", "github-actions[bot]")
DESKTOP_RC = "v0.4.0-rc.9"
REVIEW = ".rolling-release/review.json"
INVENTORY = "INVENTORY.txt"
INSTALLERS = ("Stream-IO-Desktop.exe", "Stream-IO-Laptop.exe")
COMMON = {
    "stream-io-first-run.exe", "stream-io-setup-window.exe", "stream-io-live-test.exe",
    "stream-io-share.exe", "stream-io-audio-output.exe", "stream-io-input-fixture.exe",
    "windows_preflight.exe", "Stream-IO Uninstaller.exe",
    "LICENSE.md", "THIRD-PARTY-NOTICES.txt", "Start-Here.txt", "Hardware-Test-Guide.txt",
}
PAYLOAD = {
    "host": COMMON | {"stream-io-pair.exe", "stream-io-host.exe", "video-encode.exe",
                      "video-share.exe", "video-share-1440.exe", "dxgi-routing.exe",
                      "video-share-1440-120.exe", "video-share-1600-120.exe", "video-share-1800-120.exe"},
    "laptop": COMMON | {"stream-io-laptop-shell.exe", "video-decode.exe", "video-decode-1440.exe",
                        "video-decode-1440-120.exe", "video-decode-1600-120.exe", "video-decode-1800-120.exe"},
}


def revision(value):
    require(re.fullmatch("[0-9a-f]{40}", value), "Expected full lowercase commit SHA")
    return value


def release_tag(value):
    number = r"(?:0|[1-9][0-9]*)"
    require(len(value) <= 64 and re.fullmatch(rf"v{number}\.{number}\.{number}", value),
            "Expected vX.Y.Z")
    return value


def select(env, event, publishing):
    kind = env["GITHUB_EVENT_NAME"]
    repo = event["repository"]
    require(env["GITHUB_REPOSITORY"] == repo["full_name"] == REPOSITORY, "Unexpected repository")
    if kind == "pull_request":
        pr = event["pull_request"]
        require(not publishing and pr["head"]["repo"]["full_name"] == REPOSITORY,
                "Unexpected rehearsal")
        sha = revision(pr["head"]["sha"])
        preview = f"hardware-preview-{sha[:12]}"
        tags = {
            ("o001/windows-hardware", "main"): preview,
            ("o001/windows-hardware", "o001/game-audio"): preview,
            ("o001/panel120", "main"): DESKTOP_RC,
            ("refactor/move-laptop-app", "main"): preview,
            ("refactor/session-layout", "main"): preview,
            ("refactor/retire-offline-demo", "main"): preview,
        }
        branches = pr["head"]["ref"], pr["base"]["ref"]
        require(branches in tags, "Unexpected rehearsal")
        require(git(".", "rev-parse", "HEAD").decode().strip() == sha, "Expected exact PR head")
        return tags[branches], sha

    require(repo["default_branch"] == "main" and env["GITHUB_REF"] == "refs/heads/main"
            and env["GITHUB_REF_PROTECTED"] == "true", "Expected protected default main")
    main = revision(env["GITHUB_SHA"])
    if kind == "workflow_run":
        run = event["workflow_run"]
        require(event["action"] == "completed" and run["conclusion"] == "success"
                and run["event"] == "push" and run["head_branch"] == "main"
                and run["head_repository"]["full_name"] == REPOSITORY
                and run["path"] == ".github/workflows/rolling-release.yaml",
                "Expected Rolling Release after a main push")
        sha = revision(run["head_sha"])
        # Ordinary merges leave the prior release record unchanged. Do not select
        # that release or any latest tag, even after a successful proposal refresh.
        if not git(".", "diff", "--name-only", f"{sha}^", sha, "--", REVIEW):
            require(not publishing, "No release landing")
            return None
        record = json.loads(git(".", "show", f"{sha}:{REVIEW}"))
        tag = release_tag("v" + record["version"])
    else:
        require(kind == "workflow_dispatch", "Unexpected trigger")
        inputs = event["inputs"]
        require(not publishing or inputs["publish"] == "true", "Manual upload requires confirmation")
        tag, sha = release_tag(inputs["tag"]), revision(inputs["revision"])

    transport.check_landing(tag, sha, main)
    require(git(".", "ls-tree", sha, "--", "tools/windows-hardware/build.py"),
            "This release predates hardware installers")
    return tag, sha


def verify(folder, tag, sha):
    """Check independent allowlists and actual bytes. Never execute an artifact here."""
    revision(sha)
    if tag not in (DESKTOP_RC, f"hardware-preview-{sha[:12]}"):
        release_tag(tag)
    require({path.name for path in folder.iterdir()} == {*INSTALLERS, INVENTORY, CHECKSUMS},
            "Unexpected hardware downloads")
    for path in folder.iterdir():
        limit = MAX_BYTES if path.name in INSTALLERS else 16384
        require(path.is_file() and not path.is_symlink() and 0 < path.stat().st_size <= limit,
                "Expected bounded regular files")
    assets = {name: (folder / name).read_bytes() for name in INSTALLERS}
    require(all(data.startswith(b"MZ") for data in assets.values()), "Missing setup executable")
    sums = (folder / CHECKSUMS).read_bytes()
    require(sums == checksums(assets), "Installer checksum mismatch")
    inventory = (folder / INVENTORY).read_bytes()
    lines = inventory.decode("ascii").split("\n")
    header = [f"Source {sha}", f"Tag {tag}", f"Target {TARGET}", "Unsigned hardware preview", "SHA-256"]
    paths = [f"{role}/{name}" for role, files in PAYLOAD.items() for name in sorted(files)]
    require(lines[:5] == header and lines[-1] == "" and len(lines) == len(paths) + 6,
            "Unexpected inventory or source")
    for line, path in zip(lines[5:-1], paths, strict=True):
        require(re.fullmatch(r"[0-9a-f]{64}  " + re.escape(path), line), "Unexpected installed file")
    return {**assets, INVENTORY: inventory, CHECKSUMS: sums}


def outputs(**values):
    with open(os.environ["GITHUB_OUTPUT"], "a", encoding="utf-8") as output:
        for key, value in values.items():
            print(f"{key}={value}", file=output)


def main():
    args = sys.argv[1:]
    if len(args) == 2 and args[0] == "inspect":
        # Run after installation smoke on Windows. Bind all four files, including
        # the inventory and the checksum file, to this job's immutable handoff.
        assets = verify(Path(args[1]), os.environ["TAG"], os.environ["SOURCE_SHA"])
        manifest = checksums(assets)
        print(manifest.decode(), end="")
        outputs(manifest=digest(manifest))
        return

    publishing = len(args) == 2 and args[0] == "publish"
    require(publishing or args == ["check"], "Expected check, inspect <dir> or publish <dir>")
    event = json.loads(Path(os.environ["GITHUB_EVENT_PATH"]).read_bytes())
    selection = select(os.environ, event, publishing)
    if selection is None:
        print("No release landing in this push. Skipping Windows build.")
        return
    tag, sha = selection
    print(f"Selected {tag} at {sha}")
    if publishing:
        assets = verify(Path(args[1]), tag, sha)
        require(digest(checksums(assets)) == os.environ["MANIFEST"], "Artifact differs from build")
        transport.append_assets(transport.github, tag, sha, int(os.environ["RELEASE_ID"]), assets,
                                authors=AUTHORS)
    else:
        crates = source_crates(".", sha)
        laptop = Path(crates["client"]).parent.as_posix()
        release = ""
        if os.environ["GITHUB_EVENT_NAME"] != "pull_request":
            release = transport.release_id(transport.github, tag, sha, True, authors=AUTHORS)
            print(f"Validated GitHub release {release}")
        outputs(tag=tag, source=sha, host=crates["host"], laptop=laptop, release_id=release)


if __name__ == "__main__":
    main()
