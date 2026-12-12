"""Offline tests. Use generated PE headers and replace the Windows toolchain."""

from contextlib import redirect_stdout
from hashlib import sha256
from io import StringIO
import os
from pathlib import Path
import struct
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import patch

import stage
from packages import HOST, LAPTOP, LEGACY_HOST, LEGACY_LAPTOP


HEADERS = b"8664 machine (x64)\r\n  3 subsystem (Windows CUI)\r\n"
COMMON = {"stream-io-first-run.exe", "stream-io-setup-window.exe"}
EXPECTED = {
    "host": COMMON | {"stream-io-pair.exe", "stream-io-host.exe", "video-encode.exe"},
    "laptop": COMMON | {"stream-io-laptop-shell.exe", "video-decode.exe"},
}
MOTION = {
    "STREAM_IO_WINDOW_SHA256": "stream-io-setup-window.exe",
    "STREAM_IO_ENCODE_SHA256": "video-encode.exe",
    "STREAM_IO_DECODE_SHA256": "video-decode.exe",
}


def image(name):
    data = bytearray(512)
    data[:2] = b"MZ"
    struct.pack_into("<I", data, 60, 64)
    data[64:70] = b"PE\0\0\x64\x86"
    struct.pack_into("<HHH", data, 84, 240, 2, 0x20B)
    console = name.startswith("video-") or name == "stream-io-host.exe"
    struct.pack_into("<H", data, 88 + 68, 3 if console else 2)
    if name == "video-decode.exe":
        data.extend(b"--live-synthetic <index>")
    if name == "stream-io-first-run.exe":
        for program in MOTION.values():
            data.extend(sha256(image(program)).hexdigest().encode())
    return bytes(data) + name.encode()


def fake_build(work):
    rust = work / "target" / stage.TARGET / "release"
    rust.mkdir(parents=True)
    (work / "decode").mkdir()
    for name in set.union(*EXPECTED.values()):
        root = {"video-encode.exe": work, "video-decode.exe": work / "decode"}.get(name, rust)
        (root / name).write_bytes(image(name))
    for extra in ("video-share.exe", "video-share-1440.exe", "video-decode-1440.exe",
                  *(f"video-{kind}-{height}-120.exe" for height in (1440, 1600, 1800) for kind in ("share", "decode")),
                  "stream-io-share.exe", "fixture.exe", "key.der", "profile"):
        (rust / extra).write_bytes(b"excluded")


