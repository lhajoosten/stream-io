"""Build only the native no-media programs on a fresh Windows runner."""

import json
import os
from pathlib import Path
import re
import subprocess
import sys

from packages import (
    CHECKSUMS, PROGRAMS, TARGET, Preview, archive, checksums, digest, git, laptop_inputs,
    require, verify,
)


# Upstream revisions and copies are documented in licenses/README.md.
WEBVIEW_LICENSE = "https://github.com/wravery/webview2-rs/blob/edc2caf886175ccaebe86078c9cfe1ae2a187328/LICENSE"
SUPPLEMENTS = {
    ("webview2-com", "0.39.1", "MIT"): ("webview2-rs-MIT.txt", WEBVIEW_LICENSE),
    ("webview2-com-sys", "0.39.1", "MIT"): ("webview2-rs-MIT.txt", WEBVIEW_LICENSE),
    ("webview2-com-macros", "0.8.1", "MIT"): (
        "webview2-rs-MIT.txt",
        "https://github.com/wravery/webview2-rs/blob/dffa41a8a46d3f5565eefbff2de57d38d399f158/LICENSE",
    ),
    ("selectors", "0.41.0", "MPL-2.0"): (
        "MPL-2.0.txt", "Source code: https://crates.io/api/v1/crates/selectors/0.41.0/download",
    ),
    ("asn1-rs-impl", "0.2.0", "MIT/Apache-2.0"): (
        "asn1-rs-MIT.txt",
        "https://github.com/rusticata/asn1-rs/blob/a20e5f7319c896737ad0f2557037817b91ad854f/LICENSE-MIT",
    ),
}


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
            supplement = SUPPLEMENTS.get((name, version, package["license"]))
            require(supplement, f"Review missing license text for {name} {version}")
            filename, origin = supplement
            lines.append(origin)
            files = [Path(__file__).parent / "licenses" / filename]
        for path in files:
            require(path.is_file() and not path.is_symlink(), "Unexpected crate notice")
            lines.extend([f"--- {path.name} ---", path.read_text(encoding="utf-8")])
    return ("\n".join(lines) + "\n").encode()


def build(crate, role, target):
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


def source_inputs(source):
    revision = os.environ["SOURCE_SHA"]
    require(git(source, "rev-parse", "HEAD").decode().strip() == revision, "Wrong checkout")
    return laptop_inputs(source, revision)


def main():
    source = Path("source").resolve()
    if sys.argv[1:] == ["source-inputs"]:
        laptop, generate_native = source_inputs(source)
        with open(os.environ["GITHUB_OUTPUT"], "a", encoding="utf-8") as output:
            print(f"laptop={laptop}", file=output)
            print(f"generate_native={'yes' if generate_native else 'no'}", file=output)
        return
    require(git(source, "rev-parse", "HEAD").decode().strip() == os.environ["SOURCE_SHA"], "Wrong checkout")
    preview = Preview.from_source(source)
    require(git("tools-revision", "rev-parse", "HEAD").decode().strip() == preview.tools,
            "Wrong checkout")
    print(f"Building {preview.tag} at {preview.revision} with tools at {preview.tools}")
    target = Path(os.environ["RUNNER_TEMP"]) / "windows-packages"
    target.mkdir()
    folder = Path("downloads")
    folder.mkdir()
    assets = {}
    for role in PROGRAMS:
        files = preview.files(role, *build(source / preview.crates[role], role, target / role))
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
