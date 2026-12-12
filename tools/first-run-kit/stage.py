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
from packages import MAX_BYTES, TARGET, check_executable, digest, git, require, source_crates


VIDEO = "prototypes/windows-video"
COMMON = ("stream-io-first-run.exe", "stream-io-setup-window.exe")
KITS = {
    "host": (*COMMON, "stream-io-pair.exe", "stream-io-host.exe", "video-encode.exe"),
    "laptop": (*COMMON, "stream-io-laptop-shell.exe", "video-decode.exe"),
}
MOTION_PINS = {
    "STREAM_IO_WINDOW_SHA256": "stream-io-setup-window.exe",
    "STREAM_IO_ENCODE_SHA256": "video-encode.exe",
    "STREAM_IO_DECODE_SHA256": "video-decode.exe",
}
DESKTOP_120_HEIGHTS = (1440, 1600, 1800)
DESKTOP_PINS = {
    "STREAM_IO_HOME_ENCODE_SHA256": "video-encode.exe",
    "STREAM_IO_SHARE_SHA256": "video-share.exe",
    "STREAM_IO_SHARE_DECODE_SHA256": "video-decode.exe",
    "STREAM_IO_SHARE_1440_SHA256": "video-share-1440.exe",
    "STREAM_IO_SHARE_DECODE_1440_SHA256": "video-decode-1440.exe",
}
CODECS = {
    "video-encode.exe": Path("video-encode.exe"),
    "video-share.exe": Path("video-share.exe"),
    "video-share-1440.exe": Path("video-share-1440.exe"),
    "video-decode.exe": Path("decode/video-decode.exe"),
    "video-decode-1440.exe": Path("decode-1440/video-decode-1440.exe"),
}
for height in DESKTOP_120_HEIGHTS:
    encoder = f"video-share-{height}-120.exe"
    decoder = f"video-decode-{height}-120.exe"
    DESKTOP_PINS[f"STREAM_IO_SHARE_{height}_120_SHA256"] = encoder
    DESKTOP_PINS[f"STREAM_IO_SHARE_DECODE_{height}_120_SHA256"] = decoder
    CODECS[encoder] = Path(encoder)
    CODECS[decoder] = Path(f"decode-{height}-120") / decoder


def program_path(work, name):
    return work / CODECS.get(name, Path("target") / TARGET / "release" / name)


def read_program(path):
    require(path.is_file() and not path.is_symlink() and 0 < path.stat().st_size <= MAX_BYTES,
            f"Expected a bounded regular file for {path.name}")
    return path.read_bytes()


def verify_motion_pins(folder, role, hashes):
    """Check that the packaged First Run contains the pins for this role's actual payload."""
    first_run = read_program(folder / "stream-io-first-run.exe")
    for name in MOTION_PINS.values():
        if name in KITS[role]:
            require(hashes[name].encode("ascii") in first_run, f"Missing First Run pin for {name}")


def build_environment(*, synthetic_kit):
    env = os.environ.copy()
    for key in ("CL", "_CL_", "LINK", "_LINK_", "TAURI_CONFIG", "RUSTFLAGS",
                "STREAM_IO_SYNTHETIC_KIT", *MOTION_PINS, *DESKTOP_PINS):
        env.pop(key, None)
    env.update(RUSTUP_TOOLCHAIN="1.100.1-" + TARGET, RUSTUP_AUTO_INSTALL="0",
               CARGO_ENCODED_RUSTFLAGS="", NPM_CONFIG_OFFLINE="true")
    if synthetic_kit:
        env["STREAM_IO_SYNTHETIC_KIT"] = "1"
    return env


def build(work, crates):
    build_programs(work, crates, build_environment(synthetic_kit=True))


