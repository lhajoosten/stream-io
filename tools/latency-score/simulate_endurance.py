"""Generate two disposable simulated hours and run the offline reconciliation CLI."""

import hashlib
import json
from pathlib import Path
import subprocess
import sys
import tempfile

import delivery
import endurance


def digest(text):
    return hashlib.sha256(text.encode("utf-8")).hexdigest()


def simulation(attempt, images=216000):
    """Model 60 Hz with exact identity, no interruptions and +/-1 ms timing error."""
    summary = {
        "scope": "simulated", "attempt": attempt, "operator": attempt, "revision": "a" * 40,
        "mode": dict(endurance.MODE), "limits": dict(endurance.LIMITS),
        "conditions": {key: digest(key) for key in sorted(endurance.CONDITIONS)},
        "artifacts": {"raw": digest(f"raw {attempt}"), "calibration": digest(f"mapping {attempt}"),
                      "delivery": None, "cohort": None},
        "observations": dict.fromkeys(sorted(endurance.OBSERVATIONS), True),
        "attestations": dict.fromkeys(sorted(endurance.ATTESTATIONS), True),
        "counts": {"observed_ns": 3600 * delivery.SECOND, "interruptions": 0, "crashes": 0,
                   "reconnects": 0, "process_restarts": 0, "audio_dropouts": 0,
                   "valid_probes": 36020, "timing_error_ns": 1_000_000},
    }
    frames, matched = [], []
    counts = [0] * 3600
    delay = (8 + attempt) * 1_000_000
    for i in range(images):
        counts[i // 60] += 1
        matched.append([0, i, i // 60, i * delivery.SECOND // 60 + delay])
        frames.append({"stream_epoch": 0, "frame_id": i, "outcome": "matched",
                       "lower_ns": delay - 1_000_000, "upper_ns": delay + 1_000_000})

    window = {
        "duration_s": 3600, "client_start_ns": [0, 0],
        "evidence": {"manifest_approved": True, "measurement_qualified": True,
                     "captured": images, "first_displays": images, "trace_losses": 0,
                     "observed_ns": 3600 * delivery.SECOND, "reconnects": 0, "process_restarts": 0},
        "matched": matched, "dropped": [], "censored": [], "unknown": [], "other_first_displays": [],
        "stage_bins": {key: counts.copy() if key in ("encoded", "decoded") else [0] * 3600
                       for key in delivery.STAGES},
    }
    cohort = {"cohort_size": images, "frames": frames,
              "evidence": {"manifest_approved": True, "measurement_qualified": True,
                           "completeness_limits_met": True}}
    return summary, window, cohort


def write_bundle(path, summary, window, cohort):
    path.mkdir(exist_ok=True)
    for name, data in (("delivery", window), ("cohort", cohort)):
        if data is not None:
            raw = json.dumps(data, separators=(",", ":"))
            (path / (name + ".json")).write_bytes(raw.encode("utf-8"))
            summary["artifacts"][name] = digest(raw)
    (path / "run.json").write_bytes(json.dumps(summary).encode("utf-8"))


def main():
    with tempfile.TemporaryDirectory() as directory:
        original, repeat = Path(directory) / "original", Path(directory) / "repeat"
        write_bundle(original, *simulation(1))
        write_bundle(repeat, *simulation(2))
        subprocess.run([sys.executable, "-B", endurance.__file__, original, repeat], check=True)


if __name__ == "__main__":
    main()
