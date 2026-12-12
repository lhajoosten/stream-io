"""Build two passive Windows installers from one clean commit, offline."""

from io import BytesIO
import os
from pathlib import Path
import re
import subprocess
import sys
from tempfile import TemporaryDirectory
from zipfile import ZipFile

ROOT = Path(__file__).resolve().parents[2]
TOOLS = "tools/windows-hardware"
sys.path.insert(0, str(ROOT / "tools/first-run-kit"))
import stage
from packages import CHECKSUMS, MAX_BYTES, TARGET, check_executable, checksums, digest, git, require, source_crates

sys.path.insert(0, str(ROOT / TOOLS))

AUDIO = "prototypes/windows-audio"
INPUT = "prototypes/windows-input"
PROBE = "prototypes/windows-api-probe/windows_preflight.cpp"
ROUTING = "prototypes/windows-dxgi-capture/main.cpp"
SETUP_INPUTS = ("installer.iss", "icon.ico", "wizard.png", "mark.png")
LAUNCHER = "Stream-IO Uninstaller.exe"
DOCS = {
    "Start-Here.txt": f"{TOOLS}/Start-Here.txt",
    "Hardware-Test-Guide.txt": "docs/release/hardware-test-guide.md",
    "LICENSE.md": "LICENSE.md",
}
SOURCES = (stage.VIDEO, AUDIO, INPUT, PROBE, ROUTING, "prototypes/windows-dxgi-capture/host_routing.hpp",
           *DOCS.values(), *(f"{TOOLS}/{name}" for name in (*SETUP_INPUTS, "uninstall.cpp", "uninstall.rc")))
NOTICES = "THIRD-PARTY-NOTICES.txt"
INVENTORY = "INVENTORY.txt"

COMMON = ("stream-io-first-run.exe", "stream-io-setup-window.exe", "stream-io-live-test.exe",
          "stream-io-share.exe", "stream-io-audio-output.exe", "stream-io-input-fixture.exe",
          "windows_preflight.exe", LAUNCHER)
PROGRAMS = {
    "host": (*COMMON, "stream-io-pair.exe", "stream-io-host.exe", "video-encode.exe",
             "video-share.exe", "video-share-1440.exe", "dxgi-routing.exe",
             *(f"video-share-{height}-120.exe" for height in stage.DESKTOP_120_HEIGHTS)),
    "laptop": (*COMMON, "stream-io-laptop-shell.exe", "video-decode.exe", "video-decode-1440.exe",
               *(f"video-decode-{height}-120.exe" for height in stage.DESKTOP_120_HEIGHTS)),
}
GUI = {LAUNCHER, "stream-io-first-run.exe", "stream-io-setup-window.exe", "stream-io-pair.exe",
       "stream-io-laptop-shell.exe"}
INSTALLERS = {"host": "Stream-IO-Desktop.exe", "laptop": "Stream-IO-Laptop.exe"}


def build_launcher(directory, env=None):
    """Compile the same removal launcher for packaging and the disposable lifecycle test."""
    if env is None:
        env = stage.build_environment(synthetic_kit=False)

    def run(*args):
        subprocess.run(args, cwd=directory, env=env, check=True)

    run("rc.exe", "/nologo", "/fo", "uninstall.res", "uninstall.rc")
    run("cl.exe", "/nologo", "/std:c++17", "/utf-8", "/EHsc", "/O2", "/MT",
        "/W4", "/WX", "/DUNICODE", "/D_UNICODE", "/D_WIN32_WINNT=0x0A00", "/Feuninstall.exe",
        "uninstall.cpp", "uninstall.res", "/link", "/SUBSYSTEM:WINDOWS", "/MACHINE:X64",
        "/MANIFESTUAC:level='asInvoker' uiAccess='false'", "advapi32.lib", "user32.lib")