def build_programs(work, crates, env, *, desktop=False):
    """Work contains only tracked sources extracted from the selected commit."""

    def run(cwd, *args, build_env=env):
        subprocess.run(args, cwd=cwd, env=build_env, check=True)

    def version(*program):
        return subprocess.check_output([*program, "--version"], cwd=work, env=env).decode().strip()

    require(version("rustc").startswith("rustc 1.100.1 "), "Expected Rust 1.100.1")
    ui = (work / crates["client"]).parent
    engines = json.loads((ui / "package.json").read_bytes())["engines"]
    npm = ("cmd.exe", "/d", "/c", "npm.cmd")
    require(version("node.exe") == "v" + engines["node"] and version(*npm) == engines["npm"],
            "Use the pinned Node and npm versions")
    run(ui, *npm, "ci", "--offline", "--ignore-scripts", "--no-audit", "--no-fund")
    run(ui, *npm, "run", "build:native")
    run(ui, *npm, "run", "build:setup")

    target = work / "target"

    def cargo(crate, *args, build_env=env):
        run(work / crates[crate], "cargo", "build", "--frozen", "--release", "--target", TARGET,
            "--target-dir", target, "--no-default-features", *args, build_env=build_env)

    cargo("host", "--bin", "stream-io-pair", "--bin", "stream-io-host")
    cargo("client", "--features", "native-session", "--bin", "stream-io-laptop-shell")

    # STREAM_IO_SYNTHETIC_KIT keeps display modes out of the private kit.
    run(work, "cmd.exe", "/d", "/c", r"prototypes\windows-video\decode\build_target.cmd", "decode")
    src = work / VIDEO
    run(work, "cl.exe", "/nologo", "/Bv", "/std:c++17", "/utf-8", "/EHsc", "/O2", "/MT",
        "/W4", "/WX", "/DUNICODE", "/D_UNICODE", "/D_WIN32_WINNT=0x0A00", "/Fevideo-encode.exe",
        src / "encode/main.cpp", src / "conversion/synthetic_nv12.cpp", src / "pattern/pattern.cpp",
        "/link", "/MACHINE:X64", "d3d11.lib", "dxgi.lib", "dxguid.lib", "mfplat.lib",
        "mfuuid.lib", "ole32.lib")

    # Pin all motion and desktop helpers in the hardware home window
    # before First Run pins that window and its own motion helpers.
    window_env = env
    if desktop:
        require("STREAM_IO_SYNTHETIC_KIT" not in env, "Desktop requires the hardware decoders")
        pins = {key: digest(read_program(program_path(work, name))).upper()
                for key, name in DESKTOP_PINS.items()}
        require(len(set(pins.values())) == len(pins), "Expected distinct hardware codecs")
        window_env = env | pins
    cargo("client", "--features", "setup-window", "--bin", "stream-io-setup-window", build_env=window_env)

    # Pin only this build's helpers. The private and hardware decoder builds differ.
    pins = {key: digest(read_program(program_path(work, name))) for key, name in MOTION_PINS.items()}
    cargo("host", "--features", "live-test", "--bin", "stream-io-first-run", build_env=env | pins)


def assemble(work, revision):
    """Copy by exact name and verify the final bytes before exposing either kit."""
    output = work / "kits"
    output.mkdir()
    lines = [f"Source {revision}", f"Target {TARGET}", "SHA-256"]
    for role, names in KITS.items():
        folder = output / role
        folder.mkdir()
        hashes = {}
        for name in names:
            path = program_path(work, name)
            data = read_program(path)
            if name == "video-decode.exe":
                require(b"--live-synthetic " in data and b"--live-display " not in data
                        and b"--live-display-session " not in data, "Expected synthetic-only decoder")
            if name in CODECS:
                headers = subprocess.check_output(["dumpbin.exe", "/headers", path])
                require(re.search(rb"(?im)^\s*8664 machine \(x64\)", headers)
                        and re.search(rb"(?im)^\s*3 subsystem \(Windows CUI\)", headers),
                        f"Expected an x64 console codec for {name}")
            else:
                check_executable(name, data)
            copy = folder / name
            copy.write_bytes(data)
            require(copy.read_bytes() == data, f"Copy failed for {name}")
            hashes[name] = digest(data)
            lines.append(f"{hashes[name]}  {role}/{name}")
        verify_motion_pins(folder, role, hashes)
    inventory = ("\n".join(lines) + "\n").encode()
    (output / "INVENTORY.txt").write_bytes(inventory)
    return output, inventory


def stage(destination):
    require(not os.path.lexists(destination), "Choose a new destination")
    require(not git(ROOT, "status", "--porcelain"), "Use a clean checkout")
    revision = git(ROOT, "rev-parse", "HEAD").decode().strip()
    crates = source_crates(ROOT, revision)
    ui = Path(crates["client"]).parent.as_posix()
    print(f"Building private kits at {revision}", flush=True)
    with TemporaryDirectory(dir=destination.parent) as temp:
        work = Path(temp)
        sources = git(ROOT, "archive", "--format=zip", revision, "--", crates["host"], ui, VIDEO)
        with ZipFile(BytesIO(sources)) as archive:
            archive.extractall(work)
        build(work, crates)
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
