"""Portable CLI and pipe tests. Only isolated Python test doubles are launched."""

import contextlib
import io
from pathlib import Path
import signal
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

import run_setup as setup

SUMMARY = (
    "continuous_summary elapsed_100ns=100000000 submitted=600 unsubmitted=0 "
    "verified=600 pre_eos_verified=598 drain_verified=2 distinct_gdi_blits=600 "
    "pre_eos_blits=598 drain_blits=2 pending=0 peak_pending=4 drops=0 late_inputs=0 "
    "missed_blit_deadlines=0 cadence_outliers=29 stalls=0 max_gap_100ns=180000 "
    "since_last_blit_100ns=500"
)
TIMING = "received_timing=within_limits"
COMPLETE = "status=received_complete frames=600"
RECEIPT = f"{TIMING}\n{SUMMARY}\n{COMPLETE}"
CONNECT = 'print("setup test connected", file=sys.stderr, flush=True)\n'
SEND = """
assert sys.stdin.buffer.read() == b''
sys.stdout.buffer.write(bytes(range(256)) * 2048)
sys.stdout.buffer.flush()
"""
FINISH = 'print("setup test received 600 pictures", file=sys.stderr)\n'
LAPTOP = CONNECT + SEND + FINISH
READ = """
assert sys.stdin.buffer.read() == bytes(range(256)) * 2048
"""
DECODER = READ + f"print({RECEIPT!r})\n"
STALL = "time.sleep(30)\n"


def summary(**changes):
    counters = dict(field.split("=") for field in SUMMARY.split()[1:])
    assert changes.keys() <= counters.keys()
    counters.update(changes)
    return "continuous_summary " + " ".join(f"{k}={v}" for k, v in counters.items())


def double(script):
    return [sys.executable, "-I", "-B", "-c", "import sys, time\n" + script]


