"""Exercise the normal CLI with synthetic capture cohorts."""

import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest


SCORER = Path(__file__).with_name("score.py")
MS = 1_000_000
EVIDENCE = {
    "manifest_approved": True,
    "measurement_qualified": True,
    "completeness_limits_met": True,
}


def frame(frame_id, outcome, **bounds):
    return {"stream_epoch": 0, "frame_id": frame_id, "outcome": outcome, **bounds}


def matched(frame_id, lower, upper):
    return frame(frame_id, "matched", lower_ns=lower, upper_ns=upper)


def cohort(frames):
    return {"cohort_size": len(frames), "evidence": EVIDENCE.copy(), "frames": frames}


class ScoreCLI(unittest.TestCase):
    def run_cli(self, text):
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "cohort.json"
            path.write_text(text, encoding="utf-8")
            return subprocess.run(
                [sys.executable, str(SCORER), str(path)],
                capture_output=True,
                text=True,
                check=False,
            )

    def score(self, data):
        result = self.run_cli(json.dumps(data))
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(result.stderr, "")
        return json.loads(result.stdout)

    def test_published_100_frame_examples(self):
        cases = (
            (95, "unknown", 45 * MS, 49 * MS, "pass"),
            (94, "unknown", 45 * MS, None, "unverified"),
            (94, "dropped", None, None, "fail"),
        )
        for matches, outcome, lower, upper, decision in cases:
            with self.subTest(matches=matches, outcome=outcome):
                frames = [matched(i, 45 * MS, 49 * MS) for i in range(matches)]
                frames.extend(frame(i, outcome) for i in range(matches, 100))
                result = self.score(cohort(frames))
                self.assertEqual(result["observed_rows"], 100)
                self.assertEqual(result["outcome_counts"]["matched"], matches)
                self.assertEqual(result["outcome_counts"][outcome], 100 - matches)
                self.assertEqual(result["all_capture"], {
                    "sample_size": 100,
                    "p95": {"rank": 95, "lower_ns": lower, "upper_ns": upper},
                })
                self.assertEqual(result["matched_only"], {
                    "sample_size": matches,
                    "p95": {
                        "rank": 91 if matches == 95 else 90,
                        "lower_ns": 45 * MS,
                        "upper_ns": 49 * MS,
                        "midpoint_twice_ns": 94 * MS,
                    },
                })
                self.assertEqual(result["conditional_latency_disposition"], decision)

    def test_three_independent_rankings_use_epoch_scoped_identity(self):
        frames = [matched(i, 20 * MS, 20 * MS) for i in range(18)]
        frames.append(matched(18, 30 * MS, 60 * MS))
        other_epoch = matched(18, 50 * MS, 51 * MS)
        other_epoch["stream_epoch"] = 1
        frames.append(other_epoch)
        result = self.score(cohort(frames))
        self.assertEqual(result, self.score(cohort(list(reversed(frames)))))
        self.assertEqual(result["matched_only"]["p95"], {
            "rank": 19,
            "lower_ns": 30 * MS,
            "upper_ns": 51 * MS,
            "midpoint_twice_ns": 90 * MS,
        })

    def test_cutoff_censored_interval(self):
        for lower, decision in ((50 * MS, "unverified"), (50 * MS + 1, "fail")):
            with self.subTest(lower=lower):
                result = self.score(cohort([frame(0, "censored", lower_ns=lower)]))
                self.assertEqual(result["outcome_counts"]["censored"], 1)
                self.assertEqual(result["all_capture"]["p95"], {
                    "rank": 1,
                    "lower_ns": lower,
                    "upper_ns": None,
                })
                self.assertEqual(result["matched_only"], {"sample_size": 0, "p95": None})
                self.assertEqual(result["conditional_latency_disposition"], decision)

    def test_exact_threshold_and_fractional_midpoint(self):
        target = 50 * MS
        cases = (
            (target, target, "pass"),
            (target - 1, target, "pass"),
            (target, target + 1, "unverified"),
            (target + 1, target + 1, "fail"),
        )
        for lower, upper, decision in cases:
            with self.subTest(lower=lower, upper=upper):
                result = self.score(cohort([matched(0, lower, upper)]))
                self.assertEqual(result["conditional_latency_disposition"], decision)
                self.assertEqual(result["matched_only"]["p95"]["midpoint_twice_ns"], lower + upper)

    def test_exact_large_integer_bounds(self):
        largest = (1 << 64) - 1
        result = self.score(cohort([matched(largest, largest - 1, largest)]))
        self.assertEqual(result["all_capture"]["p95"]["upper_ns"], largest)
        self.assertEqual(result["matched_only"]["p95"]["midpoint_twice_ns"], 2 * largest - 1)

    def test_empty_and_unknown_cohort_sizes(self):
        for size in (0, None):
            with self.subTest(size=size):
                data = cohort([] if size == 0 else [matched(0, 0, 0)])
                data["cohort_size"] = size
                result = self.score(data)
                self.assertEqual(result["all_capture"], {"sample_size": size, "p95": None})
                self.assertEqual(result["matched_only"], {"sample_size": size, "p95": None})
                self.assertEqual(result["observed_rows"], len(data["frames"]))
                self.assertEqual(result["conditional_latency_disposition"], "unverified")

    def test_evidence_gates_decisions(self):
        for field in EVIDENCE:
            for value, expected in (
                (49 * MS, "unverified"),
                (51 * MS, "fail" if field == "completeness_limits_met" else "unverified"),
            ):
                with self.subTest(field=field, bound=value):
                    data = cohort([matched(0, value, value)])
                    data["evidence"][field] = False
                    result = self.score(data)
                    self.assertEqual(result["all_capture"]["p95"]["lower_ns"], value)
                    self.assertEqual(result["conditional_latency_disposition"], expected)

    def test_invalid_cohort_inputs(self):
        valid = cohort([matched(0, 0, 0)])
        cases = (
            ("row count", json.dumps({**valid, "cohort_size": 2})),
            ("boolean count", json.dumps({**valid, "cohort_size": True})),
            ("missing approval", json.dumps({**valid, "evidence": {}})),
            ("string qualification", json.dumps({**valid, "evidence": {**EVIDENCE, "measurement_qualified": "true"}})),
            ("nonarray frames", json.dumps({**valid, "frames": {}})),
            ("duplicate identity", json.dumps(cohort([matched(0, 1, 2), frame(0, "unknown")]))),
            ("oversized identity", json.dumps(cohort([frame(1 << 64, "unknown")]))),
            ("negative epoch", json.dumps(cohort([{**frame(0, "unknown"), "stream_epoch": -1}]))),
            ("boolean identity", json.dumps(cohort([frame(False, "unknown")]))),
            ("unrecognized outcome", json.dumps(cohort([frame(0, "late")]))),
            ("unknown with bounds", json.dumps(cohort([frame(0, "unknown", lower_ns=0)]))),
            ("drop with bounds", json.dumps(cohort([frame(0, "dropped", upper_ns=None)]))),
            ("censored without bound", json.dumps(cohort([frame(0, "censored")]))),
            ("matched without upper", json.dumps(cohort([frame(0, "matched", lower_ns=0)]))),
            ("matched infinite upper", json.dumps(cohort([matched(0, 0, None)]))),
            ("reversed bounds", json.dumps(cohort([matched(0, 2, 1)]))),
            ("negative bound", json.dumps(cohort([matched(0, -1, 0)]))),
            ("decimal bound", json.dumps(cohort([matched(0, 0.0, 0)]))),
            ("string digits", json.dumps(cohort([matched(0, "0", 0)]))),
            ("oversized integer literal", json.dumps(cohort([matched(0, 0, 10**30)]))),
            ("nonstandard infinity", json.dumps(cohort([matched(0, 0, float("inf"))]))),
            ("duplicate JSON key", json.dumps(valid).replace('"frame_id": 0', '"frame_id": 0, "frame_id": 1')),
            ("malformed JSON", "["),
        )
        for case, text in cases:
            with self.subTest(case=case):
                result = self.run_cli(text)
                self.assertEqual(result.returncode, 2, result.stderr)
                self.assertEqual(result.stdout, "")
                self.assertTrue(result.stderr)


if __name__ == "__main__":
    unittest.main()
