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
WINDOWED = "player_mode=windowed x=-1400 y=200 width=1120 height=700"
FULLSCREEN = "player_mode=fullscreen x=-1920 y=0 width=1920 height=1080"
WINDOW_COMPLETE = "status=received_window_complete frames=600"
WINDOW_RECEIPT = f"{WINDOWED}\n{TIMING}\n{SUMMARY}\n{WINDOW_COMPLETE}"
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
                launch_error=False, windowed=False):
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
                             lambda: len(children) == cancel_after, windowed=windowed)
        self.assertEqual(len(children), 1 if launch_error else (cancel_after or 2))
        for child in children:
            self.assertIsNotNone(child.returncode)
            self.assertTrue((child.stdout or child.stderr).closed)
        text = capture.getvalue()
        self.assertNotIn("private-", text)
        machine, player = text.split("\n\n")
        self.assertEqual(len(machine.splitlines()), 3)
        self.assertLess(len(machine), 300)
        self.assertLess(len(player), 500)
        self.assertIn("Synthetic 1080p60 (600 pictures)", player)
        view = "windowed" if windowed else "fixed"
        self.assertIn(f"requested_view={view}", machine)
        self.assertIn(f"{view} requested", player)
        self.assertIn("Unverified - host encoding, hardware use, physical refresh, network cause,"
                      " end-to-end latency.", player)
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
                           TIMING, "hardware_decode=unverified", "host_encoding=unverified",
                           "Playback complete", "Authentication confirmed | Transfer 600/600",
                           "Native decode 600 | Distinct GDI blits 600 | Drops 0",
                           "Timing within limits | Stalls 0",
                           "Local playback (start to summary) - 60 distinct GDI blits/s over 10 s",
                           "Check the host result and visible playback separately."):
                self.assertIn(marker, text)

    def test_windowed_received_playback_and_local_toggles(self):
        slow = WINDOW_RECEIPT.replace("within", "outside").replace(
            "cadence_outliers=29", "cadence_outliers=30")
        for prefix, receipt in (("", WINDOW_RECEIPT), (f"{WINDOWED}\n{FULLSCREEN}\n", slow)):
            script = READ + f"print({prefix + receipt!r})"
            code, text = self.execute(decoder=script, windowed=True)
            self.assertEqual(code, 0, text)
            self.assertIn("synthetic_setup=complete", text)
            self.assertIn("received=600", text)
            self.assertIn("distinct_gdi_blits=600", text)
            self.assertIn("hardware_decode=unverified", text)
            self.assertIn("physical_display=unverified", text)
            self.assertNotIn("x=-", text)
            if prefix:
                self.assertIn("timing failure", text)

    def test_wrong_mode_missing_and_mixed_receipts_fail(self):
        for windowed, receipt in (
            (True, RECEIPT),
            (False, WINDOW_RECEIPT),
            (True, WINDOW_RECEIPT.replace(WINDOW_COMPLETE, COMPLETE)),
            (False, RECEIPT.replace(COMPLETE, WINDOW_COMPLETE)),
            (False, f"{WINDOWED}\n{RECEIPT}"),
            (True, WINDOW_RECEIPT.replace(WINDOWED, "")),
            (True, WINDOW_RECEIPT.replace(WINDOWED, FULLSCREEN)),
            (True, WINDOW_RECEIPT.replace(WINDOWED, WINDOWED + " private-suffix")),
            (True, WINDOW_RECEIPT.replace(WINDOW_COMPLETE, "status=window_check_complete frames=600")),
            (True, "window_timing=within_limits\n" + WINDOW_RECEIPT),
            (True, WINDOW_RECEIPT.replace(TIMING, f"{TIMING}\n{FULLSCREEN}")),
            (True, WINDOW_RECEIPT + "\n" + COMPLETE),
            (True, WINDOW_RECEIPT.replace(SUMMARY, "")),
            (True, WINDOW_RECEIPT.replace(TIMING, "")),
            (True, WINDOW_RECEIPT.replace("frames=600", "frames=599")),
        ):
            with self.subTest(windowed=windowed, receipt=receipt):
                code, text = self.execute(decoder=READ + f"print({receipt!r})", windowed=windowed)
                self.assertEqual(code, 1, text)
                self.assertNotIn("Playback complete", text)
                self.assertIn("received_timing=unknown", text)

    def test_window_interrupt_stops_receiver_and_cancel_reaps_both(self):
        interrupted = f"print({WINDOWED!r}, flush=True)\nsys.exit(1)"
        code, text = self.execute(STALL, interrupted, windowed=True)
        self.assertEqual(code, 1, text)
        self.assertIn("Decoder stopped", text)
        code, text = self.execute(STALL, STALL, windowed=True, cancel_after=2)
        self.assertEqual(code, 130, text)
        self.assertIn("Cancelled", text)

    def test_timing_miss_independent_of_completion(self):
        code, text = self.execute(decoder=DECODER.replace("within", "outside").replace(
            "cadence_outliers=29", "cadence_outliers=30"))
        self.assertEqual(code, 0)
        self.assertIn("received_timing=outside_limits", text)
        self.assertIn("Timing outside limits | Stalls 0", text)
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
            # Preserve the last paint timestamp while inflating the tail.
            (dict(elapsed_100ns=2**64 - 1, since_last_blit_100ns=2**64 - 1 - 99_999_500), "within"),
            (dict(elapsed_100ns=1_200_000_001, since_last_blit_100ns=1_100_000_501), "within"),
            (dict(since_last_blit_100ns=100_000_001), "within"),
        ):
            with self.subTest(counters=counters):
                script = DECODER.replace(SUMMARY, summary(**counters)).replace("within", timing)
                code, text = self.execute(decoder=script)
                self.assertEqual(code, 1, text)
                self.assertIn("received_timing=unknown", text)
                self.assertIn("Distinct GDI blits/s unknown", text)
                self.assertIn("Verify the reviewed binaries", text)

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
            (dict(elapsed_100ns=1_200_000_000, since_last_blit_100ns=1_100_000_500), "within"),
        ):
            with self.subTest(counters=counters):
                script = DECODER.replace(SUMMARY, summary(**counters)).replace("within", timing)
                code, text = self.execute(decoder=script)
                self.assertEqual(code, 0, text)
                self.assertIn(f"received_timing={timing}_limits", text)
                self.assertIn(f"Stalls {counters.get('stalls', 0)}", text)

    def test_early_failure_stops_other_child(self):
        for role, laptop, decoder in (
            ("laptop", CONNECT + "sys.exit(1)", STALL),
            ("decoder", STALL, "sys.exit(3)"),
            ("decoder", STALL, DECODER.replace(READ, "") + "sys.exit(4)"),
        ):
            code, text = self.execute(laptop, decoder)
            self.assertEqual(code, 1)
            self.assertIn(role + "_failed", text)
            if role == "decoder":
                self.assertIn("Decoder stopped", text)
                self.assertIn("Confirm the selected adapter", text)
            else:
                self.assertIn("Receiver stopped", text)
                self.assertIn("Check the host result", text)

    def test_premature_clean_exit_stops_other_child(self):
        for laptop, decoder in ((CONNECT, STALL), (STALL, "")):
            code, text = self.execute(laptop, decoder)
            self.assertEqual(code, 1)
            self.assertIn("inconsistent_or_missing_evidence", text)
            if laptop == CONNECT:
                self.assertIn("connection=authenticated received=incomplete_or_unconfirmed", text)
                self.assertIn("Authentication confirmed | Transfer unconfirmed", text)
                self.assertIn("Check the host result and both fixture copies.", text)
            else:
                self.assertIn("Authentication unconfirmed | Transfer unconfirmed", text)
                self.assertIn("Check approvals, pairing pins and the host listener", text)

    def test_launch_failure_after_sink_starts(self):
        code, text = self.execute(decoder=STALL, launch_error=True)
        self.assertEqual(code, 1)
        self.assertIn("launch_failed", text)
        self.assertIn("Verify the approved executable paths", text)

    def test_timeout_and_cancellation_reap_both_children(self):
        # A partial line at kill must not mask timeout as invalid diagnostics.
        code, text = self.execute(decoder='print("half", end="", flush=True)\n' + STALL, limit=0.25)
        self.assertEqual(code, 124)
        self.assertIn("timeout", text)
        self.assertIn("Timed out", text)
        self.assertIn("Confirm the host and listener have stopped.", text)
        for count in (1, 2):
            code, text = self.execute(decoder=STALL, cancel_after=count)
            self.assertEqual(code, 130)
            self.assertIn("cancelled", text)
            self.assertIn("Cancelled", text)
            self.assertIn("Confirm the host and listener have stopped.", text)
            self.assertIn("Timing unknown | Stalls unknown", text)
            self.assertIn("Distinct GDI blits/s unknown", text)

    def test_unconfirmed_cleanup_withholds_all_observations(self):
        capture = io.StringIO()
        with (patch.object(setup.subprocess, "Popen") as start,
              contextlib.redirect_stdout(capture)):
            child = start.return_value
            child.stdout = io.BytesIO((RECEIPT + "\n").encode())
            child.wait.side_effect = subprocess.TimeoutExpired("private-child", 2)
            code = setup.run([], [], lambda: start.called)
        self.assertEqual(code, 1)
        text = capture.getvalue()
        self.assertNotIn("private-", text)
        self.assertIn("Cleanup unconfirmed", text)
        self.assertIn("Stop both setup processes and verify listener closure.", text)
        self.assertIn("Native decode unknown", text)
        self.assertIn("Distinct GDI blits/s unknown", text)
        self.assertNotIn("synthetic_setup=complete", text)

    def test_connection_and_partial_playback_are_distinct(self):
        # On abort the unfinished tail participates in max_gap and stalls.
        partial = summary(distinct_gdi_blits=599, drain_blits=1, drops=1,
                          elapsed_100ns=102_000_000, since_last_blit_100ns=2_000_500,
                          max_gap_100ns=2_000_500, stalls=1)
        code, text = self.execute(LAPTOP, READ + f"print({partial!r})")
        self.assertEqual(code, 1)
        for marker in ("connection=authenticated", "received=600",
                       "native_decoded=600", "distinct_gdi_blits=599", "drops=1",
                       "Playback incomplete", "Native decode 600 | Distinct GDI blits 599 | Drops 1",
                       "Timing unknown | Stalls 1", "58.7255 distinct GDI blits/s over 10.2 s",
                       "Confirm the selected adapter"):
            self.assertIn(marker, text)

    def test_zero_work_and_zero_duration(self):
        for elapsed, rate in ((0, "Distinct GDI blits/s unknown"),
                              (500_000, "0 distinct GDI blits/s over 0.05 s")):
            empty = dict.fromkeys(setup.SUMMARY_FIELDS, 0)
            empty.update(elapsed_100ns=elapsed, since_last_blit_100ns=elapsed,
                         max_gap_100ns=elapsed, unsubmitted=600)
            code, text = self.execute(decoder=READ + f"print({summary(**empty)!r})")
            self.assertEqual(code, 1)
            self.assertIn("Native decode 0 | Distinct GDI blits 0 | Drops 0", text)
            self.assertIn("Timing unknown | Stalls 0", text)
            self.assertIn(rate, text)

    def test_partial_paint_and_deadline_boundaries(self):
        first = dict.fromkeys(setup.SUMMARY_FIELDS, 0)
        first.update(elapsed_100ns=500_000, submitted=1, unsubmitted=599, verified=1,
                     pre_eos_verified=1, distinct_gdi_blits=1, pre_eos_blits=1,
                     peak_pending=1, max_gap_100ns=500_000)
        for changes, rate in (
            ({}, "20"),
            # One failed presentation may end playback after verification.
            (dict(submitted=2, unsubmitted=598, verified=2, pre_eos_verified=2,
                  peak_pending=2, drops=1), "20"),
            (dict(submitted=3, unsubmitted=597, verified=3, pre_eos_verified=3,
                  drops=2), None),
            (dict(submitted=3, unsubmitted=597, verified=2, pre_eos_verified=2,
                  drops=2, pending=1), None),  # peak must include the final failed paint
            (dict(missed_blit_deadlines=1), None),
            (dict(missed_blit_deadlines=1, elapsed_100ns=1_500_000,
                  since_last_blit_100ns=1_000_000, max_gap_100ns=1_000_000), None),
            (dict(elapsed_100ns=1_000_000, max_gap_100ns=1_000_000), "10"),
            (dict(elapsed_100ns=1_000_000, max_gap_100ns=1_000_000,
                  missed_blit_deadlines=1), None),
            (dict(elapsed_100ns=1_000_001, max_gap_100ns=1_000_001,
                  missed_blit_deadlines=1, stalls=1), "9.99999"),
            (dict(elapsed_100ns=166_665, max_gap_100ns=166_665, late_inputs=1), None),
            (dict(elapsed_100ns=166_666, max_gap_100ns=166_666, late_inputs=1), "60.0002"),
        ):
            with self.subTest(changes=changes):
                partial = summary(**(first | changes))
                code, text = self.execute(decoder=READ + f"print({partial!r})")
                self.assertEqual(code, 1)
                if rate is None:
                    self.assertIn("Invalid diagnostics", text)
                    self.assertIn("Distinct GDI blits/s unknown", text)
                else:
                    self.assertIn("Playback incomplete", text)
                    self.assertIn(f"- {rate} distinct GDI blits/s", text)

    def test_draining_after_a_failed_pre_eos_paint_is_impossible(self):
        partial = summary(distinct_gdi_blits=599, pre_eos_blits=597, drops=1)
        code, text = self.execute(decoder=READ + f"print({partial!r})")
        self.assertEqual(code, 1)
        self.assertIn("Invalid diagnostics", text)
        self.assertIn("Distinct GDI blits/s unknown", text)

    def test_conflicting_timing_never_produces_a_rate(self):
        code, text = self.execute(decoder=DECODER.replace("late_inputs=0", "late_inputs=1"))
        self.assertEqual(code, 1)
        self.assertIn("Invalid diagnostics", text)
        self.assertIn("Distinct GDI blits/s unknown", text)
        self.assertIn("Verify the reviewed binaries", text)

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

        def check(laptop, decoder, cancelled, *, windowed):
            self.assertEqual(laptop, [str(self.laptop), "laptop", str(self.bundle)])
            self.assertEqual(windowed, bool(flags))
            self.assertEqual(decoder, [str(self.decoder), expected, "0"])
            self.assertFalse(cancelled())
            signal.getsignal(signal.SIGINT)(signal.SIGINT, None)
            self.assertTrue(cancelled())
            return 130

        for flags, expected in (([], "--show-received60"), (["--windowed"], "--show-received-window60")):
            with patch.object(setup, "run", side_effect=check) as run:
                self.assertEqual(setup.main(self.args + flags), 130)
                run.assert_called_once()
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
            for flag in ("--private-secret", "--window", "--windowed=private-value", "--show-window60"):
                with self.assertRaises(SystemExit):
                    setup.main(self.args + [flag])
            run.assert_not_called()
        self.assertNotIn("private-", err.getvalue())

    @patch.object(setup.sys, "platform", "linux")
    def test_windows_only(self):
        with patch.object(setup, "run") as run, contextlib.redirect_stderr(io.StringIO()):
            self.assertEqual(setup.main(self.args), 2)
            run.assert_not_called()


if __name__ == "__main__":
    unittest.main()
