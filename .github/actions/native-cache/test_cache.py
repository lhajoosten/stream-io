"""Offline checks for the Cargo dependency archive boundary."""

import os
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

import cache


class NativeCache(unittest.TestCase):
    def setUp(self):
        self.temp = Path(self.enterContext(tempfile.TemporaryDirectory()))
        self.build = self.temp / "ci-build"
        self.archive = self.temp / "ci-crates"
        self.env = self.temp / "environment"
        self.enterContext(patch.dict(os.environ, {
            "RUNNER_TEMP": str(self.temp),
            "GITHUB_WORKSPACE": str(self.temp),
            "GITHUB_ENV": str(self.env),
            "SAVE_KEY": "test-key",
            "LOCK_FILES": "Cargo.lock\nother.lock\n",
        }))
        (self.temp / "Cargo.lock").write_text(f"""
[[package]]
name = "stream-io-native-session"
[[package]]
name = "ring"
source = "{cache.CRATES_IO}"
[[package]]
name = "duplicate"
source = "{cache.CRATES_IO}"
""")
        (self.temp / "other.lock").write_text(f"""
[[package]]
name = "duplicate"
[[package]]
name = "tauri"
source = "{cache.CRATES_IO}"
[[package]]
name = "private"
source = "git+https://example.invalid"
""")

    def invoke(self, mode):
        with patch("sys.argv", ["cache.py", mode]):
            cache.main()

    def populate(self, root, paths):
        for name in paths:
            path = root / name
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes(b"fixture")

    def test_only_registry_dependencies_are_saved_and_restored(self):
        selected = {
            "debug/build/ring/hash/out/libring.rlib",
            "x86_64-pc-windows-msvc/release/build/tauri/hash/fingerprint/lib-tauri",
        }
        excluded = {
            "release/build/stream-io-native-session/hash/out/stream-io-host.exe",
            "debug/build/duplicate/hash/out/library",
            "debug/build/private/hash/out/library",
            "debug/build/unknown/hash/out/library",
            "debug/incremental/ring/key",
            "release/profile/secret",
            "x86_64-pc-windows-msvc/release/stream-io-host.exe",
        }
        self.invoke("restore")
        self.assertIn(f"CARGO_BUILD_BUILD_DIR={self.build}\n", self.env.read_text())
        self.populate(self.build, selected | excluded)
        self.invoke("save")
        self.assertEqual({p.relative_to(self.archive).as_posix()
                          for p in self.archive.rglob("*") if p.is_file()}, selected)
        self.build.rename(self.temp / "old-build")
        self.populate(self.archive, excluded)
        self.invoke("restore")
        self.assertEqual({p.relative_to(self.build).as_posix()
                          for p in self.build.rglob("*") if p.is_file()}, selected)


if __name__ == "__main__":
    unittest.main()
