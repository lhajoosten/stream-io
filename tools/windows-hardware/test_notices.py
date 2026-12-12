"""Offline Windows notice rehearsal using disposable Cargo, npm and toolchain fixtures."""

from hashlib import sha256
import json
import os
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import patch

import notices
from packages import HOST, LAPTOP, LEGACY_HOST


def write(path, data):
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(data, encoding="utf-8")
    return path


class NoticeTests(unittest.TestCase):
    def setUp(self):
        self.work = Path(self.enterContext(TemporaryDirectory()))
        self.enterContext(patch.dict(os.environ, {"ProgramFiles(x86)": str(self.work)}))
        self.inno = write(self.work / "Inno Setup 6/license.txt", "Inno Setup License\n"
                          "Jordan Russell, Martijn Laan. Permission is granted. https://jrsoftware.org")
        self.rust = self.work / "rust"
        docs = self.rust / "share/doc/rust"
        self.html = write(docs / "COPYRIGHT-library.html",
                          "<html>Copyright notices for The Rust Standard Library\n"
                          "The Rust Project Developers\nOut-of-tree dependencies\n"
                          "<pre>Rust &amp; contributors</pre></html>")
        for name in ("Apache-2.0", "LLVM-exception", "MIT", "BSD-2-Clause", "ISC", "Unicode-3.0"):
            write(docs / "licenses" / (name + ".txt"), f"Rust license {name}")

        self.crates = {"host": HOST, "client": f"{LAPTOP}/src-tauri"}
        self.ui = self.work / LAPTOP
        lock = {"": {}}
        for name in ("react", "react-dom", "scheduler", "qrcode.react", "tailwindcss",
                     "rollup", "esbuild", "vite"):
            key = "node_modules/" + name
            pkg = dict(name=name, license="MIT", version="1.0.0")
            lock[key] = dict(pkg, dev=name in ("tailwindcss", "rollup", "esbuild", "vite"))
            write(self.ui / key / "package.json", json.dumps(pkg))
            filename = "LICENSE.md" if name in ("vite", "rollup", "esbuild") else "LICENSE"
            write(self.ui / key / filename, f"Original {name} text")
        self.lock = write(self.ui / "package-lock.json", json.dumps({"packages": lock}))
        write(self.ui / "node_modules/react/private.env", "excluded private fixture")

        self.cache = self.work / "registry"
        local = notices.LOCAL | {"stream-io-native-session": HOST,
                                 "stream-io-laptop-shell": self.crates["client"]}
        self.local = [dict(name=name, source=None, manifest_path=str(write(
            self.work / folder / "Cargo.toml", "fixture"))) for name, folder in local.items()]
        self.registry = [dict(name=name, source="registry+https://github.com/rust-lang/crates.io-index",
                              manifest_path=str(write(self.cache / name / "Cargo.toml", "fixture")),
                              license=license_id, version=version)
                         for name, version, license_id in [
                             ("ring", "0.17.14", "Apache-2.0 AND ISC"),
                             ("webview2-com-sys", "0.39.1", "MIT"),
                             ("selectors", "0.41.0", "MPL-2.0"),
                             ("option-ext", "0.2.0", "MPL-2.0")]]
        self.root = write(self.cache / "ring/LICENSE", "ring root license")
        for filename in ("src/polyfill/once_cell/LICENSE-APACHE",
                         "src/polyfill/once_cell/LICENSE-MIT", "third_party/fiat/LICENSE"):
            self.nested = write(self.cache / "ring" / filename, f"Text of {filename}")
        write(self.cache / "option-ext/LICENSE", "option-ext license")
        self.lib = write(self.cache / "webview2-com-sys/x64/WebView2LoaderStatic.lib", "fake loader")
        self.enterContext(patch.object(notices, "LOADER_SHA", sha256(self.lib.read_bytes()).hexdigest()))
        self.commands = self.enterContext(patch("notices.subprocess.check_output", side_effect=self.tool))

    def tool(self, args, *, cwd, env):
        if args == ["rustc", "--print", "sysroot"]:
            return str(self.rust).encode()
        self.assertEqual(args[:3], ["cargo", "metadata", "--frozen"])
        self.assertIn("--no-default-features", args)
        self.assertEqual(args[args.index("--filter-platform") + 1], "x86_64-pc-windows-msvc")
        self.assertEqual(env["RUSTUP_AUTO_INSTALL"], "0")
        packages = self.registry + self.local
        return json.dumps({"packages": packages}).encode()

    def pin_fixture(self):
        for key, text in (("CARGO_SHA", notices.cargo(self.work, self.crates, dict(RUSTUP_AUTO_INSTALL="0"))),
                          ("WEB_SHA", notices.web(self.ui))):
            self.enterContext(patch.object(notices, key, sha256(text.encode()).hexdigest()))
        self.commands.reset_mock()

    def test_exact_frozen_resolution_and_attribution(self):
        self.pin_fixture()
        data = notices.notices(self.work, self.crates)
        self.assertTrue(data.startswith(b"Third-party notices\n"))
        text = data.decode()
        self.assertEqual(text.count("ring root license"), 1)
        self.assertEqual([call.kwargs["cwd"].relative_to(self.work).as_posix()
                          for call in self.commands.call_args_list], [
                              HOST, self.crates["client"], "prototypes/windows-audio/output",
                              "prototypes/windows-input", "."])
        self.assertEqual(notices.LOCAL["stream-io-input-fixture"], "prototypes/windows-input")
        self.assertIn("live-test", self.commands.call_args_list[0].args[0])
        self.assertIn("native-session,setup-window", self.commands.call_args_list[1].args[0])
        for expected in ("app icon", "No trademark", "Original react-dom text", "Original scheduler text",
                         "Original tailwindcss text", "Project Nayuki", "Rust & contributors",
                         "Rust license LLVM-exception", "Inno Setup License", "Microsoft Corporation",
                         "Antlr3.Runtime", "webview2-rs-MIT.txt", "Microsoft C++ Standard Library",
                         "curve25519-dalek-4.1.3", "Portions Copyright 2017 Brian Smith",
                         "Text of third_party/fiat/LICENSE", "Text of src/polyfill/once_cell/LICENSE-MIT",
                         "crates/selectors/0.41.0/download", "crates/option-ext/0.2.0/download"):
            self.assertIn(expected, text)
        for excluded in ("excluded private fixture", "fake loader", str(self.work)):
            self.assertNotIn(excluded, text)
        self.registry.reverse()
        self.assertEqual(notices.notices(self.work, self.crates), data)

    def test_reject_unknown_sources(self):
        self.local[0]["name"] = "unexpected-path"
        with self.assertRaisesRegex(ValueError, "Unknown path"):
            notices.notices(self.work, self.crates)
        self.local.pop(0)
        with self.assertRaisesRegex(ValueError, "Incomplete local"):
            notices.notices(self.work, self.crates)

    def test_reject_local_package_at_unselected_host_path(self):
        host = next(package for package in self.local if package["name"] == "stream-io-native-session")
        host["manifest_path"] = str(write(self.work / LEGACY_HOST / "Cargo.toml", "wrong location"))
        with self.assertRaisesRegex(ValueError, "Unknown path dependency"):
            notices.notices(self.work, self.crates)

    def test_reject_other_registry_or_new_supplement_version(self):
        self.registry[1]["version"] = "0.39.2"
        with self.assertRaisesRegex(ValueError, "missing license"):
            notices.notices(self.work, self.crates)
        self.registry[0]["source"] = "git+https://example.invalid"
        with self.assertRaisesRegex(ValueError, "Unknown registry"):
            notices.notices(self.work, self.crates)

    def test_reject_changed_loader_and_missing_or_modified_text(self):
        self.pin_fixture()
        for path, replacement, reason in [
            (self.lib, "changed", "WebView2 loader"),
            (self.nested, "", "Malformed notice"),
            (self.root, "changed", "Cargo or native"),
            (self.ui / "node_modules/react/LICENSE", "changed", "frontend notices"),
            (self.inno, "Inno Setup License", "Unexpected Inno"),
            (self.html, "<html>truncated", "Rust standard library"),
        ]:
            with self.subTest(path=path):
                data = path.read_bytes()
                write(path, replacement)
                with self.assertRaisesRegex(ValueError, reason):
                    notices.notices(self.work, self.crates)
                path.write_bytes(data)
        self.nested.unlink()
        with self.assertRaisesRegex(ValueError, "Missing or invalid"):
            notices.notices(self.work, self.crates)

    def test_reject_frontend_drift(self):
        lock = json.loads(self.lock.read_bytes())
        lock["packages"]["node_modules/react"]["version"] = "2.0.0"
        write(self.lock, json.dumps(lock))
        with self.assertRaisesRegex(ValueError, "Wrong frontend"):
            notices.web(self.ui)
        lock["packages"]["node_modules/new"] = {}
        write(self.lock, json.dumps(lock))
        with self.assertRaisesRegex(ValueError, "changed frontend"):
            notices.web(self.ui)


if __name__ == "__main__":
    unittest.main()