class ProcessTests(unittest.TestCase):
    def execute(self, laptop=LAPTOP, decoder=DECODER, *, limit=5, cancel_after=None,
                launch_error=False):
        actual_popen = subprocess.Popen
        children = []

        def start(args, **kwargs):
            if launch_error and children:
                raise OSError("private-filename")
            child = actual_popen(args, **kwargs)
            children.append(child)
            return child

        capture = io.StringIO()
        with (patch.object(setup, "WATCHDOG_SECONDS", limit),
              patch.object(setup.subprocess, "Popen", side_effect=start),
              contextlib.redirect_stdout(capture), contextlib.redirect_stderr(capture)):
            code = setup.run(double(laptop), double(decoder),
                             lambda: len(children) == cancel_after)
        self.assertEqual(len(children), 1 if launch_error else (cancel_after or 2))
        for child in children:
            self.assertIsNotNone(child.returncode)
            self.assertTrue((child.stdout or child.stderr).closed)
        text = capture.getvalue()
        self.assertNotIn("private-", text)
        self.assertLess(len(text), 600)
        return code, text

    def test_binary_pipe_backpressure_privacy_and_repeat(self):
        # Fill stdout and stderr *before* reading from the busy media pipe.
        prefix = """
for stream in (sys.stderr, sys.stdout):
    for _ in range(1500):
        stream.buffer.write(b"private-adapter" * 40 + b"\\x80\\r\\n")
    stream.flush()
"""
        for _ in range(2):
            code, text = self.execute(decoder=prefix + DECODER)
            self.assertEqual(code, 0, text)
            for marker in ("synthetic_setup=complete", "connection=authenticated", "received=600",
                           "native_decoded=600", "distinct_gdi_blits=600", "drops=0",
                           TIMING, "hardware_decode=unverified", "host_encoding=unverified"):
                self.assertIn(marker, text)

    def test_timing_miss_independent_of_completion(self):
        code, text = self.execute(decoder=DECODER.replace("within", "outside").replace(
            "cadence_outliers=29", "cadence_outliers=30"))
        self.assertEqual(code, 0)
        self.assertIn("received_timing=outside_limits", text)
        self.assertIn("timing failure", text)

    def test_impossible_counters_never_pass_setup(self):
        for counters, timing in (
            (dict(peak_pending=700), "within"),
            (dict(peak_pending=61, missed_blit_deadlines=60), "outside"),
            (dict(peak_pending=1), "within"),  # two outputs verified during drain
            (dict(peak_pending=8), "within"),  # oldest picture necessarily late
            (dict(max_gap_100ns=2_000_000), "within"),
            (dict(max_gap_100ns=1_000_000, stalls=1), "outside"),
            (dict(max_gap_100ns=1_000_001, stalls=601), "outside"),
            (dict(cadence_outliers=600), "outside"),
            (dict(missed_blit_deadlines=601), "outside"),
            (dict(late_inputs=601), "outside"),
            (dict(max_gap_100ns=0), "within"),
            (dict(elapsed_100ns=1 << 64), "within"),
            (dict(since_last_blit_100ns=100_000_001), "within"),
        ):
            with self.subTest(counters=counters):
                script = DECODER.replace(SUMMARY, summary(**counters)).replace("within", timing)
                code, text = self.execute(decoder=script)
                self.assertEqual(code, 1, text)
                self.assertIn("received_timing=unknown", text)

    def test_queue_and_stall_boundaries(self):
        for counters, timing in (
            (dict(peak_pending=2), "within"),
            (dict(peak_pending=7, max_gap_100ns=1_000_000), "within"),
            (dict(peak_pending=7, max_gap_100ns=1_000_001, stalls=1,
                  missed_blit_deadlines=1), "outside"),
            (dict(peak_pending=60, max_gap_100ns=9_833_334, stalls=1,
                  missed_blit_deadlines=54, cadence_outliers=59), "outside"),
            # Time after the final marker is excluded from playback stalls.
            (dict(elapsed_100ns=102_000_000, since_last_blit_100ns=2_000_500), "within"),
        ):
            with self.subTest(counters=counters):
                script = DECODER.replace(SUMMARY, summary(**counters)).replace("within", timing)
                code, text = self.execute(decoder=script)
                self.assertEqual(code, 0, text)
                self.assertIn(f"received_timing={timing}_limits", text)

    def test_early_failure_stops_other_child(self):
        for role, laptop, decoder in (
            ("laptop", CONNECT + "sys.exit(1)", STALL),
            ("decoder", STALL, "sys.exit(3)"),
            ("decoder", STALL, DECODER.replace(READ, "") + "sys.exit(4)"),
        ):
            code, text = self.execute(laptop, decoder)
            self.assertEqual(code, 1)
            self.assertIn(role + "_failed", text)

    def test_premature_clean_exit_stops_other_child(self):
        for laptop, decoder in ((CONNECT, STALL), (STALL, "")):
            code, text = self.execute(laptop, decoder)
            self.assertEqual(code, 1)
            self.assertIn("inconsistent_or_missing_evidence", text)
            if laptop == CONNECT:
                self.assertIn("connection=authenticated received=incomplete_or_unconfirmed", text)

    def test_launch_failure_after_sink_starts(self):
        code, text = self.execute(decoder=STALL, launch_error=True)
        self.assertEqual(code, 1)
        self.assertIn("launch_failed", text)

    def test_timeout_and_cancellation_reap_both_children(self):
        # A partial line at kill must not mask timeout as invalid diagnostics.
        code, text = self.execute(decoder='print("half", end="", flush=True)\n' + STALL, limit=0.25)
        self.assertEqual(code, 124)
        self.assertIn("timeout", text)
        for count in (1, 2):
            code, text = self.execute(decoder=STALL, cancel_after=count)
            self.assertEqual(code, 130)
            self.assertIn("cancelled", text)

    def test_connection_and_partial_playback_are_distinct(self):
        # On abort the unfinished tail participates in max_gap and stalls.
        partial = summary(distinct_gdi_blits=599, drain_blits=1, drops=1,
                          elapsed_100ns=102_000_000, since_last_blit_100ns=2_000_500,
                          max_gap_100ns=2_000_500, stalls=1)
        code, text = self.execute(LAPTOP, READ + f"print({partial!r})")
        self.assertEqual(code, 1)
        for marker in ("connection=authenticated", "received=600",
                       "native_decoded=600", "distinct_gdi_blits=599", "drops=1"):
            self.assertIn(marker, text)

    def test_corrupt_or_missing_evidence(self):
        for laptop, decoder in (
            (CONNECT + SEND, DECODER), (SEND + FINISH, DECODER),
            (LAPTOP + FINISH, DECODER), (LAPTOP, READ),
            (LAPTOP, DECODER.replace(COMPLETE, "")),
            (LAPTOP, DECODER.replace(TIMING, "")),
            (LAPTOP, DECODER.replace(SUMMARY, "")),
            (LAPTOP, DECODER.replace("late_inputs=0", "late_inputs=1")),
            (LAPTOP, DECODER.replace("verified=600", "verified=599")),
            (LAPTOP, DECODER.replace("gdi_blits=600", "gdi_blits=599")),
            (LAPTOP, DECODER.replace("pending=0", "pending=private-serial")),
            (LAPTOP, DECODER.replace("frames=600", "frames=600 private-path")),
            (LAPTOP, DECODER + f"print({COMPLETE!r})"),
            (LAPTOP, DECODER.replace("print(", "sys.stdout.write(")),
        ):
            with self.subTest(laptop=laptop, decoder=decoder):
                code, text = self.execute(laptop, decoder)
                self.assertEqual(code, 1, text)
                self.assertNotIn("synthetic_setup=complete", text)

    def test_excess_output_stops_both(self):
        for flood in ('print("x"*1000000)', 'print("x\\n"*2200000)'):
            code, text = self.execute(STALL, flood + "\n" + STALL)
            self.assertEqual(code, 1)
            self.assertIn("invalid_diagnostics", text)


class CliTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory(prefix="private-setup test & ")
        self.addCleanup(temp.cleanup)
        self.bundle = Path(temp.name).resolve()
        self.laptop = self.bundle / "stream-io-setup-test.exe"
        self.decoder = self.bundle / "video-decode.exe"
        self.laptop.touch()
        self.decoder.touch()
        self.args = ["--laptop", str(self.laptop), "--decoder", str(self.decoder),
                     "--fixture-dir", str(self.bundle), "--adapter-index", "0"]

    @patch.object(setup.sys, "platform", "win32")
    def test_commands_and_interrupt(self):
        previous = signal.getsignal(signal.SIGINT)

        def check(laptop, decoder, cancelled):
            self.assertEqual(laptop, [str(self.laptop), "laptop", str(self.bundle)])
            self.assertEqual(decoder, [str(self.decoder), "--show-received60", "0"])
            self.assertFalse(cancelled())
            signal.getsignal(signal.SIGINT)(signal.SIGINT, None)
            self.assertTrue(cancelled())
            return 130

        with patch.object(setup, "run", side_effect=check):
            self.assertEqual(setup.main(self.args), 130)
        self.assertIs(signal.getsignal(signal.SIGINT), previous)

    @patch.object(setup.sys, "platform", "win32")
    def test_reject_unsafe_arguments_without_echo(self):
        err = io.StringIO()
        with patch.object(setup, "run") as run, contextlib.redirect_stderr(err):
            for i, bad in ((1, self.laptop.name), (1, str(self.decoder)),
                           (3, str(self.bundle / "private-missing.exe")), (5, str(self.laptop)),
                           (7, "4294967296"), (7, "１２"), (7, "0;private-argument")):
                args = self.args.copy()
                args[i] = bad
                self.assertEqual(setup.main(args), 2)
            with self.assertRaises(SystemExit):
                setup.main(self.args + ["--private-secret"])
            run.assert_not_called()
        self.assertNotIn("private-", err.getvalue())

    @patch.object(setup.sys, "platform", "linux")
    def test_windows_only(self):
        with patch.object(setup, "run") as run, contextlib.redirect_stderr(io.StringIO()):
            self.assertEqual(setup.main(self.args), 2)
            run.assert_not_called()


if __name__ == "__main__":
    unittest.main()
