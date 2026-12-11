"""Run the delivery CLI on synthetic, reconciled first-display ledgers."""

import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest


CLI = Path(__file__).with_name("delivery.py")
SECOND = 1_000_000_000
GAP = SECOND // 10
DURATION = 120 * SECOND


def window(seconds=120, times=None):
    if times is None:
        times = (i * SECOND // 60 for i in range(60 * seconds))
    matched, other = [], []
    counts = [0] * seconds
    for i, t in enumerate(times):
        second = t // SECOND
        if second < seconds:
            matched.append([0, i, second, t])
            counts[second] += 1
        else:
            other.append([0, i, t])
    return {
        "duration_s": seconds,
        "client_start_ns": [0, 0],
        "evidence": {
            "manifest_approved": True, "measurement_qualified": True, "trace_losses": 0,
            "captured": len(matched), "first_displays": len(matched) + len(other),
            "observed_ns": seconds * SECOND, "reconnects": 0, "process_restarts": 0,
        },
        "stage_bins": {
            "encoded": counts.copy(), "decoded": counts.copy(), "coalesced": [0] * seconds,
            "duplicate_arrivals": [0] * seconds, "repeated_displays": [0] * seconds,
            "reordered_arrivals": [0] * seconds, "reordered_displays": [0] * seconds,
        },
        "matched": matched, "other_first_displays": other,
        "dropped": [], "censored": [], "unknown": [],
    }


def reclassify(data, outcome, count=1):
    for _ in range(count):
        data[outcome].append(data["matched"].pop()[:3])
        data["evidence"]["first_displays"] -= 1


class DeliveryCLI(unittest.TestCase):
    def run_cli(self, text):
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "delivery.json"
            path.write_text(text, encoding="utf-8")
            return subprocess.run([sys.executable, "-B", str(CLI), str(path)],
                                  text=True, capture_output=True, check=False)

    def report(self, data):
        result = self.run_cli(json.dumps(data))
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(result.stderr, "")
        return json.loads(result.stdout)

    def decisions(self, data):
        return self.report(data)["conditional_dispositions"]

    def assert_rejected(self, data):
        result = self.run_cli(json.dumps(data))
        self.assertEqual(result.returncode, 2, result.stderr)
        self.assertEqual(result.stdout, "")

    def test_outside_images_cannot_split_a_capture_epoch(self):
        data = window(times=[1, 2, 3])
        data["matched"] = [[0, 1, 0, 1], [0, 3, 0, 3]]
        data["other_first_displays"] = [[0, 2, 2]]
        data["evidence"]["captured"] = 2
        for stage in ("encoded", "decoded"):
            data["stage_bins"][stage][0] = 2
        self.assert_rejected(data)
        for epoch, frame_id in ((0, 0), (0, 4), (1, 2)):
            data["other_first_displays"] = [[epoch, frame_id, 4]]
            self.assertEqual(self.report(data)["nominal_client"]["unique"], 3)

    def test_check_display_inversions_by_capture_bin(self):
        data = window(times=[SECOND - 1, SECOND, SECOND + 1])
        data["matched"][0][-1] = SECOND + 2  # order 1, 2, 0
        counts = data["stage_bins"]["reordered_displays"]
        self.assert_rejected(data)
        counts[1] = 1  # correct total but wrong capture second
        self.assert_rejected(data)
        counts[:2] = [1, 0]
        self.assertEqual(self.report(data)["observed_host_cohort_totals"]["reordered_displays"], 1)
        data["stage_bins"]["reordered_displays"] = None
        self.assertEqual(self.decisions(data)["permanent_drop"], "unverified")

    def test_reordering_includes_drain_and_resets_per_epoch(self):
        data = window(times=[DURATION - 2, DURATION - 1, DURATION])
        # A later acquisition displayed first. Both earlier images are behind it.
        data["matched"][0][-1] = DURATION + 1
        data["matched"][1][-1] = DURATION + 2
        data["stage_bins"]["reordered_displays"][-1] = 2
        self.assertEqual(self.decisions(data)["permanent_drop"], "pass")
        data["other_first_displays"][0][0] = 1
        self.assert_rejected(data)
        data["stage_bins"]["reordered_displays"][-1] = 0
        self.assertEqual(self.decisions(data)["permanent_drop"], "pass")

    def test_endurance(self):
        data = window(3600)
        data["client_start_ns"] = [0, SECOND // 1000]
        report = self.report(data)
        self.assertEqual(report["conditional_dispositions"], {
            "cadence": "pass", "stall": "pass", "permanent_drop": "pass", "continuity": "pass",
        })
        client = report["nominal_client"]
        self.assertEqual(client["unique"], 215999)  # first event was before nominal start
        self.assertEqual(len(client["gaps_including_edges_ns"]), 216000)
        self.assertEqual(report["observed_host_cohort_totals"]["matched"], 216000)
        self.assertEqual(report["observed_host_cohort_bins"]["captured"], [60] * 3600)

    def test_distinct_cohorts_and_half_open_bins(self):
        data = window(times=[0, SECOND - 1, SECOND, DURATION - 1, DURATION])
        data["matched"].reverse()
        data["stage_bins"]["repeated_displays"][0] = 51
        data["stage_bins"]["coalesced"][0] = 2
        data["client_start_ns"] = [1, 2]
        report = self.report(data)
        client = report["nominal_client"]
        self.assertEqual(client["start_ns"], 1)
        self.assertEqual(client["unique_bins"], [2] + [0] * 118 + [2])
        self.assertEqual(client["gaps_including_edges_ns"],
                         [SECOND - 2, 1, DURATION - SECOND - 1, 1, 1])
        self.assertEqual(report["observed_host_cohort_totals"]["coalesced"], 2)
        self.assertEqual(report["observed_host_cohort_totals"]["repeated_displays"], 51)
        self.assertEqual(report["observed_host_cohort_bins"]["matched"][:2], [2, 1])

    def test_empty_window(self):
        report = self.report(window(times=[]))
        self.assertEqual(report["nominal_client"]["gaps_including_edges_ns"], [DURATION])
        self.assertEqual(report["conditional_dispositions"]["stall"], "fail")
        self.assertEqual(report["conditional_dispositions"]["cadence"], "fail")
        self.assertEqual(report["conditional_dispositions"]["permanent_drop"], "unverified")

    def test_stall_limit_at_both_edges_and_inside(self):
        times = list(range(GAP, DURATION, GAP))
        self.assertEqual(self.decisions(window(times=times))["stall"], "pass")
        for index in (0, 400, -1):
            changed = times.copy()
            changed.pop(index)
            report = self.report(window(times=changed))
            self.assertEqual(report["nominal_client"]["longest_gap_ns"], GAP * 2)
            self.assertEqual(report["conditional_dispositions"]["stall"], "fail")

    def test_only_interior_starts_meet_stall_limit(self):
        times = list(range(GAP + 5, DURATION - GAP, GAP // 2)) + [DURATION - GAP + 15]
        data = window(times=times)
        for bounds, expected in (([0, 0], "fail"), ([20, 20], "fail"),
                                 ([5, 15], "pass"), ([0, 20], "unverified")):
            data["client_start_ns"] = bounds
            self.assertEqual(self.decisions(data)["stall"], expected)

    def test_only_interior_starts_miss_cadence_limit(self):
        times = [3] + [i * DURATION // 7056 for i in range(1, 7056)] + [DURATION + 11]
        data = window(times=times)
        for bounds, expected in (([0, 3], "pass"), ([4, 11], "fail"),
                                 ([12, 20], "pass"), ([0, 20], "unverified")):
            data["client_start_ns"] = bounds
            decisions = self.decisions(data)
            self.assertEqual(decisions["cadence"], expected)
            self.assertEqual(decisions["stall"], "pass")

    def test_loss_counts_only_confirmed_permanent_drops(self):
        data = window()
        reclassify(data, "dropped", 72)
        self.assertEqual(self.decisions(data)["permanent_drop"], "pass")
        reclassify(data, "dropped")
        self.assertEqual(self.decisions(data)["permanent_drop"], "fail")
        reclassify(data, "censored")
        self.assertEqual(self.decisions(data)["permanent_drop"], "unverified")
        data["stage_bins"]["coalesced"] = None
        reclassify(data, "unknown")
        report = self.report(data)
        self.assertEqual(report["conditional_dispositions"]["cadence"], "unverified")
        self.assertIsNone(report["observed_host_cohort_totals"]["coalesced"])
        self.assertEqual(report["observed_host_cohort_totals"]["dropped"], 73)

    def test_missing_and_unqualified_evidence(self):
        for name, value in (("captured", None), ("first_displays", None), ("trace_losses", 1),
                            ("manifest_approved", False), ("measurement_qualified", False)):
            data = window(times=[1])
            data["evidence"][name] = value
            report = self.report(data)
            self.assertIsNone(report["nominal_client"])
            for criterion in ("cadence", "stall", "permanent_drop"):
                self.assertEqual(report["conditional_dispositions"][criterion], "unverified")
        data = window(times=[1])
        data["client_start_ns"] = None
        data["stage_bins"]["coalesced"] = None
        self.assertEqual(self.decisions(data), {
            "cadence": "unverified", "stall": "unverified",
            "permanent_drop": "unverified", "continuity": "pass",
        })

    def test_interruption_and_missing_continuity(self):
        for name, value in (("reconnects", 1), ("process_restarts", 1), ("observed_ns", DURATION - 1)):
            data = window(times=[1])
            data["evidence"][name] = value
            self.assertEqual(self.decisions(data)["continuity"], "fail")
            data["evidence"][name] = None
            self.assertEqual(set(self.decisions(data).values()), {"unverified"})

    def test_reject_invalid_ledger_without_echoing_input(self):
        data = window(times=[1, 2])
        invalid = [
            {"duration_s": 121}, {"client_start_ns": [3, 2]}, {"client_start_ns": [0, 2**64 - 1]},
            {"private": "private"}, {"matched": [[0, 1, 0, 2]]}, {"evidence": None},
            {"matched": [[0, 1, 0, 1], [0, 1, 0, 2]]},
            {"matched": [[0, 0, 0, 2], [0, 1, 0, 2]]},
            {"matched": [[0, 0, 120, 1], [0, 1, 0, 2]]},
            {"stage_bins": {**data["stage_bins"], "decoded": [1] * 120}},
            {"stage_bins": {**data["stage_bins"], "encoded": [1]}},
            {"stage_bins": {**data["stage_bins"], "repeated_displays": [1] * 120}},
            {"evidence": {**data["evidence"], "manifest_approved": 1}},
            {"evidence": {**data["evidence"], "first_displays": 1}},
        ]
        for number in (-1, 2**64, 0.0, False, "private", float("nan")):
            invalid.append({"client_start_ns": [number, 3]})
        texts = [json.dumps({**data, **changes}) for changes in invalid]
        texts.append('{"duration_s": 120,' + json.dumps(data)[1:])
        reversed_ids = window(times=[0, SECOND])
        reversed_ids["matched"][0][1] = 2
        texts.append(json.dumps(reversed_ids))
        for text in texts:
            result = self.run_cli(text)
            self.assertEqual(result.returncode, 2, result.stderr)
            self.assertEqual(result.stdout, "")
            self.assertNotIn("private", result.stderr)


if __name__ == "__main__":
    unittest.main()
