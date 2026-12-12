"""Build private first-run kits offline from a reviewed Windows checkout."""

import ctypes
from io import BytesIO
import json
import os
from pathlib import Path
import re
import subprocess
import sys
from tempfile import TemporaryDirectory
from zipfile import ZipFile

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "tools/windows-packages"))
from packages import CRATES, MAX_BYTES, TARGET, check_executable, digest, git, require


UI = "prototypes/laptop-client-ui"
VIDEO = "prototypes/windows-video"
COMMON = ("stream-io-first-run.exe", "stream-io-setup-window.exe")
KITS = {
    "host": (*COMMON, "stream-io-pair.exe", "stream-io-host.exe", "video-encode.exe"),
    "laptop": (*COMMON, "stream-io-laptop-shell.exe", "video-decode.exe"),
}


def build_environment(*, synthetic_kit):
    env = os.environ.copy()
    for key in ("CL", "_CL_", "LINK", "_LINK_", "TAURI_CONFIG", "RUSTFLAGS", "STREAM_IO_SYNTHETIC_KIT"):
        env.pop(key, None)
    env.update(RUSTUP_TOOLCHAIN="1.100.1-" + TARGET, RUSTUP_AUTO_INSTALL="0",
               CARGO_ENCODED_RUSTFLAGS="", NPM_CONFIG_OFFLINE="true")
    if synthetic_kit:
        env["STREAM_IO_SYNTHETIC_KIT"] = "1"
    return env


def build(work):
    build_programs(work, build_environment(synthetic_kit=True))


def build_programs(work, env):
    """Work contains only tracked sources extracted from the selected commit."""

    def run(cwd, *args):
        subprocess.run(args, cwd=cwd, env=env, check=True)

    def version(*program):
        return subprocess.check_output([*program, "--version"], cwd=work, env=env).decode().strip()

    require(version("rustc").startswith("rustc 1.100.1 "), "Expected Rust 1.100.1")
    ui = work / UI
    engines = json.loads((ui / "package.json").read_bytes())["engines"]
    npm = ("cmd.exe", "/d", "/c", "npm.cmd")
    require(version("node.exe") == "v" + engines["node"] and version(*npm) == engines["npm"],
            "Use the pinned Node and npm versions")
    run(ui, *npm, "ci", "--offline", "--ignore-scripts", "--no-audit", "--no-fund")
    run(ui, *npm, "run", "build:native")
    run(ui, *npm, "run", "build:setup")

    target = work / "target"

    def cargo(crate, *args):
        run(work / CRATES[crate], "cargo", "build", "--frozen", "--release", "--target", TARGET,
            "--target-dir", target, "--no-default-features", *args)

    cargo("host", "--bin", "stream-io-pair", "--bin", "stream-io-host")
    cargo("host", "--features", "live-test", "--bin", "stream-io-first-run")
    cargo("client", "--features", "native-session", "--bin", "stream-io-laptop-shell")
    cargo("client", "--features", "setup-window", "--bin", "stream-io-setup-window")

    # STREAM_IO_SYNTHETIC_KIT keeps display modes out of the private kit.
    run(work, "cmd.exe", "/d", "/c", r"prototypes\windows-video\decode\build_target.cmd", "decode")
    src = work / VIDEO
    run(work, "cl.exe", "/nologo", "/Bv", "/std:c++17", "/utf-8", "/EHsc", "/O2", "/MT",
        "/W4", "/WX", "/DUNICODE", "/D_UNICODE", "/D_WIN32_WINNT=0x0A00", "/Fevideo-encode.exe",
        src / "encode/main.cpp", src / "conversion/synthetic_nv12.cpp", src / "pattern/pattern.cpp",
        "/link", "/MACHINE:X64", "d3d11.lib", "dxgi.lib", "dxguid.lib", "mfplat.lib",
        "mfuuid.lib", "ole32.lib")


def assemble(work, revision):
    """Copy by exact name and verify the final bytes before exposing either kit."""
    output = work / "kits"
    output.mkdir()
    rust = work / "target" / TARGET / "release"
    codecs = {"video-encode.exe": work, "video-decode.exe": work / "decode"}
    lines = [f"Source {revision}", f"Target {TARGET}", "SHA-256"]
    for role, names in KITS.items():
        folder = output / role
        folder.mkdir()
        for name in names:
            path = codecs.get(name, rust) / name
            require(path.is_file() and not path.is_symlink() and 0 < path.stat().st_size <= MAX_BYTES,
                    f"Expected a bounded regular file for {name}")
            data = path.read_bytes()
            if name in codecs:
                headers = subprocess.check_output(["dumpbin.exe", "/headers", path])
                require(re.search(rb"(?im)^\s*8664 machine \(x64\)", headers)
                        and re.search(rb"(?im)^\s*3 subsystem \(Windows CUI\)", headers),
                        f"Expected an x64 console codec for {name}")
            else:
                check_executable(name, data)
            copy = folder / name
            copy.write_bytes(data)
            require(copy.read_bytes() == data, f"Copy failed for {name}")
            lines.append(f"{digest(data)}  {role}/{name}")
    inventory = ("\n".join(lines) + "\n").encode()
    (output / "INVENTORY.txt").write_bytes(inventory)
    return output, inventory


def stage(destination):
    require(not os.path.lexists(destination), "Choose a new destination")
    require(not git(ROOT, "status", "--porcelain"), "Use a clean checkout")
    revision = git(ROOT, "rev-parse", "HEAD").decode().strip()
    print(f"Building private kits at {revision}", flush=True)
    with TemporaryDirectory(dir=destination.parent) as temp:
        work = Path(temp)
        sources = git(ROOT, "archive", "--format=zip", revision, "--", CRATES["host"], UI, VIDEO)
        with ZipFile(BytesIO(sources)) as archive:
            archive.extractall(work)
        build(work)
        output, inventory = assemble(work, revision)
        # Windows rename also refuses a destination created during the build.
        output.rename(destination)
        print(inventory.decode(), end="")
        print(f"{digest(inventory)}  INVENTORY.txt")


def check_destination(destination):
    require(sys.platform == "win32", "Use a Windows x64 builder")
    # GetDriveTypeW borrows the NUL-terminated drive root for this call only.
    drive_type = ctypes.windll.kernel32.GetDriveTypeW
    drive_type.argtypes = [ctypes.c_wchar_p]
    drive_type.restype = ctypes.c_uint
    require(destination.is_absolute() and re.fullmatch("[a-zA-Z]:", destination.drive)
            and drive_type(destination.anchor) == 3  # DRIVE_FIXED
            and destination.parent.resolve(strict=True) == destination.parent
            and not destination.is_relative_to(ROOT), "Use a new folder on a fixed drive outside the checkout")


def main():
    require(len(sys.argv) == 2, "Usage: stage.py <new local directory>")
    destination = Path(sys.argv[1])
    check_destination(destination)
    stage(destination)


if __name__ == "__main__":
    try:
        main()
    except (ValueError, OSError, subprocess.CalledProcessError) as error:
        sys.exit(f"First-run kit build failed. {error}")
