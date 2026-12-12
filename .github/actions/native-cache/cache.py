"""Limit CI archives to crates.io intermediates in Cargo 1.100's split build directory."""

import json
import os
from pathlib import Path
import sys
import tomllib

CRATES_IO = "registry+https://github.com/rust-lang/crates.io-index"


def registry_names(locks):
    public, other = set(), set()
    for path in locks:
        with path.open("rb") as lock:
            for package in tomllib.load(lock)["package"]:
                names = public if package.get("source") == CRATES_IO else other
                names.add(package["name"])
    # The on-disk layout groups all versions of a crate together.
    return public - other


def move_dependencies(source, destination, names):
    count = 0
    for profile in ("debug", "release"):
        # Cargo builds host tools directly under the profile and cross-target
        # packages under <triple>/<profile>, even for explicit native --target.
        for pattern in (f"{profile}/build/*", f"*/{profile}/build/*"):
            for package in source.glob(pattern):
                if package.name not in names or not package.is_dir() or package.is_symlink():
                    continue
                target = destination / package.relative_to(source)
                target.parent.mkdir(parents=True, exist_ok=True)
                package.rename(target)
                count += 1
    print(f"Selected {count} compiled dependency directories")


def main():
    temp = Path(os.environ["RUNNER_TEMP"])
    build = temp / "ci-build"
    archive = temp / "ci-crates"
    selection = temp / "ci-crates.json"
    if sys.argv[1] == "restore":
        workspace = Path(os.environ["GITHUB_WORKSPACE"])
        locks = [workspace / name for name in os.environ["LOCK_FILES"].splitlines() if name]
        names = registry_names(locks)
        selection.write_text(json.dumps(sorted(names)), encoding="utf-8")
        if archive.exists():
            restored = archive.rename(temp / "ci-restored")
            move_dependencies(restored, build, names)
        # Keep the new directory separate from every job's final target dir.
        with open(os.environ["GITHUB_ENV"], "a", encoding="utf-8") as env:
            print(f"CARGO_BUILD_BUILD_DIR={build}", file=env)
            print(f"NATIVE_CACHE_SAVE_KEY={os.environ['SAVE_KEY']}", file=env)
    else:
        move_dependencies(build, archive, set(json.loads(selection.read_text(encoding="utf-8"))))


if __name__ == "__main__":
    main()