def build(work, crates):
    env = stage.build_environment(synthetic_kit=False)

    def run(cwd, *args):
        subprocess.run(args, cwd=cwd, env=env, check=True)

    src = work / stage.VIDEO
    profiles = {"1440": "/DSTREAM_IO_DESKTOP_1440=1"}
    for height in stage.DESKTOP_120_HEIGHTS:
        profiles[f"{height}-120"] = f"/DSTREAM_IO_DESKTOP_120={height}"

    def share(name, *flags):
        run(work, "cl.exe", "/nologo", "/Bv", "/std:c++17", "/utf-8", "/EHsc", "/O2", "/MT",
            "/W4", "/WX", "/DUNICODE", "/D_UNICODE", "/D_WIN32_WINNT=0x0A00", *flags, f"/Fe{name}",
            src / "encode/share.cpp", src / "conversion/synthetic_nv12.cpp", src / "pattern/pattern.cpp",
            "/link", "/MACHINE:X64", "d3d11.lib", "dxgi.lib", "dxguid.lib", "mfplat.lib",
            "mfuuid.lib", "ole32.lib", "user32.lib", "gdi32.lib", "dwmapi.lib")

    share("video-share.exe")
    for profile, flag in profiles.items():
        share(f"video-share-{profile}.exe", flag)
        run(work, "cmd.exe", "/d", "/c", r"prototypes\windows-video\decode\build_target.cmd",
            f"decode-{profile}", f"decode-{profile}")
    stage.build_programs(work, crates, env, desktop=True)

    cargo = ("cargo", "build", "--frozen", "--release", "--target", TARGET,
             "--target-dir", work / "target", "--no-default-features")
    run(work / crates["host"], *cargo, "--features", "live-test",
        "--bin", "stream-io-live-test", "--bin", "stream-io-share")
    run(work / AUDIO / "output", *cargo, "--bin", "stream-io-audio-output")
    run(work / INPUT, *cargo, "--bin", "stream-io-input-fixture")

    build_launcher(work / TOOLS, env)

    run(work, "cl.exe", "/nologo", "/Bv", "/std:c++20", "/EHsc", "/O2", "/MT", "/W4", "/WX",
        "/Fewindows_preflight.exe", work / PROBE, "/link", "/MACHINE:X64", "/VERSION:0.1",
        "dxgi.lib", "d3d11.lib", "mfplat.lib", "ole32.lib")
    run(work, "cl.exe", "/nologo", "/Bv", "/std:c++17", "/EHsc", "/O2", "/MT", "/W4", "/WX",
        "/DSTREAM_IO_ROUTING_ONLY", "/Fedxgi-routing.exe", work / ROUTING,
        "/link", "/MACHINE:X64", "dxgi.lib")


def read(path):
    require(path.is_file() and not path.is_symlink() and 0 < path.stat().st_size <= MAX_BYTES,
            f"Missing or invalid file {path.name}")
    return path.read_bytes()


def filename(role, tag):
    """Setup metadata and the inventory carry the tag. Each role keeps one filename."""
    require(role in INSTALLERS, "Unknown installer role")
    return INSTALLERS[role]


def inventory(revision, tag, hashes):
    lines = [f"Source {revision}", f"Tag {tag}", f"Target {TARGET}", "Unsigned hardware preview", "SHA-256"]
    for role, programs in PROGRAMS.items():
        names = {*programs, *DOCS, NOTICES}
        require(set(hashes[role]) == names, f"Unexpected {role} inventory")
        for name in sorted(names):
            lines.append(f"{hashes[role][name]}  {role}/{name}")
    return ("\n".join(lines) + "\n").encode("ascii")


def verify_pins(folder, role, hashes):
    stage.verify_motion_pins(folder, role, hashes)
    window = read(folder / "stream-io-setup-window.exe")
    for name in stage.DESKTOP_PINS.values():
        if name in PROGRAMS[role]:
            require(hashes[name].upper().encode("ascii") in window, f"Missing desktop pin for {name}")


def verify_codec(name, data):
    """Check compiled usage text without starting any media application."""
    if name == "video-encode.exe":
        require(b"--live-synthetic <index> --preset " in data, "Expected motion encoder")
    elif name == "video-share.exe":
        require(b"--list-share-displays" in data, "Missing desktop display inventory")
    elif name.startswith("video-share-"):
        require(all(command in data for command in
                    (name.encode("ascii"), b"--share-display-once", b"--share-display-session"))
                and b"--list-share-displays" not in data, f"Expected desktop encoder {name}")
    elif name.startswith("video-decode"):
        require(b"--live-display " in data and b"--live-display-session " in data,
                "Missing hardware decoder modes")
        if name.startswith("video-decode-"):
            require(name.encode("ascii") in data and b"--live-synthetic" not in data,
                    f"Expected desktop decoder {name}")
        else:
            require(b"--live-synthetic " in data, "Expected shared 1080p decoder")


