"""Portable synthetic tests and a separate installer smoke for disposable Windows CI."""

from contextlib import nullcontext, redirect_stdout
from hashlib import sha256
from importlib import import_module
from io import StringIO
import os
from pathlib import Path
import re
import struct
import subprocess
import sys
from tempfile import TemporaryDirectory
import time
from types import SimpleNamespace
import unittest
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
hardware = import_module("windows-hardware.build")
from packages import CHECKSUMS, HOST, LAPTOP, LEGACY_HOST, LEGACY_LAPTOP, digest, git, require

INSTALLERS = {"host": "Stream-IO-Desktop.exe", "laptop": "Stream-IO-Laptop.exe"}
UNINSTALL = "Stream-IO Uninstaller.exe"
COMMON = {UNINSTALL, "stream-io-first-run.exe", "stream-io-setup-window.exe", "stream-io-live-test.exe",
          "stream-io-share.exe", "stream-io-audio-output.exe", "stream-io-input-fixture.exe",
          "windows_preflight.exe"}
EXPECTED = {
    "host": COMMON | {"stream-io-host.exe", "stream-io-pair.exe", "video-encode.exe",
                      "video-share.exe", "video-share-1440.exe", "dxgi-routing.exe",
                      "video-share-1440-120.exe", "video-share-1600-120.exe", "video-share-1800-120.exe"},
    "laptop": COMMON | {"stream-io-laptop-shell.exe", "video-decode.exe", "video-decode-1440.exe",
                        "video-decode-1440-120.exe", "video-decode-1600-120.exe", "video-decode-1800-120.exe"},
}
DESKTOP = {
    "STREAM_IO_HOME_ENCODE_SHA256": "video-encode.exe",
    "STREAM_IO_SHARE_SHA256": "video-share.exe",
    "STREAM_IO_SHARE_DECODE_SHA256": "video-decode.exe",
    "STREAM_IO_SHARE_1440_SHA256": "video-share-1440.exe",
    "STREAM_IO_SHARE_DECODE_1440_SHA256": "video-decode-1440.exe",
    "STREAM_IO_SHARE_1440_120_SHA256": "video-share-1440-120.exe",
    "STREAM_IO_SHARE_1600_120_SHA256": "video-share-1600-120.exe",
    "STREAM_IO_SHARE_1800_120_SHA256": "video-share-1800-120.exe",
    "STREAM_IO_SHARE_DECODE_1440_120_SHA256": "video-decode-1440-120.exe",
    "STREAM_IO_SHARE_DECODE_1600_120_SHA256": "video-decode-1600-120.exe",
    "STREAM_IO_SHARE_DECODE_1800_120_SHA256": "video-decode-1800-120.exe",
}
DOCS = {"LICENSE.md": b"license", "Start-Here.txt": b"instructions", "Hardware-Test-Guide.txt": b"guide",
        "THIRD-PARTY-NOTICES.txt": b"Third-party notices\nrustls test"}
SCRIPT = (Path(__file__).parent / "installer.iss").read_bytes()
SETUP = {"installer.iss": SCRIPT, "icon.ico": b"icon", "wizard.png": b"wizard", "mark.png": b"mark"}


def image(name):
    data = bytearray(512)
    data[:2] = b"MZ"
    struct.pack_into("<I", data, 60, 64)
    data[64:70] = b"PE\0\0\x64\x86"
    struct.pack_into("<HHH", data, 84, 240, 2, 0x20B)
    gui = name in (UNINSTALL, "stream-io-pair.exe", "stream-io-laptop-shell.exe",
                   "stream-io-first-run.exe", "stream-io-setup-window.exe")
    struct.pack_into("<H", data, 88 + 68, 2 if gui else 3)
    if name == "video-encode.exe":
        data.extend(b"--live-synthetic <index> --preset <name>")
    if name == "video-share.exe":
        data.extend(b"--list-share-displays")
    if name.startswith("video-share-"):
        data.extend(b"--share-display-once --share-display-session")
    if name.startswith("video-decode-"):
        data.extend(b"--live-display <index> --live-display-session <index>")
    if name == "video-decode.exe":
        data.extend(b"--live-synthetic <index> --live-display <index> --live-display-session <index>")
    if name == "dxgi-routing.exe":
        data.extend(b"--check-host-routing scope=routing-only")
    if name == "stream-io-setup-window.exe":
        for program in DESKTOP.values():
            data.extend(sha256(image(program)).hexdigest().upper().encode())
    if name == "stream-io-first-run.exe":
        for program in ("stream-io-setup-window.exe", "video-encode.exe", "video-decode.exe"):
            data.extend(sha256(image(program)).hexdigest().encode())
    return bytes(data) + name.encode()


