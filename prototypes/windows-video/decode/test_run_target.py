"""Exercise only harmless child processes, never the real decoder or GPU."""

from contextlib import redirect_stderr, redirect_stdout
import hashlib
import io
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import call, patch

import run_target as target


class NativeOperator(unittest.TestCase):
    def test_native_child_reads_exact_bytes_and_eof(self):
        payload = bytes(range(256)) * 257
        code = ("import hashlib,sys;"
                "data=sys.stdin.buffer.read();"
                "sys.exit(0 if len(data)==int(sys.argv[1]) and "
                "hashlib.sha256(data).hexdigest()==sys.argv[2] else 9)")
        result = target.run_native(
            Path(sys.executable), ["-c", code, str(len(payload)), hashlib.sha256(payload).hexdigest()],
            payload, timeout=10,
        )
        self.assertEqual(result, 0)

    def test_child_that_never_reads_is_reaped_on_timeout(self):
        processes = []
        popen = subprocess.Popen

        def track(*args, **kwargs):
            child = popen(*args, **kwargs)
            processes.append(child)
            return child

        with patch.object(target.subprocess, "Popen", side_effect=track):
            with self.assertRaises(subprocess.TimeoutExpired):
                target.run_native(Path(sys.executable), ["-c", "import time; time.sleep(30)"],
                                  b"x" * 262_144, timeout=1)
        self.assertEqual(len(processes), 1)
        self.assertIsNotNone(processes[0].poll())

    def test_exact_pins_required_and_csv_precedes_h264(self):
        with tempfile.TemporaryDirectory() as root:
            folder = Path(root)
            payload = (b"a\r\n\x1a", b"\0\xff\xfe")
            for (name, _, _), data in zip(target.FIXTURE, payload):
                (folder / name).write_bytes(data)
            with self.assertRaisesRegex(ValueError, "pinned length or SHA-256"):
                target.read_pinned_bundle(folder)
            known = tuple((name, len(data), hashlib.sha256(data).hexdigest())
                          for (name, _, _), data in zip(target.FIXTURE, payload))
            with patch.object(target, "FIXTURE", known):
                self.assertEqual(target.read_pinned_bundle(folder), b"".join(payload))
                (folder / known[1][0]).write_bytes(b"bad")
                with self.assertRaisesRegex(ValueError, "pinned length or SHA-256"):
                    target.read_pinned_bundle(folder)

    def test_invalid_cli_and_fixture_never_launch_decoder(self):
        with tempfile.TemporaryDirectory() as root, redirect_stderr(io.StringIO()):
            path = Path(root) / "not-a-decoder.exe"
            path.touch()
            with patch.object(target.sys, "platform", "win32"), patch.object(target, "run_native") as run:
                for index in ("-1", "+1", "4294967296", "\u0663"):
                    with self.subTest(index=index), self.assertRaises(SystemExit) as failure:
                        target.main(["--decoder", str(path), "--adapter-index", index,
                                     "--fixture-dir", root])
                    self.assertEqual(failure.exception.code, 2)
                self.assertEqual(target.main(["--decoder", str(path), "--adapter-index", "0",
                                              "--fixture-dir", root]), 2)
                run.assert_not_called()

    def test_list_probe_replay_and_short_circuit(self):
        with tempfile.TemporaryDirectory() as root, redirect_stdout(io.StringIO()):
            path = (Path(root) / "not-a-decoder.exe").resolve()
            path.touch()
            invocation = ["--decoder", str(path), "--adapter-index", "2", "--fixture-dir", root]
            with (patch.object(target.sys, "platform", "win32"),
                  patch.object(target, "read_pinned_bundle", return_value=b"pinned pair") as read,
                  patch.object(target, "run_native") as run):
                run.return_value = 0
                self.assertEqual(target.main(["--decoder", str(path), "--list-adapters"]), 0)
                run.assert_called_once_with(path, ["--list-adapters"])
                read.assert_not_called()
                run.reset_mock()
                run.return_value = 3
                self.assertEqual(target.main(invocation), 3)
                run.assert_called_once_with(path, ["--probe", "2"])
                run.reset_mock()
                run.side_effect = [0, 4]
                self.assertEqual(target.main(invocation), 4)
                self.assertEqual(run.call_args_list, [call(path, ["--probe", "2"]),
                                                      call(path, ["--pre-eos60", "2"], b"pinned pair")])


    def test_continuous_requires_explicit_opt_in_probe_and_pins(self):
        with tempfile.TemporaryDirectory() as root, redirect_stdout(io.StringIO()), redirect_stderr(io.StringIO()):
            path = (Path(root) / "not-a-decoder.exe").resolve()
            path.touch()
            base = ["--decoder", str(path)]
            adapter = ["--adapter-index", "0", "--fixture-dir", root]
            replay = [*base, *adapter, "--show-continuous60"]
            player = [*base, *adapter, "--show-window60"]
            with (patch.object(target.sys, "platform", "win32"),
                  patch.object(target, "run_native") as run):
                for bad in ([*base, "--list-adapters", "--show-continuous60"],
                            [*replay, "--show-final-ms", "200"],
                            [*base, "--list-adapters", "--show-window60"],
                            [*player, "--show-final-ms", "200"],
                            [*player, "--show-continuous60"],
                            [*base, *adapter, "--show-window"],
                            [*base, "--adapter-index", "0", "--show-window60"],
                            [*base, *adapter, "--show-continuous"],
                            [*base, "--adapter-index", "0", "--show-continuous60"]):
                    with self.assertRaises(SystemExit):
                        target.main(bad)
                self.assertEqual(target.main(replay), 2)  # missing pins
                self.assertEqual(target.main(player), 2)
                run.assert_not_called()
                with patch.object(target, "read_pinned_bundle", return_value=b"pinned pair"):
                    for command in (replay, player):
                        with self.subTest(mode=command[-1]):
                            run.reset_mock()
                            run.side_effect = [3]
                            self.assertEqual(target.main(command), 3)
                            run.assert_called_once_with(path, ["--probe", "0"])
                            run.reset_mock()
                            run.side_effect = [0, 4]
                            self.assertEqual(target.main(command), 4)
                            self.assertEqual(run.call_args_list, [
                                call(path, ["--probe", "0"]),
                                call(path, [command[-1], "0"], b"pinned pair",
                                     timeout=target.CONTINUOUS_DEADLINE)])

    def test_preview_validates_arguments_and_uses_one_pinned_watchdog_child(self):
        with tempfile.TemporaryDirectory() as root, redirect_stdout(io.StringIO()), redirect_stderr(io.StringIO()):
            path = (Path(root) / "not-a-decoder.exe").resolve()
            path.touch()
            invocation = ["--decoder", str(path), "--adapter-index", "2", "--fixture-dir", root]
            with (patch.object(target.sys, "platform", "win32"),
                  patch.object(target, "read_pinned_bundle", return_value=b"pinned pair") as read,
                  patch.object(target, "run_native", return_value=0) as run):
                for invalid in ("99", "0500", "5001", "\u0663\u0660\u0660"):
                    with self.subTest(invalid=invalid), self.assertRaises(SystemExit):
                        target.main([*invocation, "--show-final-ms", invalid])
                with self.assertRaises(SystemExit):
                    target.main(["--decoder", str(path), "--list-adapters", "--show-final-ms", "100"])
                read.assert_not_called()
                run.assert_not_called()
                self.assertEqual(target.main([*invocation, "--show-final-ms", "5000"]), 0)
                run.assert_called_once_with(path, ["--show-reference-bgra60", "2", "5000"],
                                            b"pinned pair", timeout=target.PREVIEW_DEADLINE)


if __name__ == "__main__":
    unittest.main(verbosity=2)
