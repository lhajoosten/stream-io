"""Check the real artwork and interactive messages skipped by silent smoke tests."""

import struct
import unittest
from pathlib import Path


HERE = Path(__file__).parent
SCRIPT = (HERE / "installer.iss").read_text(encoding="ascii")


class InstallerTheme(unittest.TestCase):
    def test_wizard_artwork(self):
        # Inno's 250% DPI targets are 534x1022 and 159x159 with default fonts.
        for directive, name, aspect, minimum in (
            ("WizardImageFile", "wizard.png", (164, 314), 534),
            ("WizardSmallImageFile", "mark.png", (1, 1), 159),
        ):
            with self.subTest(name=name):
                for suffix in ("", "DynamicDark"):
                    self.assertIn(f"{directive}{suffix}={name}", SCRIPT.splitlines())
                data = (HERE / name).read_bytes()
                self.assertTrue(data.startswith(b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDR"))
                width, height = struct.unpack_from(">II", data, 16)
                self.assertEqual(width * aspect[1], height * aspect[0])
                self.assertGreaterEqual(width, minimum)

    def test_shared_windows_icon(self):
        self.assertIn("SetupIconFile=icon.ico", SCRIPT.splitlines())
        self.assertIn('ICON "icon.ico"', (HERE / "uninstall.rc").read_text(encoding="ascii"))
        data = (HERE / "icon.ico").read_bytes()
        reserved, kind, count = struct.unpack_from("<HHH", data)
        self.assertEqual((reserved, kind), (0, 1))
        sizes = set()
        for i in range(count):
            w, h, depth, length, offset = struct.unpack_from("<BB4xHII", data, 6 + 16 * i)
            self.assertEqual(w, h)
            self.assertEqual(depth, 32)
            self.assertGreater(length, 0)
            self.assertGreaterEqual(offset, 6 + 16 * count)
            self.assertLessEqual(offset + length, len(data))
            sizes.add(w or 256)
        self.assertTrue({16, 32, 48, 64, 256} <= sizes)

    def test_window_titles_and_prompts(self):
        self.assertIn("DisableWelcomePage=no", SCRIPT.splitlines())
        messages = SCRIPT.split("[Messages]", 1)[1].split("[Files]", 1)[0]
        for key in ("SetupAppTitle", "SetupWindowTitle", "ExitSetupTitle"):
            self.assertIn(f"{key}=Stream-IO Installer", messages.splitlines())
        for key in ("UninstallAppTitle", "UninstallAppFullTitle"):
            self.assertIn(f"{key}=Stream-IO Uninstaller", messages.splitlines())
        self.assertRegex(messages, r"ExitSetupMessage=.*\{#KitRole\}")
        prompt, = (line for line in messages.splitlines() if line.startswith("ConfirmUninstall="))
        self.assertIn("%1", prompt)  # Name of the role being removed
        self.assertIn("credentials and approvals will stay", prompt)
        self.assertIn("revoke pairing on both PCs", prompt)