def fake_build(work):
    rust = work / "target" / hardware.TARGET / "release"
    rust.mkdir(parents=True)
    for name in set.union(*EXPECTED.values()):
        if name == UNINSTALL:
            (work / "tools/windows-hardware/uninstall.exe").write_bytes(image(name))
            continue
        if name.startswith("video-decode"):
            root = work / Path(name).stem.removeprefix("video-")
            root.mkdir()
        elif name.startswith("video-") or name in ("dxgi-routing.exe", "windows_preflight.exe"):
            root = work
        else:
            root = rust
        (root / name).write_bytes(image(name))
    for extra in ("fixture.exe", "identity-key.der", "credentials", "profile", "sample.pdb"):
        (rust / extra).write_bytes(b"excluded")


class HardwareTests(unittest.TestCase):
    def setUp(self):
        self.temp = Path(self.enterContext(TemporaryDirectory()))
        self.destination = self.temp / "hardware kits"
        self.log = self.enterContext(redirect_stdout(StringIO()))
        self.crates = {"host": HOST, "client": f"{LAPTOP}/src-tauri"}

    def checkout(self, host=HOST, app=LAPTOP):
        source = self.temp / "source"
        source.mkdir()
        self.enterContext(patch.object(hardware, "ROOT", source))
        git(source, "init", "-q")
        git(source, "config", "core.autocrlf", "false")
        self.crates = {"host": host, "client": f"{app}/src-tauri"}
        for path in (hardware.stage.VIDEO, hardware.AUDIO, "prototypes/windows-input"):
            folder = source / path
            folder.mkdir(parents=True)
            (folder / "tracked").write_bytes(b"fixture")
        for path, data in {
            ".gitignore": b"ignored\n",
            "LICENSE.md": b"license",
            "tools/windows-hardware/Start-Here.txt": b"instructions",
            **{f"tools/windows-hardware/{name}": data for name, data in SETUP.items()},
            "tools/windows-hardware/uninstall.cpp": b"launcher",
            "tools/windows-hardware/uninstall.rc": b"resources",
            "docs/release/hardware-test-guide.md": b"guide",
            "prototypes/windows-api-probe/windows_preflight.cpp": b"probe",
            "prototypes/windows-dxgi-capture/host_routing.hpp": b"routing",
            "prototypes/windows-dxgi-capture/main.cpp": b"routing source",
            "unrelated": b"excluded",
            f"{app}/ignored": b"stale",
            **{f"{path}/Cargo.toml": b"manifest" for path in self.crates.values()},
        }.items():
            (source / path).parent.mkdir(exist_ok=True, parents=True)
            (source / path).write_bytes(data)
        git(source, "add", ".")
        git(source, "-c", "user.name=Test", "-c", "user.email=test@example.invalid",
            "-c", "commit.gpgsign=false", "commit", "-q", "-m", "synthetic")
        return git(source, "rev-parse", "HEAD").decode().strip()

    def package(self, tag, builder=fake_build, compiler=None, notices=DOCS["THIRD-PARTY-NOTICES.txt"]):
        def clean_sources(work, crates):
            self.assertEqual(crates, self.crates)
            self.assertFalse((work / "unrelated").exists())
            for path in self.crates.values():
                self.assertEqual([p.name for p in (work / path).iterdir()], ["Cargo.toml"])
            for path in (hardware.stage.VIDEO, hardware.AUDIO, "prototypes/windows-input"):
                self.assertEqual([p.name for p in (work / path).iterdir()], ["tracked"])
            self.assertTrue((work / hardware.PROBE).is_file())
            self.assertTrue((work / "prototypes/windows-dxgi-capture/host_routing.hpp").is_file())
            self.assertTrue((work / "prototypes/windows-dxgi-capture/main.cpp").is_file())
            for name in ("uninstall.cpp", "uninstall.rc"):
                self.assertTrue((work / "tools/windows-hardware" / name).is_file())
            builder(work)

        self.entries = {}

        def compile_role(command, *, cwd, check):
            role = cwd.name
            output = cwd.parent / "installers"
            self.assertTrue(check)
            self.assertEqual(command, ["ISCC.exe", f"/DKitRole={role.title()}", f"/DKitTag={tag}",
                                       f"/O{output}", "installer.iss"])
            for name, data in SETUP.items():
                self.assertEqual((cwd / name).read_bytes(), data)
            names = EXPECTED[role] | DOCS.keys() | {"INVENTORY.txt"}
            self.assertEqual((cwd / "payload.iss").read_text().splitlines(), [
                f'Source: "{name}"; DestDir: "{{app}}"; Flags: ignoreversion' for name in sorted(names)
            ])
            self.entries[role] = {name: (cwd / name).read_bytes() for name in names}
            installer = output / INSTALLERS[role]
            installer.write_bytes(b"MZ" + role.encode())
            if compiler:
                compiler(role, installer)

        def collect_notices(work, crates):
            self.assertEqual(crates, self.crates)
            return notices

        module = SimpleNamespace(iscc=lambda: "ISCC.exe", notices=collect_notices)
        with patch.dict(sys.modules, {"notices": module}), patch.object(hardware, "subprocess") as windows, \
                patch.object(hardware, "build", side_effect=clean_sources):
            windows.run.side_effect = compile_role
            hardware.package(self.destination, tag)

    def test_archive_uses_the_historical_layout(self):
        sha = self.checkout(LEGACY_HOST, LEGACY_LAPTOP)
        self.package("v1.0.0")
        self.assertIn(f"Source {sha}\n", (self.destination / "INVENTORY.txt").read_text())

    def test_exact_payload_and_sha256_at_one_clean_revision(self):
        sha = self.checkout()
        tag = f"hardware-preview-{sha[:12]}"
        self.package(tag)
        sums = []
        manifest = [f"Source {sha}", f"Tag {tag}", "Target x86_64-pc-windows-msvc",
                    "Unsigned hardware preview", "SHA-256"]
        names = {"SHA256SUMS.txt", "INVENTORY.txt"}
        for role, binaries in EXPECTED.items():
            filename = INSTALLERS[role]
            names.add(filename)
            setup = (self.destination / filename).read_bytes()
            self.assertEqual(setup, b"MZ" + role.encode())
            sums.append(f"{sha256(setup).hexdigest()}  {filename}\n")
            for name in sorted(binaries | DOCS.keys()):
                data = self.entries[role][name]
                self.assertEqual(data, image(name) if name in binaries else DOCS[name])
                manifest.append(f"{sha256(data).hexdigest()}  {role}/{name}")
        self.assertEqual({p.name for p in self.destination.iterdir()}, names)
        self.assertEqual((self.destination / CHECKSUMS).read_bytes(), "".join(sums).encode())
        inventory = (self.destination / "INVENTORY.txt").read_bytes()
        self.assertEqual(inventory, ("\n".join(manifest) + "\n").encode())
        self.assertIn(sha256(inventory).hexdigest(), self.log.getvalue())
        for entries in self.entries.values():
            self.assertEqual(entries["INVENTORY.txt"], inventory)

    def test_desktop_candidate_builds_and_verifies_both_roles(self):
        sha = self.checkout()
        tag = "v0.4.0-rc.9"
        self.package(tag)
        release = import_module("windows-hardware.release")
        assets = release.verify(self.destination, tag, sha)
        self.assertEqual(self.entries.keys(), EXPECTED.keys())
        for role, files in self.entries.items():
            self.assertEqual(assets[INSTALLERS[role]], b"MZ" + role.encode())
            self.assertEqual(files["INVENTORY.txt"], assets["INVENTORY.txt"])

    def test_reject_bad_tags_dirty_source_and_existing_output(self):
        self.checkout()
        for tag in ("v1.0", "v1.0.0-rc", "v01.0.0", "v1.2.3\n", "hardware-preview-xxxxxxxxxxxx",
                    "v0.4.0-rc", "v0.4.0-rc.8", "v0.4.0-rc.90", "v0.4.0-RC.9", "v0.4.0-rc.9\n",
                    "../unsafe", "v1.0.0/dir"):
            with self.subTest(tag=tag), self.assertRaisesRegex(ValueError, "tag"):
                hardware.package(self.destination, tag)
        (hardware.ROOT / "untracked").touch()
        with self.assertRaisesRegex(ValueError, "clean"):
            hardware.package(self.destination, "v1.2.3")
        self.destination.mkdir()
        with self.assertRaisesRegex(ValueError, "new destination"):
            hardware.package(self.destination, "v1.2.3")
        self.assertEqual(list(self.destination.iterdir()), [])

    def test_no_partial_output_on_failed_build_or_extra_asset(self):
        self.checkout()

        def fail_second(role, installer):
            if role == "laptop":
                raise subprocess.CalledProcessError(1, ["ISCC.exe"])

        with self.assertRaises(subprocess.CalledProcessError):
            self.package("v1.0.0", compiler=fail_second)
        with self.assertRaisesRegex(ValueError, "Unexpected installer files"):
            self.package("v1.0.0", compiler=lambda role, path: (path.parent / "extra").touch())
        with self.assertRaisesRegex(ValueError, "notices"):
            self.package("v1.0.0", notices=b"")
        with self.assertRaisesRegex(ValueError, "invalid file"):
            self.package("v1.0.0", builder=lambda work: None)
        self.assertEqual(list(self.temp.iterdir()), [hardware.ROOT])

    def test_reject_private_synthetic_only_decoder(self):
        self.checkout()

        def private_kit(work):
            fake_build(work)
            path = work / "decode" / "video-decode.exe"
            path.write_bytes(path.read_bytes().split(b"--live-display")[0])

        with self.assertRaisesRegex(ValueError, "decoder modes"):
            self.package("v1.0.0", builder=private_kit)
        self.assertFalse(self.destination.exists())

    def test_reject_missing_or_incompatible_desktop_helpers_before_staging(self):
        self.checkout()
        for helper in DESKTOP.values():
            if helper.startswith("video-share-"):
                fallback, extra = "video-share.exe", b"--list-share-displays"
            elif helper.startswith("video-decode-"):
                fallback, extra = "video-decode.exe", b"--live-synthetic <index>"
            else:
                continue
            for content, reason in ((None, "invalid file"), (image(fallback), "Expected desktop"),
                                    (image(helper) + extra, "Expected desktop")):
                def wrong_profile(work):
                    fake_build(work)
                    target = hardware.stage.program_path(work, helper)
                    if content is None:
                        target.unlink()
                    else:
                        target.write_bytes(content)

                with self.subTest(helper=helper, reason=reason), self.assertRaisesRegex(ValueError, reason):
                    self.package("v1.0.0", builder=wrong_profile)
                self.assertFalse(self.entries)
                self.assertFalse(self.destination.exists())

    def test_reject_swapped_desktop_profiles_even_with_matching_modes(self):
        for kind in ("share", "decode"):
            helpers = [f"video-{kind}-{profile}.exe" for profile in ("1440", "1440-120", "1600-120", "1800-120")]
            for helper in helpers:
                for other in helpers:
                    if helper != other:
                        with self.subTest(helper=helper, other=other), self.assertRaisesRegex(ValueError, helper):
                            hardware.verify_codec(helper, image(other))

    def test_reject_wrong_motion_encoder_before_packing(self):
        self.checkout()

        def incorrect(work):
            fake_build(work)
            (work / "video-encode.exe").write_bytes(image("video-share.exe"))

        with self.assertRaisesRegex(ValueError, "motion encoder"):
            self.package("v1.0.0", builder=incorrect)
        self.assertFalse(self.entries)
        self.assertFalse(self.destination.exists())

    def test_reject_old_share_helper_without_display_inventory(self):
        self.checkout()

        def old_helper(work):
            fake_build(work)
            (work / "video-share.exe").write_bytes(image("video-share.exe").replace(b"--list-share-displays", b""))

        with self.assertRaisesRegex(ValueError, "Missing desktop display inventory"):
            self.package("v1.0.0", builder=old_helper)
        self.assertFalse(self.destination.exists())

    def test_reject_stale_desktop_pins_even_when_motion_pins_match(self):
        self.checkout()
        for codec in DESKTOP.values():
            def stale(work):
                fake_build(work)
                window = hardware.stage.program_path(work, "stream-io-setup-window.exe")
                launcher = hardware.stage.program_path(work, "stream-io-first-run.exe")
                original = window.read_bytes()
                pin = sha256(image(codec)).hexdigest().upper().encode()
                window.write_bytes(original.replace(pin, b"0" * 64))
                launcher.write_bytes(launcher.read_bytes().replace(
                    digest(original).encode(), digest(window.read_bytes()).encode()))

            with self.subTest(codec=codec), self.assertRaisesRegex(ValueError, f"Missing desktop pin for {codec}"):
                self.package("v1.0.0", builder=stale)
            self.assertFalse(self.destination.exists())

    def test_reject_capture_probe_in_place_of_routing_only_helper(self):
        self.checkout()
        for marker in (b"--confirm-clean-output", b"--confirm-clean-nvidia-output", b"D3D11CreateDevice"):
            def capture_probe(work):
                fake_build(work)
                path = work / "dxgi-routing.exe"
                path.write_bytes(path.read_bytes() + marker)

            with self.subTest(marker=marker), self.assertRaisesRegex(ValueError, "metadata-only"):
                self.package("v1.0.0", builder=capture_probe)
            self.assertFalse(self.destination.exists())

    def test_reject_wrong_motion_pin_before_packing(self):
        self.checkout()

        def stale(work):
            fake_build(work)
            decoder = work / "decode/video-decode.exe"
            decoder.write_bytes(decoder.read_bytes() + b"changed")

        with self.assertRaisesRegex(ValueError, "Missing First Run pin for video-decode.exe"):
            self.package("v1.0.0", builder=stale)
        self.assertFalse(self.destination.exists())

    def test_reject_wrong_architecture_subsystem_or_signature(self):
        self.checkout()
        for offset, reason in ((68, "AMD64"), (88 + 68, "subsystem"), (88 + 144, "certificate")):
            def bad_image(work):
                fake_build(work)
                path = work / "decode" / "video-decode.exe"
                data = bytearray(path.read_bytes())
                data[offset] = 2
                path.write_bytes(data)

            with self.subTest(reason=reason), self.assertRaisesRegex(ValueError, reason):
                self.package("v1.0.0", builder=bad_image)
            self.assertFalse(self.destination.exists())

    def prepare_offline_build(self):
        ui = self.temp / LAPTOP
        ui.mkdir(parents=True)
        (ui / "package.json").write_text('{"engines":{"node":"24","npm":"11"}}')
        (self.temp / "tools/windows-hardware").mkdir(parents=True)
        fake_build(self.temp)
        self.enterContext(patch("subprocess.check_output", side_effect=[b"rustc 1.100.1 (test)", b"v24", b"11"]))
        return self.enterContext(patch("subprocess.run"))

    def test_duplicate_profile_stops_before_window_compilation(self):
        run = self.prepare_offline_build()
        (self.temp / "video-share-1440.exe").write_bytes(image("video-share.exe"))
        with self.assertRaisesRegex(ValueError, "distinct hardware codecs"):
            hardware.build(self.temp, self.crates)
        self.assertFalse(any("stream-io-setup-window" in call.args[0] for call in run.call_args_list))

    def test_offline_build_and_shared_decoder(self):
        run = self.prepare_offline_build()
        desktop = {key: sha256(image(name)).hexdigest().upper() for key, name in DESKTOP.items()}
        with patch.dict(os.environ, {"STREAM_IO_SYNTHETIC_KIT": "1", "CL": "/DFAKE",
                                     **dict.fromkeys(desktop, "stale"),
                                     "STREAM_IO_DECODE_SHA256": "stale"}):
            hardware.build(self.temp, self.crates)
        commands = [call.args[0] for call in run.call_args_list]
        for call in run.call_args_list:
            self.assertTrue(call.kwargs["check"])
            self.assertNotIn("STREAM_IO_SYNTHETIC_KIT", call.kwargs["env"])
            self.assertNotIn("CL", call.kwargs["env"])
            if "stream-io-setup-window" in call.args[0]:
                for key, pin in desktop.items():
                    self.assertEqual(call.kwargs["env"][key], pin)
            else:
                self.assertTrue(desktop.keys().isdisjoint(call.kwargs["env"]))
            if "stream-io-first-run" in call.args[0]:
                self.assertEqual(call.kwargs["env"]["STREAM_IO_DECODE_SHA256"],
                                 sha256(image("video-decode.exe")).hexdigest())
            else:
                self.assertNotIn("STREAM_IO_DECODE_SHA256", call.kwargs["env"])

        def index(token):
            position, = [i for i, cmd in enumerate(commands) if token in cmd]
            return position

        window = index("stream-io-setup-window")
        self.assertLess(index("/Fevideo-encode.exe"), window)
        self.assertLess(index("/Fevideo-share.exe"), window)
        self.assertLess(index("decode"), window)
        self.assertLess(index("/Fevideo-share-1440.exe"), window)
        self.assertLess(index("decode-1440"), window)
        self.assertEqual(index("/DSTREAM_IO_DESKTOP_1440=1"), index("/Fevideo-share-1440.exe"))
        share = commands[index("/Fevideo-share-1440.exe")]
        for unit in ("encode/share.cpp", "conversion/synthetic_nv12.cpp", "pattern/pattern.cpp"):
            self.assertIn(self.temp / hardware.stage.VIDEO / unit, share)
        for height in (1440, 1600, 1800):
            encoder = index(f"/Fevideo-share-{height}-120.exe")
            decoder = f"decode-{height}-120"
            self.assertLess(encoder, window)
            self.assertLess(index(decoder), window)
            self.assertEqual(commands[index(decoder)],
                             ("cmd.exe", "/d", "/c", r"prototypes\windows-video\decode\build_target.cmd",
                              decoder, decoder))
            self.assertEqual(tuple(str(arg) for arg in commands[encoder]),
                             tuple(str(arg).replace("video-share-1440.exe", f"video-share-{height}-120.exe")
                                   .replace("DESKTOP_1440=1", f"DESKTOP_120={height}") for arg in share))
        self.assertLess(window, index("stream-io-first-run"))
        npm = [cmd for cmd in commands if "npm.cmd" in cmd]
        self.assertIn("--offline", npm[0])
        self.assertIn("--ignore-scripts", npm[0])
        self.assertEqual([cmd[-1] for cmd in npm[1:]], ["build:native", "build:setup"])
        self.assertIn(("cmd.exe", "/d", "/c", r"prototypes\windows-video\decode\build_target.cmd",
                       "decode"), commands)
        self.assertIn(("cmd.exe", "/d", "/c", r"prototypes\windows-video\decode\build_target.cmd",
                       "decode-1440", "decode-1440"), commands)
        bins = {}
        for cmd in commands:
            if cmd[0] == "cargo":
                self.assertEqual(cmd[1:6], ("build", "--frozen", "--release", "--target", hardware.TARGET))
                self.assertIn("--no-default-features", cmd)
                feature = cmd[cmd.index("--features") + 1] if "--features" in cmd else None
                bins.update({cmd[i + 1]: feature for i, flag in enumerate(cmd) if flag == "--bin"})
        self.assertEqual(bins, {"stream-io-host": None, "stream-io-pair": None,
                                "stream-io-first-run": "live-test", "stream-io-laptop-shell": "native-session",
                                "stream-io-setup-window": "setup-window", "stream-io-share": "live-test",
                                "stream-io-live-test": "live-test", "stream-io-audio-output": None,
                                "stream-io-input-fixture": None})
        fixture, = [call for call in run.call_args_list if "stream-io-input-fixture" in call.args[0]]
        self.assertEqual(fixture.kwargs["cwd"], self.temp / "prototypes/windows-input")
        route, = [cmd for cmd in commands if "/Fedxgi-routing.exe" in cmd]
        self.assertIn(self.temp / "prototypes/windows-dxgi-capture/main.cpp", route)
        self.assertIn("/DSTREAM_IO_ROUTING_ONLY", route)
        self.assertEqual(route[route.index("/link") + 1:], ("/MACHINE:X64", "dxgi.lib"))
        self.assertIn(("rc.exe", "/nologo", "/fo", "uninstall.res", "uninstall.rc"), commands)
        launcher, = [cmd for cmd in commands if "/Feuninstall.exe" in cmd]
        for flag in ("uninstall.cpp", "uninstall.res", "/MT", "/SUBSYSTEM:WINDOWS",
                     "/MANIFESTUAC:level='asInvoker' uiAccess='false'"):
            self.assertIn(flag, launcher)
        self.assertEqual({arg for cmd in commands for arg in cmd if str(arg).startswith("/Fe")},
                         {"/Fevideo-encode.exe", "/Fevideo-share.exe", "/Fevideo-share-1440.exe",
                          "/Fevideo-share-1440-120.exe", "/Fevideo-share-1600-120.exe", "/Fevideo-share-1800-120.exe",
                          "/Fewindows_preflight.exe",
                          "/Fedxgi-routing.exe", "/Feuninstall.exe"})

    def test_per_user_installer_and_scoped_shortcut_upgrade(self):
        sections = re.findall(rb"(?m)^\[([^\]]+)\]", SCRIPT)
        self.assertEqual([s for s in sections if s not in (b"LangOptions", b"Messages")],
                         [b"Setup", b"Files", b"InstallDelete", b"Icons", b"Run"])
        for setting in (b"AppId=StreamIOHardware{#KitRole}", b"UsePreviousAppDir=no",
                        rb"DefaultDirName={localappdata}\Programs\Stream IO {#KitRole}",
                        b"PrivilegesRequired=lowest", b"ArchitecturesAllowed=x64os",
                        b"ArchitecturesInstallIn64BitMode=x64os", b"CloseApplications=no",
                        b"RestartApplications=no", b'#include "payload.iss"', b"SetupIconFile=icon.ico",
                        b"OutputBaseFilename=Stream-IO-Desktop", b"OutputBaseFilename=Stream-IO-Laptop"):
            self.assertIn(setting, SCRIPT.splitlines())
        self.assertNotIn(b"PrivilegesRequiredOverridesAllowed", SCRIPT)
        self.assertNotIn(b"*", SCRIPT)
        cleanup, icons = SCRIPT.split(b"[InstallDelete]", 1)[1].split(b"[Icons]", 1)
        self.assertEqual(cleanup.strip().splitlines(), [
            rb'Type: files; Name: "{userprograms}\Stream IO {#KitRole}\First Run.lnk"',
            rb'Type: files; Name: "{userprograms}\Stream IO {#KitRole}\Uninstall Stream IO {#KitRole}.lnk"',
        ])
        self.assertEqual(icons.count(b"{userprograms}"), 3)
        self.assertIn(rb'Name: "{userprograms}\Stream IO {#KitRole}\Stream-IO {#KitRole}"; '
                      rb'Filename: "{app}\stream-io-first-run.exe"; WorkingDir: "{app}"; '
                      rb'IconFilename: "{app}\stream-io-setup-window.exe"; IconIndex: 0', icons.splitlines())
        self.assertIn(rb'{app}\Start-Here.txt', icons)
        self.assertIn(rb'Stream-IO Uninstaller"; Filename: "{app}\Stream-IO Uninstaller.exe"', icons)

    def test_only_explicit_non_elevated_interactive_finish_can_launch(self):
        # The launcher must determine the role and verify its own local helper pins.
        # No shell, external command, untrusted arguments or silent/elevated fallback.
        self.assertEqual(SCRIPT.split(b"[Run]", 1)[1].strip(),
                         rb'Filename: "{app}\stream-io-first-run.exe"; WorkingDir: "{app}"; '
                         rb'Description: "Open Stream I/O {#KitRole}"; '
                         b'Flags: postinstall unchecked skipifsilent nowait runasoriginaluser; '
                         b'Check: not IsAdminLoggedOn')

    def test_lifecycle_rejects_non_disposable_runner(self):
        lifecycle = import_module("windows-hardware.installer_lifecycle")
        with patch.dict(os.environ, {"RUNNER_ENVIRONMENT": "self-hosted"}), \
                self.assertRaisesRegex(ValueError, "disposable"):
            lifecycle.main()

    def test_lifecycle_fixtures_use_matching_apps_and_different_shortcuts(self):
        lifecycle = import_module("windows-hardware.installer_lifecycle")
        (self.temp / "uninstall.exe").write_bytes(image(UNINSTALL))
        for role, name in INSTALLERS.items():
            for tag in (lifecycle.OLD, lifecycle.NEW):
                with self.subTest(role=role, tag=tag), patch.object(lifecycle, "iscc", return_value="ISCC"), \
                        patch.object(lifecycle.subprocess, "run") as run:
                    setup = lifecycle.compile_setup(self.temp, role.title(), tag)
                    command = run.call_args.args[0]
                    self.assertEqual(command[:4], ["ISCC", f"/DKitRole={role.title()}",
                                                   f"/DKitTag={tag}", f"/O{setup.parent}"])
                    script = (setup.parent / command[-1]).read_bytes()
                    self.assertIn(b"AppId=StreamIOHardware{#KitRole}", script.splitlines())
                    self.assertFalse((setup.parent / lifecycle.FIRST_RUN).read_bytes().startswith(b"MZ"))
                    entries = (setup.parent / "payload.iss").read_text(encoding="ascii")
                    codecs = {codec for codec in DESKTOP.values() if codec in entries}
                    expected = set() if tag == lifecycle.OLD else EXPECTED[role].intersection(DESKTOP.values())
                    self.assertEqual(codecs, expected)
                    for codec in codecs:
                        self.assertFalse((setup.parent / codec).read_bytes().startswith(b"MZ"))
                    if tag == lifecycle.OLD:
                        self.assertIn(b'Uninstall Stream IO {#KitRole}"; Filename: "{uninstallexe}"', script)
                        self.assertNotIn(UNINSTALL, entries)
                    else:
                        self.assertEqual(setup.name, name)
                        self.assertEqual(script, SCRIPT)
                        self.assertIn(UNINSTALL, entries)
                        self.assertIn(lifecycle.WINDOW, entries)
                        self.assertFalse((setup.parent / lifecycle.WINDOW).read_bytes().startswith(b"MZ"))
                        self.assertEqual((setup.parent / UNINSTALL).read_bytes(), image(UNINSTALL))

    def test_compiler_version_comes_from_inno_setup(self):
        workflow = (hardware.ROOT / ".github/workflows/windows-hardware.yml").read_text(encoding="utf-8")
        self.assertIn(r"Inno Setup 6\ISCC.exe", workflow)
        self.assertNotIn("ProductVersion", workflow)
        header = SCRIPT.split(b"[Setup]", 1)[0].splitlines()
        self.assertIn(b'#pragma message "Inno Setup compiler " + DecodeVer(VER)', header)
        guard = header.index(b"#if (VER < EncodeVer(6, 3, 0)) || (VER >= EncodeVer(7, 0, 0))")
        self.assertTrue(header[guard + 1].strip().startswith(b"#error "))
        self.assertEqual(header[guard + 2], b"#endif")

    def test_install_checks_with_fake_registry_and_shortcuts(self):
        sha = self.checkout()
        tag = "v1.2.3"
        self.package(tag)
        installed = set()
        calls = []

        def registry(hive, key):
            if hive != "user" or key.rsplit("\\", 1)[-1] not in installed:
                raise FileNotFoundError
            return nullcontext(key)

        def query(key, value):
            self.assertEqual(value, "UninstallString")
            role = key.split("StreamIOHardware")[1].removesuffix("_is1")
            app = self.temp / "Programs" / f"Stream IO {role}"
            return f'"{app / "unins000.exe"}"', 1

        def simulate(args, *, check, timeout):
            exe = args[0]
            self.assertTrue(timeout)
            if not check:
                self.assertEqual(exe.name, UNINSTALL)
                if args[1:] == ["/SILENT"]:
                    return SimpleNamespace(returncode=2)
                self.assertEqual(args[1:], ["/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART"])
                self.assertFalse((exe.parent / "unins000.dat").exists())
                return SimpleNamespace(returncode=1)
            self.assertIn("/NORESTART", args)
            calls.append(exe.name)
            for role, files in self.entries.items():
                title = role.title()
                name = f"Stream IO {title}"
                app = self.temp / "Programs" / name
                menu = self.temp / "Microsoft/Windows/Start Menu/Programs" / name
                key = f"StreamIOHardware{title}_is1"
                if exe == self.destination / hardware.filename(role, tag):
                    installed.add(key)
                    menu.mkdir(parents=True)
                    app.mkdir(parents=True)
                    for link in (f"Stream-IO {title}", "Start Here", "Stream-IO Uninstaller"):
                        (menu / f"{link}.lnk").touch()
                    for file, data in files.items():
                        (app / file).write_bytes(data)
                    for file in ("unins000.dat", "unins000.exe"):
                        (app / file).touch()
                    return
                if exe == app / UNINSTALL:
                    installed.remove(key)
                    for file in (*files, "unins000.dat", "unins000.exe"):
                        (app / file).unlink()
                    for link in menu.iterdir():
                        link.unlink()
                    menu.rmdir()
                    return
            self.fail("Unexpected program launch")

        registry_api = SimpleNamespace(OpenKey=registry, QueryValueEx=query, REG_SZ=1,
                                       HKEY_CURRENT_USER="user", HKEY_LOCAL_MACHINE="machine")
        payload = {role: names | DOCS.keys() for role, names in EXPECTED.items()}
        with patch.dict(os.environ, {"LOCALAPPDATA": str(self.temp), "APPDATA": str(self.temp)}), \
                patch("subprocess.run", side_effect=simulate):
            check_installers(self.destination, tag, sha, payload, registry_api)
        self.assertEqual(len(calls), 4)
        self.assertEqual(installed, set())


