"""Rehearse the calibration and scoring CLIs with synthetic QPC evidence."""

import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest


HERE = Path(__file__).parent
MS = 1_000_000


def example():
    return json.loads((HERE / "calibration-example.json").read_text(encoding="utf-8"))


def cli(script, text, *flags):
    with tempfile.TemporaryDirectory() as directory:
        path = Path(directory) / "run.json"
        path.write_text(text, encoding="utf-8")
        return subprocess.run([sys.executable, "-B", str(HERE / script), str(path), *flags],
                              text=True, capture_output=True, check=False)


class CalibrationCLI(unittest.TestCase):
    def run_json(self, data, *flags, script="calibrate.py"):
        result = cli(script, json.dumps(data), *flags)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(result.stderr, "")
        return json.loads(result.stdout)

    def test_published_asymmetric_example_through_both_clis(self):
        data = example()
        report = self.run_json(data, "--audit")
        self.assertEqual(report["faults"], [])
        self.assertEqual(report["frame_mapping"][0]["offset_ns"], [3 * MS, 6 * MS])
        self.assertEqual(report["nominal_rtt_p95_ns"], [3 * MS, 3 * MS])
        self.assertEqual(report["client_start_ns"], [1013 * MS, 1016 * MS])
        self.assertEqual(report["probe_counts"], {"anchor": 3, "timeout": 1, "holdout": 1})
        self.assertTrue(report["holdouts"][0]["compatible"])
        cohort = self.run_json(data, "--cohort")
        score = self.run_json(cohort, script="score.py")
        self.assertEqual(report["score"], score)
        self.assertEqual(score["all_capture"]["p95"],
                         {"rank": 1, "lower_ns": 48 * MS, "upper_ns": 51 * MS})
        self.assertEqual(score["conditional_latency_disposition"], "unverified")
        self.assertEqual(score["reason"], "bounds_straddle_target")

    def test_all_dispositions_and_cutoff(self):
        data = example()
        data["frames"].extend([[0, 1, 1011, "dropped", None], [0, 2, 1012, "censored", None],
                               [1, 0, 1013, "unknown", None]])
        data["cohort_size"] = 4
        data["manifest"].update(e_ns=501, cutoff=1075)
        cohort = self.run_json(data, "--cohort")
        self.assertEqual(cohort["frames"], [
            {"stream_epoch": 0, "frame_id": 0, "outcome": "matched",
             "lower_ns": 48 * MS - 501, "upper_ns": 51 * MS + 501},
            {"stream_epoch": 0, "frame_id": 1, "outcome": "dropped"},
            {"stream_epoch": 0, "frame_id": 2, "outcome": "censored", "lower_ns": 57 * MS - 501},
            {"stream_epoch": 1, "frame_id": 0, "outcome": "unknown"},
        ])
        self.assertEqual(self.run_json(cohort, script="score.py"), self.run_json(data)["score"])
        data["manifest"]["cutoff"] = 1074
        self.assertIn("short_drain", self.run_json(data)["faults"])
        failed = self.run_json(data, "--cohort")
        self.assertFalse(failed["evidence"]["measurement_qualified"])
        self.assertEqual([row["outcome"] for row in failed["frames"]],
                         ["unknown", "dropped", "unknown", "unknown"])

    def test_unequal_qpc_frequencies_large_origins_outward_rounding(self):
        data = example()
        h, c = 2**63 + 13, 2**61 + 51
        data["manifest"].update(host_hz=3000, host_origin=h, client_hz=7000, client_origin=c,
                                start=h + 3030, end=h + 3054, cutoff=c + 7518)
        for row in data["probes"]:
            for index in (2, 5, 3, 4):
                if row[index] is not None:
                    row[index] = (h + 3 * row[index] if index in (2, 5) else c + 7 * row[index])
        data["frames"] = [[0, 0, h + 3030, "matched", c + 7449]]
        report = self.run_json(data)
        self.assertEqual(report["score"]["all_capture"]["p95"],
                         {"rank": 1, "lower_ns": 48_142_857, "upper_ns": 51_142_858})
        self.assertNotIn(str(h), json.dumps(report))

    def test_drift_and_read_error_intersection(self):
        data = example()
        data["manifest"].update(b_ns=100, e_ns=200, rho_ppb=1_000_000,
                                max_width_ns=4 * MS, cutoff=1075)
        report = self.run_json(data, "--audit")
        self.assertEqual(report["faults"], [])
        self.assertEqual(report["frame_mapping"][0]["offset_ns"], [2_993_900, 6_010_100])
        self.assertEqual(report["score"]["all_capture"]["p95"],
                         {"rank": 1, "lower_ns": 47_989_700, "upper_ns": 51_006_300})
        # A later anchor tightens only the upper bound.
        data["probes"][3][3:5] = [1024, 1026]
        self.assertEqual(self.run_json(data, "--audit")["frame_mapping"][0]["rows"], [0, 3])

    def test_monotonic_only_and_padding(self):
        data = example()
        data["manifest"].update(rho_ppb=None, cutoff=1076, max_width_ns=19 * MS)
        data["evidence"]["rate_justified"] = False
        report = self.run_json(data, "--audit")
        self.assertEqual(report["faults"], [])
        self.assertEqual(report["frame_mapping"][0]["offset_ns"], [-3 * MS, 16 * MS])
        self.assertEqual(report["score"]["all_capture"]["p95"],
                         {"rank": 1, "lower_ns": 38 * MS, "upper_ns": 57 * MS})
        # This probe finishes only 1 ms before capture. Padding must exclude it.
        data["probes"][1] = [2, "ok", 1005, 1011, 1012, 1009]
        data["manifest"].update(b_ns=600000, max_width_ns=21 * MS, cutoff=1077)
        detail = self.run_json(data, "--audit")["frame_mapping"][0]
        self.assertEqual(detail["offset_ns"], [-3_600_000, 16_600_000])
        self.assertEqual(detail["rows"], [0, 3])

    def test_holdout_never_tightens_fit_and_checks_both_ends(self):
        data = example()
        data["probes"][2][3:5] = [1016, 1020]  # exactly +4 ms, withheld
        self.assertEqual(self.run_json(data)["start"]["offset_ns"], [3 * MS, 6 * MS])
        for pair in ([1014, 1020], [1016, 1023]):
            with self.subTest(pair=pair):
                data["probes"][2][3:5] = pair
                report = self.run_json(data)
                self.assertIn("holdout_failed", report["faults"])
                self.assertFalse(report["holdouts"][0]["compatible"])
                self.assertEqual(report["score"]["outcome_counts"]["unknown"], 1)

    def test_rejections_and_discontinuity(self):
        data = example()
        data["probes"].extend([[7, "ambiguous", 1000, 0, 1, 1001],
                               [8, "invalid", None, None, None, None]])
        data["probes"].append(data["probes"][0])
        report = self.run_json(data)
        self.assertEqual(report["probe_counts"]["duplicate"], 2)
        self.assertEqual(report["probe_status"][-3:], ["ambiguous", "invalid", "duplicate"])
        self.assertIn("probe_coverage", report["faults"])
        self.assertIsNone(report["client_start_ns"])
        data = example()
        data["probes"][2][3:5] = [1019, 1018]
        report = self.run_json(data)
        self.assertIn("clock_order", report["faults"])
        self.assertIn("missing_holdout", report["faults"])

    def test_clock_fault_far_outside_frame_neighborhood(self):
        data = example()
        data["probes"].append([7, "ok", 5000, 5000, 5001, 5004])
        self.assertIn("inconsistent_clocks", self.run_json(data)["faults"])
        data["manifest"]["rho_ppb"] = None
        data["probes"][-1][3:5] = [500, 501]
        self.assertIn("inconsistent_clocks", self.run_json(data)["faults"])

    def test_interior_drain_gap_even_with_bracketed_window(self):
        data = example()
        data["manifest"]["max_gap_ns"] = 40 * MS
        report = self.run_json(data)
        self.assertNotIn("window_mapping", report["faults"])
        self.assertIn("probe_coverage", report["faults"])
        self.assertFalse(report["score"]["evidence"]["measurement_qualified"])

    def test_distant_tail_cannot_hide_a_cutoff_gap(self):
        data = example()
        data["manifest"]["cutoff"] = 4000
        data["probes"].append([7, "ok", 5000, 5006, 5007, 5004])
        self.assertIn("probe_coverage", self.run_json(data)["faults"])

    def test_coverage_includes_exact_gap_boundary(self):
        data = example()
        # The next anchor ends exactly 64 ms after the preceding one starts.
        data["manifest"]["max_gap_ns"] = 64 * MS
        self.assertEqual(self.run_json(data)["faults"], [])
        data["manifest"]["max_gap_ns"] -= 1
        self.assertIn("probe_coverage", self.run_json(data)["faults"])

    def test_negative_latency_and_floor(self):
        data = example()
        data["frames"][0][-1] = 1014
        self.assertEqual(self.run_json(data, "--cohort")["frames"][0]["lower_ns"], 0)
        data["frames"][0][-1] = 1012
        report = self.run_json(data)
        self.assertIn("negative_latency", report["faults"])
        self.assertEqual(report["score"]["conditional_latency_disposition"], "unverified")

    def test_evidence_and_width_gates(self):
        for key in example()["evidence"]:
            with self.subTest(key=key):
                data = example()
                data["frames"][0][-1] = 1062
                data["evidence"][key] = False
                report = self.run_json(data)
                self.assertEqual(report["score"]["conditional_latency_disposition"], "unverified")
        data = example()
        data["manifest"]["max_width_ns"] -= 1
        self.assertIn("excess_width", self.run_json(data)["faults"])
        data = example()
        data["cohort_size"] = None
        self.assertEqual(self.run_json(data)["score"]["reason"], "cohort_size_unknown")

    def test_invalid_inputs(self):
        data = example()
        text = json.dumps(data)
        invalid = [
            "[", text.replace('"host_hz": 1000', '"host_hz": 1000, "host_hz": 1'),
            json.dumps({**data, "private-key-example": 123}), json.dumps({**data, "cohort_size": 0}),
            json.dumps({**data, "cohort_size": 2, "frames": data["frames"] * 2}),
            json.dumps({**data, "probes": [[i, "ok", 1000, 1006, 1007, 1004] for i in range(201)]}),
        ]
        for key, value in (("rho_ppb", -1), ("rho_ppb", 1_000_000_000), ("rho_ppb", True),
                           ("e_ns", 1.0), ("b_ns", 1 << 64), ("start", 1011),
                           ("end", 1010), ("host_hz", 0), ("holdout_every", 1)):
            invalid.append(json.dumps({**data, "manifest": {**data["manifest"], key: value}}))
        for probe in ([1, "ok", 0, 0, None, 1], [True, "ok", 0, 0, 0, 1], ["secret"]):
            invalid.append(json.dumps({**data, "probes": [probe]}))
        for row in ([0, 0, 1018, "unknown", None], [0, 0, 1010, "matched", 1075],
                    [0, 0, 1010, "dropped", 1064], [0, 0, 1010, "matched", False]):
            invalid.append(json.dumps({**data, "frames": [row]}))
        for i, bad in enumerate(invalid):
            with self.subTest(case=i):
                result = cli("calibrate.py", bad)
                self.assertEqual(result.returncode, 2)
                self.assertEqual(result.stdout, "")
                self.assertEqual(result.stderr, "Invalid calibration file. Check the schema, limits and ledger.\n")

    def test_synthetic_hour(self):
        data = example()
        start, end = 1000, 3_601_000
        data["manifest"].update(start=start, end=end, drain_ns=2000 * MS, cutoff=end + 2001,
                                cadence_ns=100 * MS, max_gap_ns=300 * MS, holdout_every=5)
        data["probes"] = [[i + 1, "ok", t, t + 1, t + 2, t + 3]
                          for i, t in enumerate(range(0, end + 2301, 100))]
        data["frames"] = [[0, i, start + i * 1000 // 60, "matched", start + i * 1000 // 60 + 12]
                          for i in range(216000)]
        data["cohort_size"] = len(data["frames"])
        report = self.run_json(data)
        self.assertEqual(report["faults"], [])
        self.assertEqual(report["score"]["all_capture"], {
            "sample_size": 216000, "p95": {"rank": 205200, "lower_ns": 11 * MS, "upper_ns": 13 * MS}})
        self.assertEqual(report["score"]["conditional_latency_disposition"], "pass")


if __name__ == "__main__":
    unittest.main()