def assemble(work, crates, revision, tag):
    from notices import iscc, notices

    docs = {name: read(work / path) for name, path in DOCS.items()}
    docs[NOTICES] = notices(work, crates)
    require(docs[NOTICES].startswith(b"Third-party notices\n") and b"rustls " in docs[NOTICES],
            "Missing third-party notices")
    native = {name: work / name for name in ("windows_preflight.exe", "dxgi-routing.exe")}
    native[LAUNCHER] = work / TOOLS / "uninstall.exe"
    hashes = {}
    for role, programs in PROGRAMS.items():
        folder = work / role
        folder.mkdir()
        hashes[role] = {}
        for name in (*programs, *docs):
            if name in programs:
                data = read(native.get(name, stage.program_path(work, name)))
                check_executable(name, data, console=name not in GUI)
                verify_codec(name, data)
                if name == "dxgi-routing.exe":
                    require(b"--check-host-routing" in data and b"scope=routing-only" in data
                            and b"--confirm-clean" not in data and b"D3D11CreateDevice" not in data,
                            "Expected metadata-only routing helper")
            else:
                data = docs[name]
            (folder / name).write_bytes(data)
            hashes[role][name] = digest(data)
        verify_pins(folder, role, hashes[role])

    output = work / "installers"
    output.mkdir()
    manifest = inventory(revision, tag, hashes)
    (output / INVENTORY).write_bytes(manifest)
    assets = {}
    for role, files in hashes.items():
        folder = work / role
        (folder / INVENTORY).write_bytes(manifest)
        payload = {**files, INVENTORY: digest(manifest)}
        entries = []
        for name, expected in sorted(payload.items()):
            require(digest(read(folder / name)) == expected, f"Staging mismatch in {name}")
            entries.append(f'Source: "{name}"; DestDir: "{{app}}"; Flags: ignoreversion\n')
        (folder / "payload.iss").write_bytes("".join(entries).encode("ascii"))
        for name in SETUP_INPUTS:
            (folder / name).write_bytes(read(work / TOOLS / name))
        subprocess.run([iscc(), f"/DKitRole={role.title()}", f"/DKitTag={tag}",
                        f"/O{output}", "installer.iss"], cwd=folder, check=True)
        name = filename(role, tag)
        assets[name] = read(output / name)
        require(assets[name].startswith(b"MZ"), f"Invalid installer {name}")

    require({p.name for p in output.iterdir()} == {*assets, INVENTORY}, "Unexpected installer files")
    require(read(output / INVENTORY) == manifest, "Changed inventory")
    for name, data in assets.items():
        require(read(output / name) == data, f"Changed installer {name}")
    sums = checksums(assets)
    (output / CHECKSUMS).write_bytes(sums)
    print(manifest.decode(), end="")
    print(sums.decode(), end="")
    print(f"{digest(manifest)}  {INVENTORY}\n{digest(sums)}  {CHECKSUMS}")
    return output


def package(destination, tag):
    require(not os.path.lexists(destination), "Choose a new destination")
    require(not git(ROOT, "status", "--porcelain"), "Use a clean checkout")
    revision = git(ROOT, "rev-parse", "HEAD").decode().strip()
    require(re.fullmatch("[0-9a-f]{40}", revision), "Expected a full commit SHA")
    number = r"(?:0|[1-9][0-9]*)"
    release = len(tag) <= 64 and re.fullmatch(rf"v{number}\.{number}\.{number}", tag)
    require(release or tag in ("v0.4.0-rc.9", f"hardware-preview-{revision[:12]}"),
            "Invalid release tag or mismatched preview")
    crates = source_crates(ROOT, revision)
    ui = Path(crates["client"]).parent.as_posix()
    print(f"Building unsigned hardware preview {tag} at {revision}", flush=True)
    with TemporaryDirectory(dir=destination.parent) as temp:
        work = Path(temp)
        sources = git(ROOT, "archive", "--format=zip", revision, "--", crates["host"], ui, *SOURCES)
        with ZipFile(BytesIO(sources)) as archive:
            archive.extractall(work)
        build(work, crates)
        output = assemble(work, crates, revision, tag)
        require(git(ROOT, "rev-parse", "HEAD").decode().strip() == revision
                and not git(ROOT, "status", "--porcelain"), "Checkout changed during build")
        output.rename(destination)


if __name__ == "__main__":
    try:
        require(len(sys.argv) == 3, "Usage: build.py <new local directory> <tag>")
        destination = Path(sys.argv[1])
        stage.check_destination(destination)
        package(destination, sys.argv[2])
    except (ValueError, OSError, subprocess.CalledProcessError) as error:
        sys.exit(f"Hardware installer build failed. {error}")
