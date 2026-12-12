"""Offline regression tests for linked endurance evidence. All data is simulated."""

import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

from simulate_endurance import simulation, write_bundle


HERE = Path(__file__).parent


def run(script, *args):
    return subprocess.run([sys.executable, "-B", HERE / script, *args],
                          capture_output=True, text=True, check=False)


class EnduranceCLI(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.original = Path(directory.name) / "original"
        self.repeat = Path(directory.name) / "repeat"
        # Tiny ledgers deliberately fail cadence and stall with qualified clocks.
        self.data, self.window, self.cohort = simulation(1, images=2)

    def publish(self):
        write_bundle(self.original, self.data, self.window, self.cohort)

    def report(self, *args):
        process = run("endurance.py", self.original, *args)
        self.assertEqual(process.returncode, 0, process.stderr)
        self.assertEqual(process.stderr, "")
        data = json.loads(process.stdout)
        self.assertEqual(data["hardware_acceptance"], "unverified")
        return data

    def assess(self):
        self.publish()
        return self.report()["original"]

    def reject(self):
        process = run("endurance.py", self.original)
        self.assertEqual(process.returncode, 2)
        self.assertEqual(process.stdout, "")
        self.assertNotIn("sensitive", process.stderr)
        self.assertNotIn("Traceback", process.stderr)

    def test_full_simulated_pair(self):
        process = run("simulate_endurance.py")
        self.assertEqual(process.returncode, 0, process.stderr)
        report = json.loads(process.stdout)
        self.assertEqual(report["comparison"], {"conditional_result": "pass", "comparison_gaps": []})
        self.assertEqual(report["hardware_acceptance"], "unverified")
        for role, upper in (("original", 10_000_000), ("repeat", 11_000_000)):
            attempt = report[role]
            self.assertEqual(attempt["scope"], "simulated")
            self.assertEqual(attempt["conditional_result"], "pass")
            self.assertEqual(attempt["delivery"]["nominal_client"]["unique"], 216000)
            self.assertEqual(attempt["latency"]["all_capture"]["p95"]["upper_ns"], upper)

    def test_standalone_scorers_agree_and_short_ledger_loses_cadence(self):
        attempt = self.assess()
        latency = json.loads(run("score.py", self.original / "cohort.json").stdout)
        delivery = json.loads(run("delivery.py", self.original / "delivery.json").stdout)
        self.assertEqual(attempt["latency"], latency)
        del delivery["observed_host_cohort_bins"]
        del delivery["nominal_client"]["unique_bins"], delivery["nominal_client"]["gaps_including_edges_ns"]
        self.assertEqual(attempt["delivery"], delivery)
        self.assertEqual(attempt["failed"], ["cadence", "stall"])
        self.assertEqual(self.report()["comparison"]["comparison_gaps"], ["missing_repeat"])

    def test_short_run_and_interrupted_cannot_be_erased_by_missing_evidence(self):
        self.cohort = self.window = None
        self.data["counts"].update(observed_ns=3599999999999, reconnects=1, process_restarts=1,
                                   interruptions=1, crashes=1)
        attempt = self.assess()
        self.assertEqual(attempt["conditional_result"], "fail")
        self.assertEqual(attempt["failed"],
                         ["crashes", "interruptions", "process_restarts", "reconnects", "short_run"])
        self.assertIsNone(attempt["latency"])
        self.assertIsNone(attempt["delivery"])

    def test_unavailable_fields_never_mean_zero_or_success(self):
        self.cohort = self.window = None
        self.data["counts"].update(reconnects=None, process_restarts=None, audio_dropouts=None)
        self.data["attestations"]["resource_trends_recorded"] = None
        self.data["observations"]["paired"] = None
        attempt = self.assess()
        self.assertEqual(attempt["conditional_result"], "unverified")
        for gap in ("artifacts.cohort", "artifacts.delivery", "counts.audio_dropouts",
                    "counts.process_restarts", "counts.reconnects", "observations.paired",
                    "resource_trends_recorded"):
            self.assertIn(gap, attempt["unverified"])

    def test_unknown_clock_or_unapproved_limits_do_not_promote_failures(self):
        self.data["attestations"]["clock_qualified"] = False
        self.data["counts"]["valid_probes"] = 0
        attempt = self.assess()
        self.assertEqual(attempt["conditional_result"], "unverified")
        self.assertIn("clock_probes", attempt["unverified"])
        self.data["attestations"]["clock_qualified"] = True
        self.data["counts"]["valid_probes"] = 36020
        self.data["limits"]["max_drop_percent"] = 2
        attempt = self.assess()
        self.assertIn("unsupported_or_missing_limits", attempt["unverified"])
        self.assertEqual(attempt["conditional_result"], "unverified")

    def test_probe_count_must_allow_bracketing_and_holdout(self):
        for probes in (None, 0, 1, 2):
            with self.subTest(probes=probes):
                self.data["counts"]["valid_probes"] = probes
                attempt = self.assess()
                self.assertEqual(attempt["conditional_result"], "unverified")
                self.assertIn("clock_probes", attempt["unverified"])
                self.assertIn("latency", attempt["unverified"])
                self.assertIn("cadence", attempt["unverified"])

    def test_reordered_displays_require_feasible_capture_order(self):
        first, second = self.window["matched"]
        first[3], second[3] = second[3], first[3]
        self.window["stage_bins"]["reordered_displays"][0] = 1
        self.cohort["frames"].reverse()
        self.window["matched"].reverse()
        attempt = self.assess()
        self.assertEqual(attempt["conditional_result"], "unverified")
        self.assertIn("timing_mismatch", attempt["unverified"])

        # A longer first latency permits a genuinely reordered display.
        self.cohort["frames"][1].update(lower_ns=24_000_000, upper_ns=26_000_000)
        self.assertEqual(self.assess()["unverified"], [])

    def test_capture_order_is_per_epoch(self):
        first, second = self.window["matched"]
        first[3], second[3] = second[3], first[3]
        second[0] = self.cohort["frames"][1]["stream_epoch"] = 1
        self.assertEqual(self.assess()["unverified"], [])

    def test_one_mapped_start_must_work_for_all_frames(self):
        self.window["client_start_ns"] = [0, 5_000_000]
        # Frame 0 requires an origin <= 2 ms. Frame 1 requires > 2 ms.
        self.window["matched"][1][3] = 1_013_000_000
        self.assertIn("timing_mismatch", self.assess()["unverified"])
        self.window["matched"][1][3] -= 1
        self.assertEqual(self.assess()["unverified"], [])

    def test_outside_displays_respect_earliest_mapped_end(self):
        for row, frame in zip(self.window["matched"], self.cohort["frames"]):
            row[1] = frame["frame_id"] = row[1] + 1
        self.window["client_start_ns"] = [1_000_000, 2_000_000]
        # Warm-up and another epoch are unconstrained. ID 3 is post-window
        # and just feasible after allowing 1 ms of timing error.
        outside = [[0, 0, 1_000_000], [1, 8, 2_000_000], [0, 3, 3_600_000_000_000]]
        self.window["other_first_displays"] = outside
        self.window["evidence"]["first_displays"] += len(outside)
        self.assertEqual(self.assess()["unverified"], [])
        outside[-1][2] -= 1
        attempt = self.assess()
        self.assertEqual(attempt["conditional_result"], "unverified")
        self.assertIn("timing_mismatch", attempt["unverified"])

    def test_observed_failures_remain_visible(self):
        self.data["mode"]["width"] = 1280
        self.data["observations"].update(paired=False, hardware_decode=False, audio_sustained=False,
                                         mouse_motion=False, disconnect_cleanup=False)
        self.window["evidence"]["reconnects"] = 1
        attempt = self.assess()
        self.assertIn("reconnects_mismatch", attempt["unverified"])
        self.assertEqual(attempt["failed"], ["audio_sustained", "continuity", "disconnect_cleanup",
                                             "hardware_decode", "mouse_motion", "paired", "width"])

    def test_reconciled_drop_fails_both_drop_and_latency(self):
        self.window["dropped"].append(self.window["matched"].pop()[:3])
        self.window["evidence"]["first_displays"] -= 1
        self.cohort["frames"][-1] = {"stream_epoch": 0, "frame_id": 1, "outcome": "dropped"}
        attempt = self.assess()
        self.assertIn("permanent_drop", attempt["failed"])
        self.assertIn("latency", attempt["failed"])

    def test_inconclusive_latency_bounds(self):
        self.cohort["frames"][1]["upper_ns"] = 50_000_001
        attempt = self.assess()
        self.assertIn("latency", attempt["unverified"])
        self.assertEqual(attempt["latency"]["reason"], "bounds_straddle_target")

    def test_same_size_and_counts_but_wrong_identity_or_outcome(self):
        self.cohort["frames"][1]["frame_id"] = 2
        self.assertIn("frame_mismatch", self.assess()["unverified"])
        self.cohort["frames"][1] = {"stream_epoch": 0, "frame_id": 1, "outcome": "unknown"}
        self.assertIn("frame_mismatch", self.assess()["unverified"])

    def test_impossible_display_and_mismatched_approval(self):
        self.window["matched"][1][-1] += 2_000_000_000
        self.cohort["evidence"]["manifest_approved"] = False
        attempt = self.assess()
        self.assertIn("timing_mismatch", attempt["unverified"])
        self.assertIn("approval_mismatch", attempt["unverified"])
        self.assertEqual(attempt["conditional_result"], "unverified")

    def test_changed_conditions_and_attempt_reuse(self):
        self.publish()
        repeat, window, cohort = simulation(2, 2)
        repeat["revision"] = "b" * 40
        repeat["scope"] = "windows_lan"
        repeat["conditions"]["drivers"] = "0" * 64
        write_bundle(self.repeat, repeat, window, cohort)
        report = self.report(self.repeat)
        self.assertEqual(report["comparison"]["comparison_gaps"],
                         ["drivers_changed", "revision_changed", "scope_changed"])
        self.assertEqual(report["comparison"]["conditional_result"], "unverified")
        self.assertEqual(report["original"]["conditional_result"], "fail")
        self.assertEqual(report["repeat"]["conditional_result"], "fail")
        duplicate = self.report(self.original)["comparison"]
        self.assertEqual(duplicate["conditional_result"], "unverified")
        for name in ("operator", "attempt", "raw", "calibration", "delivery", "cohort"):
            self.assertIn(name + "_not_distinct", duplicate["comparison_gaps"])

    def test_reserialized_rows_are_not_an_independent_attempt(self):
        self.publish()
        repeat, _, _ = simulation(2, 2)
        self.window["matched"].reverse()
        self.cohort["frames"].reverse()
        write_bundle(self.repeat, repeat, self.window, self.cohort)
        comparison = self.report(self.repeat)["comparison"]
        self.assertEqual(comparison["comparison_gaps"], ["cohort_not_distinct", "delivery_not_distinct"])
        self.assertEqual(comparison["conditional_result"], "unverified")

    def test_wrong_window_and_unknown_cohort(self):
        self.window["duration_s"] = 120
        for key in self.window["stage_bins"]:
            self.window["stage_bins"][key] = self.window["stage_bins"][key][:120]
        self.cohort["cohort_size"] = None
        attempt = self.assess()
        self.assertEqual(attempt["conditional_result"], "unverified")
        self.assertIn("wrong_window", attempt["unverified"])
        self.assertIn("cohort_size_mismatch", attempt["unverified"])

    def test_digest_mismatch_and_absent_ledger(self):
        self.publish()
        (self.original / "cohort.json").write_text("null", encoding="utf-8")
        (self.original / "delivery.json").unlink()
        attempt = self.report()["original"]
        self.assertEqual(attempt["conditional_result"], "unverified")
        self.assertEqual(attempt["unverified"], ["cohort_digest_mismatch", "missing_delivery"])

    def test_invalid_inputs_are_bounded_and_redacted(self):
        self.publish()
        summary = self.original / "run.json"
        contents = summary.read_text(encoding="utf-8")
        for invalid in ('{"sensitive":1,' + contents[1:], '{"scope":"sensitive",' + contents[1:],
                        contents.replace('"attempt": 1', '"attempt": true'),
                        contents.replace('"operator": 1', '"operator": 1.0'),
                        contents + " " * 65536):
            summary.write_text(invalid, encoding="utf-8")
            self.reject()
        self.cohort["frames"][0]["sensitive"] = "sensitive"
        self.publish()
        self.reject()


if __name__ == "__main__":
    unittest.main()