def smoke(folder, tag):
    """Only on the disposable hosted builder. Run Setup and removal tools, never the apps."""
    require(sys.platform == "win32" and os.environ.get("RUNNER_ENVIRONMENT") == "github-hosted"
            and os.environ.get("RUNNER_OS") == "Windows"
            and folder == Path(os.environ["RUNNER_TEMP"]) / "windows-hardware",
            "Use the fresh GitHub-hosted Windows build job")
    import winreg

    sha = git(hardware.ROOT, "rev-parse", "HEAD").decode().strip()
    require(sha == os.environ["SOURCE_SHA"], "Wrong source checkout")
    release = import_module("windows-hardware.release")
    release.verify(folder, tag, sha)
    check_installers(folder, tag, sha, release.PAYLOAD, winreg)


def check_installers(folder, tag, sha, payload, winreg):
    manifest = hardware.read(folder / hardware.INVENTORY)
    silent = ["/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART"]
    hashes = {}
    for role, files in payload.items():
        name = f"Stream IO {role.title()}"
        app = Path(os.environ["LOCALAPPDATA"]) / "Programs" / name
        menu = Path(os.environ["APPDATA"]) / "Microsoft/Windows/Start Menu/Programs" / name
        key = rf"Software\Microsoft\Windows\CurrentVersion\Uninstall\StreamIOHardware{role.title()}_is1"

        def registered(hive):
            try:
                with winreg.OpenKey(hive, key):
                    return True
            except FileNotFoundError:
                return False

        require(not os.path.lexists(app) and not os.path.lexists(menu)
                and not registered(winreg.HKEY_CURRENT_USER) and not registered(winreg.HKEY_LOCAL_MACHINE),
                "Expected a clean runner")
        installer = folder / hardware.filename(role, tag)
        subprocess.run([installer, "/SP-", *silent], check=True, timeout=180)
        require(registered(winreg.HKEY_CURRENT_USER) and not registered(winreg.HKEY_LOCAL_MACHINE),
                "Expected a per-user uninstall entry")
        with winreg.OpenKey(winreg.HKEY_CURRENT_USER, key) as entry:
            require(winreg.QueryValueEx(entry, "UninstallString") ==
                    (f'"{app / "unins000.exe"}"', winreg.REG_SZ), "Unexpected registered uninstaller")
        require({p.name for p in menu.iterdir()} ==
                {f"Stream-IO {role.title()}.lnk", "Start Here.lnk", "Stream-IO Uninstaller.lnk"},
                "Unexpected shortcuts")
        require({p.name for p in app.iterdir()} == {*files, hardware.INVENTORY, "unins000.dat", "unins000.exe"},
                "Unexpected installed files")
        require(hardware.read(app / hardware.INVENTORY) == manifest, "Wrong installed inventory")
        hashes[role] = {file: digest(hardware.read(app / file)) for file in files}
        hardware.verify_pins(app, role, hashes[role])
        expected = f"{hashes[role][UNINSTALL]}  {role}/{UNINSTALL}".encode()
        require(expected in manifest.splitlines(), "Wrong installed removal launcher")
        invalid = subprocess.run([app / UNINSTALL, "/SILENT"], check=False, timeout=15)
        require(invalid.returncode == 2, "Launcher accepted arbitrary arguments")
        # A partial installation must not start a removal process.
        log = app / "unins000.dat"
        backup = log.rename(app / "test-uninstall-log.dat")
        try:
            missing = subprocess.run([app / UNINSTALL, *silent], check=False, timeout=15)
            require(missing.returncode == 1, "Launcher accepted a missing uninstall log")
        finally:
            backup.rename(log)
        marker = app / "synthetic-unmanaged-file.txt"
        marker.write_bytes(b"keep")
        subprocess.run([app / UNINSTALL, *silent], check=True, timeout=15)
        # The launcher must exit before the registered Inno process can remove it.
        deadline = time.monotonic() + 180
        while (menu.exists() or list(app.iterdir()) != [marker]) and time.monotonic() < deadline:
            time.sleep(0.25)
        require(not registered(winreg.HKEY_CURRENT_USER) and not registered(winreg.HKEY_LOCAL_MACHINE)
                and not menu.exists() and list(app.iterdir()) == [marker] and marker.read_bytes() == b"keep",
                "Uninstall must remove only managed files and shortcuts")
        marker.unlink()
        app.rmdir()
        print(f"Checked {role} per-user install, shortcuts, file list and removal")
    require(hardware.inventory(sha, tag, hashes) == manifest, "Installed file digest mismatch")
    print("Both installed payloads match INVENTORY.txt")


if __name__ == "__main__":
    if len(sys.argv) == 3 and not sys.argv[1].startswith("-"):
        smoke(Path(sys.argv[1]), sys.argv[2])
    else:
        unittest.main()
