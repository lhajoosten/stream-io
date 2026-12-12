"""Portable preview format shared by the read-only builder and publisher."""

from dataclasses import dataclass
from hashlib import sha256
from io import BytesIO
import json
import os
from pathlib import Path
import struct
import subprocess
from zipfile import ZIP_STORED, ZipFile, ZipInfo


REPOSITORY = "lhajoosten/stream-io"
TARGET = "x86_64-pc-windows-msvc"
LAPTOP = "apps/laptop"
LEGACY_LAPTOP = "prototypes/laptop-client-ui"
HOST = "crates/session"
LEGACY_HOST = "prototypes/lan-video-contract/native-session"
PROGRAMS = {
    "host": ("stream-io-host.exe", "stream-io-pair.exe"),
    "client": ("stream-io-laptop-shell.exe",),
}
CHECKSUMS = "SHA256SUMS.txt"
MAX_BYTES = 128 * 1024 * 1024


def require(condition, reason):
    if not condition:
        raise ValueError(reason)


def digest(data):
    return sha256(data).hexdigest()


def git(root, *args):
    return subprocess.check_output(["git", *args], cwd=root)


def tracked_files(root, revision, paths):
    entries = git(root, "ls-tree", "-z", revision, "--", *paths).split(b"\0")
    return {entry.split(b"\t", 1)[1].decode() for entry in entries
            if entry.startswith((b"100644 blob ", b"100755 blob "))}


def laptop_inputs(root, revision):
    """Resolve the laptop app and its native page builder in the selected Git tree."""
    layouts = (LAPTOP, LEGACY_LAPTOP)
    paths = [f"{app}/{file}" for app in layouts
             for file in ("src-tauri/Cargo.toml", "vite.native.config.ts")]
    tracked = tracked_files(root, revision, paths)
    apps = [app for app in layouts if f"{app}/src-tauri/Cargo.toml" in tracked]
    require(len(apps) == 1, "Expected one tracked laptop app in the selected source")
    app, = apps
    return app, f"{app}/vite.native.config.ts" in tracked


def source_crates(root, revision):
    """Resolve the role manifests in the selected Git tree."""
    layouts = (HOST, LEGACY_HOST)
    paths = [f"{host}/Cargo.toml" for host in layouts]
    tracked = tracked_files(root, revision, paths)
    hosts = [host for host in layouts if f"{host}/Cargo.toml" in tracked]
    require(len(hosts) == 1, "Expected one tracked host crate in the selected source")
    host, = hosts
    laptop, _ = laptop_inputs(root, revision)
    return {"host": host, "client": f"{laptop}/src-tauri"}


@dataclass(frozen=True)
class Preview:
    tag: str
    revision: str
    tools: str
    run: str
    license: bytes
    locks: dict
    crates: dict

    @classmethod
    def from_source(cls, root):
        revision = os.environ["SOURCE_SHA"]
        crates = source_crates(root, revision)

        def blob(path):
            return git(root, "show", f"{revision}:{path}")

        return cls(
            os.environ["TAG"], revision, os.environ["GITHUB_SHA"], os.environ["GITHUB_RUN_ID"],
            blob("LICENSE.md"),
            {role: digest(blob(f"{path}/Cargo.lock")) for role, path in crates.items()},
            crates,
        )

    def filename(self, role):
        return f"stream-io-{role}-preview-{self.tag}-windows-x64.zip"

    def instructions(self, role):
        label = "Gaming PC host" if role == "host" else "Laptop client"
        return f"""Stream I/O | {label} | {self.tag} | unsigned Windows x64 preview

Test a connection only. No video, audio, input, discovery or automatic setup.
Use matching host and client builds from {self.revision}.
Check the ZIP against SHA256SUMS.txt and the trusted build record. After
extracting to a new folder, compare executable hashes with BUILD.json.
Run as an ordinary user only where unsigned software is allowed. Stop on
any mismatch or policy warning. The laptop requires Evergreen WebView2.

Before launch, obtain owner approval for both devices and the private LAN.
These ZIPs require an existing pair approved on both devices. They do not
include First Run. For a new pair, use First Run from the same reviewed
revision on both devices. Confirm "Paired here" on each before testing.
Follow the access, recovery and revocation instructions for this build at
https://github.com/{REPOSITORY}/blob/{self.revision}/{self.crates["host"]}/WINDOWS-LAB.md
Keep each owner-only NTFS profile on its own device. Never share keys or
profiles. Stop if the guide is unavailable or either approval is missing.

1. On the gaming PC, open stream-io-pair.exe. Check for "Approval saved
   here". Choose No to keep the pairing and review local setup.
2. On the laptop, open stream-io-laptop-shell.exe. Choose
   Native session (no media) > Refresh local pairing.
   The menu shows "PC availability unchecked" even after local approval.
   Rename this PC changes only the local display name.
   If approval is missing, stop and use Pairing instructions and recovery.
3. On the gaming PC, open stream-io-host.exe. It starts idle. Choose
   Wait for laptop. Within 60 seconds choose Connect to paired gaming PC
   on the laptop. For another attempt, reopen the host and choose
   Wait for laptop again.
4. Choose Disconnect on the laptop to end the test or Stop on the PC to
   interrupt it. The session expires after two minutes. Disconnecting
   and removing the extracted files both preserve approval.

To remove the PC, disconnect first and wait for all laptop sessions to end.
Choose Forget this PC in the laptop menu. No is the default and keeps the
pairing. Yes revokes approval on this laptop only and clears the local name.
To revoke on the gaming PC, reopen stream-io-pair.exe. From "Approval saved
here", choose Yes to review revocation and confirm separately. To pair again,
revoke on both devices and use First Run with a fresh code on both.
Never clear a profile for recovery.

See LICENSE.md from the source revision for the original project code and
documentation. These terms exclude Stream I/O brand assets (including logos,
wordmark and app icon), trailer and poster. No trademark rights are granted.
Third-party material retains its own terms. See THIRD-PARTY-NOTICES.txt.
""".encode()

    def files(self, role, binaries, notices):
        require(set(binaries) == set(PROGRAMS[role]), "Unexpected executable inventory")
        for name, data in binaries.items():
            check_executable(name, data)
        require(notices.startswith(b"Third-party notices\n") and b"rustls " in notices,
                "Missing dependency notices")
        manifest = {
            "role": role, "tag": self.tag, "source": self.revision, "workflow": self.tools,
            "run": f"https://github.com/{REPOSITORY}/actions/runs/{self.run}",
            "target": TARGET, "profile": "release", "signed": False, "media": False,
            "toolchain": "Rust 1.100.1, MSVC 14.44, Windows SDK 10.0.26100.0",
            "default_features": False,
            "features": ["native-session"] if role == "client" else [],
            "cargo_lock_sha256": self.locks[role],
            "executable_sha256": {name: digest(data) for name, data in binaries.items()},
            "notices_sha256": digest(notices),
        }
        return {
            **binaries, "README.txt": self.instructions(role), "LICENSE.md": self.license,
            "THIRD-PARTY-NOTICES.txt": notices,
            "BUILD.json": (json.dumps(manifest, indent=2, sort_keys=True) + "\n").encode(),
        }


