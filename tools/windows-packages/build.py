"""Build only the native no-media programs on a fresh Windows runner."""

import json
import os
from pathlib import Path
import re
import subprocess

from packages import (
    CHECKSUMS, CRATES, PROGRAMS, TARGET, Preview, archive, checksums, digest, git, require, verify,
)


def notices(metadata):
    """Include the Windows resolution (including build dependencies) and crate notices."""
    lines = ["Third-party notices", "Cargo Windows resolution, including build tools.",
             "Source and terms remain those of the respective copyright holders.",
             "Also review Rust standard library and Microsoft WebView2 loader terms."]
    for package in metadata["packages"]:
        if package["source"] is None:  # The two local Stream I/O crates.
            require(package["name"] in ("stream-io-native-session", "stream-io-laptop-shell"),
                    "Unknown path dependency")
            continue
        require(package["source"] == "registry+https://github.com/rust-lang/crates.io-index",
                "Unknown registry")
        name, version = package["name"], package["version"]
        lines.extend(["", f"{name} {version} | {package['license'] or 'see license file'}",
                      f"https://crates.io/crates/{name}/{version}"])
        root = Path(package["manifest_path"]).parent
        files = sorted(p for p in root.iterdir()
                       if re.match(r"(licen[cs]e|notice|copying|copyright)", p.name, re.I))
        if not files:
            require(package["license"], "Missing license declaration")
            print(f"Review missing crate license text for {name} {version}")
            lines.append("License text absent from crate root. See upstream distribution.")
        for path in files:
            require(path.is_file() and not path.is_symlink(), "Unexpected crate notice")
            lines.extend([f"--- {path.name} ---", path.read_text(encoding="utf-8")])
    return ("\n".join(lines) + "\n").encode()


def build(source, role, target):
    crate = source / CRATES[role]
    features = ["--no-default-features"]
    if role == "client":
        features.extend(["--features", "native-session"])
    bins = [arg for name in PROGRAMS[role] for arg in ("--bin", name.removesuffix(".exe"))]
    subprocess.run(["cargo", "fetch", "--locked", "--target", TARGET], cwd=crate, check=True)
    metadata = json.loads(subprocess.check_output(
        ["cargo", "metadata", "--frozen", "--format-version", "1", "--filter-platform", TARGET,
         *features], cwd=crate))
    subprocess.run(["cargo", "build", "--frozen", "--release", "--target-dir", target,
                    "--target", TARGET, *features, *bins], cwd=crate, check=True)
    binaries = {}
    for name in PROGRAMS[role]:
        path = target / TARGET / "release" / name
        require(path.is_file() and not path.is_symlink(), "Expected regular executable")
        subprocess.run(["dumpbin.exe", "/dependents", path], check=True)
        binaries[name] = path.read_bytes()
        print(f"{name} SHA-256 {digest(binaries[name])}")
    return binaries, notices(metadata)


def main():
    source = Path("source").resolve()
    preview = Preview.from_source(source)
    for root, expected in [(source, preview.revision), ("tools-revision", preview.tools)]:
        require(git(root, "rev-parse", "HEAD").decode().strip() == expected, "Wrong checkout")
    print(f"Building {preview.tag} at {preview.revision} with tools at {preview.tools}")
    target = Path(os.environ["RUNNER_TEMP"]) / "windows-packages"
    target.mkdir()
    folder = Path("downloads")
    folder.mkdir()
    assets = {}
    for role in PROGRAMS:
        files = preview.files(role, *build(source, role, target / role))
        name = preview.filename(role)
        assets[name] = archive(files)
        (folder / name).write_bytes(assets[name])
    require(not git(source, "status", "--porcelain", "--untracked-files=no"),
            "Build changed tracked source")
    sums = checksums(assets)
    (folder / CHECKSUMS).write_bytes(sums)
    verify(preview, folder, digest(sums))
    print(sums.decode(), end="")
    print(f"{digest(sums)}  {CHECKSUMS}")
    with open(os.environ["GITHUB_OUTPUT"], "a", encoding="utf-8") as output:
        print(f"checksum={digest(sums)}", file=output)
        print(f"artifact=windows-preview-{preview.run}-{os.environ['GITHUB_RUN_ATTEMPT']}", file=output)


if __name__ == "__main__":
    main()