class FirstRunKit(unittest.TestCase):
    def setUp(self):
        self.root = Path(self.enterContext(TemporaryDirectory()))
        self.output = self.root / "private kits"
        self.log = self.enterContext(redirect_stdout(StringIO()))
        self.crates = {"host": HOST, "client": f"{LAPTOP}/src-tauri"}

    def checkout(self, host=HOST, app=LAPTOP):
        source = Path(self.enterContext(TemporaryDirectory()))
        self.enterContext(patch.object(stage, "ROOT", source))
        stage.git(source, "init", "-q")
        self.crates = {"host": host, "client": f"{app}/src-tauri"}
        for path in self.sources():
            path = source / path
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes(b"fixture")
        (source / ".gitignore").write_bytes(b"ignored\n")
        (source / app / "ignored").write_bytes(b"stale")
        stage.git(source, "add", ".")
        stage.git(source, "-c", "user.name=Test", "-c", "user.email=test@example.invalid",
                  "-c", "commit.gpgsign=false", "commit", "-q", "-m", "synthetic")
        return stage.git(source, "rev-parse", "HEAD").decode().strip()

    def sources(self):
        return {f"{path}/Cargo.toml" for path in self.crates.values()} | {f"{stage.VIDEO}/tracked"}

    def assemble(self, builder=fake_build, headers=HEADERS):
        def verify_sources(work, crates):
            self.assertEqual(crates, self.crates)
            self.assertEqual({p.relative_to(work).as_posix() for p in work.rglob("*") if p.is_file()},
                             self.sources())
            builder(work)

        with patch.object(stage, "build", side_effect=verify_sources), patch("stage.subprocess") as windows:
            windows.check_output.return_value = headers
            stage.stage(self.output)

    def test_exact_roles_and_independent_digest_inventory(self):
        revision = self.checkout()
        self.assemble()
        self.assertEqual({p.name for p in self.output.iterdir()}, {"host", "laptop", "INVENTORY.txt"})
        expected = set()
        for role, names in EXPECTED.items():
            folder = self.output / role
            self.assertEqual({p.name for p in folder.iterdir()}, names)
            for name in names:
                data = (folder / name).read_bytes()
                self.assertEqual(data, image(name))
                expected.add(f"{sha256(data).hexdigest()}  {role}/{name}")
        inventory = (self.output / "INVENTORY.txt").read_bytes()
        lines = inventory.decode().splitlines()
        self.assertEqual(lines[:3], [f"Source {revision}", "Target x86_64-pc-windows-msvc", "SHA-256"])
        self.assertCountEqual(lines[3:], expected)
        self.assertIn(sha256(inventory).hexdigest(), self.log.getvalue())

    def test_archive_uses_the_historical_layouts(self):
        for app in (LEGACY_LAPTOP, LAPTOP):
            with self.subTest(app=app):
                revision = self.checkout(LEGACY_HOST, app)
                self.output = self.root / revision
                self.assemble()
                self.assertIn(f"Source {revision}\n", (self.output / "INVENTORY.txt").read_text())

    def test_never_reuse_a_destination_or_build_dirty_source(self):
        self.output.mkdir()
        with patch.object(stage, "git", return_value=b" M changed") as git:
            with self.assertRaisesRegex(ValueError, "new destination"):
                stage.stage(self.output)
            git.assert_not_called()
            with self.assertRaisesRegex(ValueError, "clean checkout"):
                stage.stage(self.root / "new")
        self.assertEqual(list(self.output.iterdir()), [])

    def test_failures_leave_neither_role(self):
        self.checkout()

        def malformed(work):
            fake_build(work)
            (work / "target" / stage.TARGET / "release" / "stream-io-first-run.exe").write_bytes(b"x")

        with self.assertRaisesRegex(ValueError, "DOS header"):
            self.assemble(malformed)
        with self.assertRaisesRegex(ValueError, "regular file"):
            self.assemble(lambda work: None)
        with self.assertRaisesRegex(ValueError, "console codec"):
            self.assemble(headers=b"14C machine (x86)")
        self.assertEqual(list(self.root.iterdir()), [])

    def test_reject_stale_first_run_pins_in_either_role(self):
        self.checkout()
        for name in MOTION.values():
            def changed(work):
                fake_build(work)
                stage.program_path(work, name).write_bytes(image(name) + b"changed")

            with self.subTest(name=name), self.assertRaisesRegex(ValueError, "Missing First Run pin"):
                self.assemble(changed)
            self.assertFalse(self.output.exists())

    def test_reject_desktop_decoders_in_private_kit(self):
        self.checkout()
        for marker in (b"--live-display <index>", b"--live-display-session <index>"):
            def hardware(work):
                fake_build(work)
                (work / "decode/video-decode.exe").write_bytes(image("video-decode.exe") + marker)

            with self.subTest(marker=marker), self.assertRaisesRegex(ValueError, "synthetic-only"):
                self.assemble(hardware)
            self.assertFalse(self.output.exists())

    def test_offline_build_only_requested_programs(self):
        ui = self.root / LAPTOP
        ui.mkdir(parents=True)
        (ui / "package.json").write_text('{"engines":{"node":"24","npm":"11"}}')
        fake_build(self.root)
        desktop = {"STREAM_IO_HOME_ENCODE_SHA256", "STREAM_IO_SHARE_SHA256", "STREAM_IO_SHARE_DECODE_SHA256",
                   "STREAM_IO_SHARE_1440_SHA256", "STREAM_IO_SHARE_DECODE_1440_SHA256"}
        for height in (1440, 1600, 1800):
            desktop.update({f"STREAM_IO_SHARE_{height}_120_SHA256", f"STREAM_IO_SHARE_DECODE_{height}_120_SHA256"})
        with patch.dict(os.environ, {key: "stale" for key in MOTION.keys() | desktop}), \
                patch("stage.subprocess.check_output", side_effect=[b"rustc 1.100.1 (test)", b"v24", b"11"]), \
                patch("stage.subprocess.run") as run:
            stage.build(self.root, self.crates)
        commands = [call.args[0] for call in run.call_args_list]
        self.assertEqual([cmd[:4] for cmd in commands[:3]], [("cmd.exe", "/d", "/c", "npm.cmd")] * 3)
        self.assertEqual([cmd[0] for cmd in commands[3:]], ["cargo"] * 2 + ["cmd.exe", "cl.exe", "cargo", "cargo"])
        self.assertFalse(any(arg.startswith(("decode-", "/DSTREAM_IO_DESKTOP_"))
                             for cmd in commands for arg in cmd if isinstance(arg, str)))
        self.assertIn("--offline", commands[0])
        self.assertIn("--ignore-scripts", commands[0])
        self.assertEqual([cmd[-1] for cmd in commands[1:3]], ["build:native", "build:setup"])
        bins = {}
        for cmd in commands:
            if cmd[0] != "cargo":
                continue
            self.assertEqual(cmd[1:6], ("build", "--frozen", "--release", "--target", stage.TARGET))
            self.assertIn("--no-default-features", cmd)
            feature = cmd[cmd.index("--features") + 1] if "--features" in cmd else None
            bins.update({cmd[i + 1]: feature for i, flag in enumerate(cmd) if flag == "--bin"})
        self.assertEqual(bins, {"stream-io-host": None, "stream-io-pair": None,
                                "stream-io-first-run": "live-test", "stream-io-laptop-shell": "native-session",
                                "stream-io-setup-window": "setup-window"})
        self.assertIn(r"prototypes\windows-video\decode\build_target.cmd", commands[-4])
        self.assertEqual(run.call_args_list[-4].kwargs["env"]["STREAM_IO_SYNTHETIC_KIT"], "1")
        self.assertIn(self.root / stage.VIDEO / "encode/main.cpp", commands[-3])
        self.assertEqual(commands[-2][-1], "stream-io-setup-window")
        self.assertTrue(all(desktop.isdisjoint(call.kwargs["env"]) for call in run.call_args_list))
        self.assertEqual(commands[-1][-1], "stream-io-first-run")
        for call in run.call_args_list[:-1]:
            self.assertTrue(MOTION.keys().isdisjoint(call.kwargs["env"]))
        for key, name in MOTION.items():
            self.assertEqual(run.call_args_list[-1].kwargs["env"][key], sha256(image(name)).hexdigest())
        self.assertTrue(all(call.kwargs["check"] for call in run.call_args_list))


if __name__ == "__main__":
    unittest.main()