def check_executable(name, data, *, console=False):
    # PE32+ optional header offsets 68 (subsystem) and 112 + 4 * 8 (certificate table).
    require(len(data) >= 64 and data[:2] == b"MZ", f"Missing DOS header in {name}")
    pe = struct.unpack_from("<I", data, 60)[0]
    opt = pe + 24
    require(pe >= 64 and len(data) >= opt + 240 and data[pe:pe + 6] == b"PE\0\0\x64\x86",
            f"Expected AMD64 PE in {name}")
    header_size, flags, magic = struct.unpack_from("<HHH", data, opt - 4)
    require(header_size == 240 and flags & 2 and not flags & 0x2000 and magic == 0x20B,
            f"Expected PE32+ executable in {name}")
    expected = 3 if console or name == "stream-io-host.exe" else 2
    require(struct.unpack_from("<H", data, opt + 68)[0] == expected, f"Wrong subsystem in {name}")
    require(data[opt + 144:opt + 152] == bytes(8), f"Unexpected certificate in {name}")


def archive(files):
    # Fixed ordering, timestamp and stored bytes also let us reject any extra ZIP metadata.
    buffer = BytesIO()
    with ZipFile(buffer, "w") as output:
        for name, data in sorted(files.items()):
            entry = ZipInfo(name, (2000, 1, 1, 0, 0, 0))
            entry.create_system = 3
            entry.external_attr = 0o100644 << 16
            output.writestr(entry, data)
    return buffer.getvalue()


def checksums(assets):
    return "".join(f"{digest(data)}  {name}\n" for name, data in assets.items()).encode()


def verify(preview, folder: Path, expected_digest):
    """Read back complete archives without extracting or executing any payload."""
    names = {role: preview.filename(role) for role in PROGRAMS}
    require({p.name for p in folder.iterdir()} == {*names.values(), CHECKSUMS},
            "Unexpected download inventory")
    for path in folder.iterdir():
        require(path.is_file() and not path.is_symlink() and 0 < path.stat().st_size <= MAX_BYTES,
                "Expected bounded regular files")
    sums = (folder / CHECKSUMS).read_bytes()
    require(digest(sums) == expected_digest, "Checksum file differs from build")
    assets = {name: (folder / name).read_bytes() for name in names.values()}
    require(checksums(assets) == sums, "Download checksum mismatch")
    for role, filename in names.items():
        data = assets[filename]
        with ZipFile(BytesIO(data)) as package:
            allowed = [*PROGRAMS[role], "README.txt", "LICENSE.md", "BUILD.json",
                       "THIRD-PARTY-NOTICES.txt"]
            require(sorted(package.namelist()) == sorted(allowed), "Unexpected ZIP inventory")
            require(all(i.compress_type == ZIP_STORED and i.file_size <= MAX_BYTES
                        for i in package.infolist()), "Unexpected ZIP encoding")
            binaries = {name: package.read(name) for name in PROGRAMS[role]}
            files = preview.files(role, binaries, package.read("THIRD-PARTY-NOTICES.txt"))
            require(archive(files) == data, "ZIP bytes, provenance or payload hash mismatch")
    return {**assets, CHECKSUMS: sums}
