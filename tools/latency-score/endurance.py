"""Reconcile one offline 1080p60 gameplay attempt and an optional independent repeat."""

import argparse
import hashlib
import json
from pathlib import Path
import re

import delivery
import score


SECONDS = 3600
MODE = {"width": 1920, "height": 1080, "fps": 60}
LIMITS = {"min_fps_tenths": delivery.MIN_FPS_TENTHS, "max_gap_ns": delivery.MAX_GAP_NS,
          "max_drop_percent": delivery.MAX_DROP_PERCENT, "target_ns": score.TARGET_NS}
CONDITIONS = {"manifest", "machines", "drivers", "topology", "workload",
              "display", "codec", "protocol", "procedure"}
ARTIFACTS = {"raw", "calibration", "delivery", "cohort"}
CONTINUITY = {"observed_ns", "reconnects", "process_restarts"}
EVENTS = {"interruptions", "crashes"}
# These observations can directly contradict a required behaviour. In contrast,
# missing qualification or approval is a gap in the evidence for a decision.
OBSERVATIONS = {
    "representative_gameplay", "video_active", "hardware_encode", "hardware_decode",
    "paired", "authenticated", "encrypted_media_and_control", "unauthorized_rejected",
    "audio_started", "audio_sustained", "audio_audible", "audio_stopped",
    "input_active", "key_press_release", "mouse_press_release", "mouse_motion",
    "disconnect_cleanup", "host_teardown", "client_teardown",
}
ATTESTATIONS = {"manifest_approved", "conditions_as_declared", "markers_qualified",
                "clock_qualified", "dropout_method_recorded", "resource_trends_recorded"}
IDENTITY = {"attempt", "operator"}


def read_json(path, limit):
    if not path.is_file() or path.is_symlink():
        raise FileNotFoundError
    with path.open("rb") as source:
        raw = source.read(limit + 1)
    # Bound object expansion before decoding. A 216k-image window uses about
    # 1.08M separators and 216k containers, even with no display omissions.
    if (len(raw) > limit or raw.count(b",") > 1_500_000
            or raw.count(b"[") + raw.count(b"{") > 300_000):
        raise ValueError("input too large")
    digest = hashlib.sha256(raw).hexdigest()
    data = json.loads(raw.decode("utf-8"), object_pairs_hook=score.unique_object,
                      parse_int=score.parse_integer, parse_float=score.reject_noninteger,
                      parse_constant=score.reject_noninteger)
    return data, digest


def read_summary(directory):
    data, digest = read_json(directory / "run.json", 65536)
    score.require_fields(data, IDENTITY | {"scope", "revision", "conditions", "artifacts",
                         "observations", "attestations", "counts", "mode", "limits"}, "run")
    if data["scope"] not in ("simulated", "windows_lan"):
        raise ValueError("invalid scope")
    for section, keys in (("conditions", CONDITIONS), ("artifacts", ARTIFACTS)):
        score.require_fields(data[section], keys, section)
        for value in data[section].values():
            if value is not None and (not isinstance(value, str) or not re.fullmatch("[0-9a-f]{64}", value)):
                raise ValueError("invalid SHA-256")
    revision = data["revision"]
    if revision is not None and (not isinstance(revision, str) or not re.fullmatch("[0-9a-f]{40}", revision)):
        raise ValueError("invalid revision")
    for section, keys in (("observations", OBSERVATIONS), ("attestations", ATTESTATIONS)):
        score.require_fields(data[section], keys, section)
        for value in data[section].values():
            if value is not None and type(value) is not bool:
                raise ValueError("invalid attestation")
    for name in IDENTITY:
        if data[name] is not None:
            score.require_uint64(data[name], name)
    for section, keys in (("counts", CONTINUITY | EVENTS | {"audio_dropouts", "valid_probes", "timing_error_ns"}),
                          ("mode", MODE.keys()), ("limits", LIMITS.keys())):
        score.require_fields(data[section], keys, section)
        for key, value in data[section].items():
            if value is not None:
                score.require_uint64(value, key)
    return data, digest


def check_summary(data, failed, gaps):
    for name in IDENTITY | {"revision"}:
        if data[name] is None:
            gaps.add(name)
    for section in ("conditions", "artifacts", "counts", "observations"):
        for name, value in data[section].items():
            if value is None:
                gaps.add(f"{section}.{name}")
    for name, observed in data["observations"].items():
        if observed is False:
            failed.add(name)
    for name, attested in data["attestations"].items():
        if not attested:
            gaps.add(name)
    for name, expected in MODE.items():
        if data["mode"][name] is None:
            gaps.add(name)
        elif data["mode"][name] != expected:
            failed.add(name)
    if data["limits"] != LIMITS:
        gaps.add("unsupported_or_missing_limits")
    counts = data["counts"]
    # C2 needs distinct anchors on either side and a separate holdout.
    if (counts["valid_probes"] or 0) < 3:
        gaps.add("clock_probes")
    for name in EVENTS | {"reconnects", "process_restarts"}:
        if counts[name]:
            failed.add(name)
    if counts["observed_ns"] is not None and counts["observed_ns"] < SECONDS * delivery.SECOND:
        failed.add("short_run")


def read_ledger(directory, data, name, gaps):
    expected = data["artifacts"][name]
    if expected is None:
        return None
    try:
        ledger, digest = read_json(directory / (name + ".json"), 32 * 1024 * 1024)
    except FileNotFoundError:
        gaps.add("missing_" + name)
        return None
    if digest != expected:
        gaps.add(name + "_digest_mismatch")
        return None
    if not isinstance(ledger, dict):
        raise ValueError("invalid ledger")
    return ledger


def timing_possible(window, frames, error):
    """Find a common mapped origin and ordered capture starts within the bounds."""
    lo, hi = window["client_start_ns"]
    if window["other_first_displays"]:
        # Delivery validation excludes outside IDs between in-window IDs.
        # Only a later ID in the same epoch is known to be post-window.
        last_ids = {}
        for epoch, frame_id in frames:
            last_ids[epoch] = max(last_ids.get(epoch, -1), frame_id)
        duration = window["duration_s"] * delivery.SECOND
        for epoch, frame_id, display in window["other_first_displays"]:
            if epoch in last_ids and frame_id > last_ids[epoch]:
                hi = min(hi, display - duration + error)

    previous_epoch, previous_start = None, 0
    for epoch, frame_id, second, display in sorted(window["matched"]):
        frame = frames[epoch, frame_id]
        # Bound origin + elapsed host capture time, allowing offset drift.
        earliest = display - frame["upper_ns"] - error
        latest = display - frame["lower_ns"] + error
        # The earliest feasible start for this ID must also accommodate
        # all earlier IDs. Display order itself is unconstrained.
        if epoch == previous_epoch:
            earliest = max(earliest, previous_start)
        if earliest > latest:
            return False
        previous_epoch, previous_start = epoch, earliest

        # Host seconds are already nondecreasing by ID. Intersect the
        # origins allowing this start to fall in its half-open second.
        start = second * delivery.SECOND
        lo = max(lo, earliest - (start + delivery.SECOND - 1))
        hi = min(hi, latest - start)
    return lo <= hi


def check_ledgers(data, window, cohort, gaps):
    """Check all eligible identities and outcomes, including the non-displays."""
    for name, ledger in (("delivery", window), ("cohort", cohort)):
        if ledger is None:
            continue
        evidence = ledger["evidence"]
        if evidence["manifest_approved"] != data["attestations"]["manifest_approved"]:
            gaps.add("approval_mismatch")
        if not evidence["measurement_qualified"]:
            gaps.add(name + "_unqualified")
    if window is not None:
        if window["duration_s"] != SECONDS:
            gaps.add("wrong_window")
        for key in CONTINUITY:
            if window["evidence"][key] != data["counts"][key]:
                gaps.add(key + "_mismatch")
    if window is None or cohort is None:
        return
    if window["evidence"]["captured"] != cohort["cohort_size"]:
        gaps.add("cohort_size_mismatch")
    frames = {(frame["stream_epoch"], frame["frame_id"]): frame for frame in cohort["frames"]}
    # Both validators already enforce unique IDs within each ledger.
    if len(frames) != sum(len(window[outcome]) for outcome in delivery.OUTCOMES):
        gaps.add("frame_mismatch")
        return
    for outcome in delivery.OUTCOMES:
        for row in window[outcome]:
            frame = frames.get((row[0], row[1]))
            if frame is None or outcome != frame["outcome"]:
                gaps.add("frame_mismatch")
                return
    error = data["counts"]["timing_error_ns"]
    if (window["client_start_ns"] is not None and error is not None
            and not timing_possible(window, frames, error)):
        gaps.add("timing_mismatch")


def fingerprint(rows):
    """Recognize reserialized observations, ignoring metadata and row order."""
    digest = hashlib.sha256()
    for row in sorted(rows):
        digest.update(repr(row).encode("ascii"))
    return digest.hexdigest()


def compact(report):
    """Leave per-second bins and ordered gaps to delivery.py."""
    del report["observed_host_cohort_bins"]
    client = report["nominal_client"]
    if client:
        del client["unique_bins"], client["gaps_including_edges_ns"]
    return report


def result(failed, gaps):
    if failed:
        return "fail"
    return "unverified" if gaps else "pass"


def assess(directory):
    data, digest = read_summary(directory)
    failed, gaps = set(), set()
    check_summary(data, failed, gaps)
    window = read_ledger(directory, data, "delivery", gaps)
    observations = {}
    client = None
    if window is not None:
        client = compact(delivery.score_delivery(*delivery.validate_delivery(window)))
        observations["delivery"] = fingerprint(
            (outcome, *row) for outcome in delivery.OUTCOMES for row in window[outcome]
        )
    cohort = read_ledger(directory, data, "cohort", gaps)
    latency = None
    if cohort is not None:
        latency = score.score(*score.validate_cohort(cohort))
        observations["cohort"] = fingerprint(
            (row["stream_epoch"], row["frame_id"], row["outcome"], row.get("lower_ns"),
             row.get("upper_ns")) for row in cohort["frames"]
        )
    contradictions = set()
    check_ledgers(data, window, cohort, contradictions)
    gaps.update(contradictions)

    # Keep raw conditional scorer reports for diagnosis. Do not promote
    # measurements with an incompatible manifest, clock or linked ledger.
    qualified = (not contradictions and data["limits"] == LIMITS
                 and data["conditions"]["manifest"] and data["artifacts"]["calibration"]
                 and "clock_probes" not in gaps and data["counts"]["timing_error_ns"] is not None
                 and all(data["attestations"][key] for key in
                         ("manifest_approved", "conditions_as_declared", "markers_qualified", "clock_qualified")))

    decisions = {}
    if client:
        decisions.update(client["conditional_dispositions"])
    if latency:
        decisions["latency"] = latency["conditional_latency_disposition"]
    for criterion, decision in decisions.items():
        if decision == "unverified" or (criterion != "continuity" and not qualified):
            gaps.add(criterion)
        elif decision == "fail":
            failed.add(criterion)
    report = {
        "summary_sha256": digest, "scope": data["scope"], "counts": data["counts"],
        "conditional_result": result(failed, gaps),
        "failed": sorted(failed), "unverified": sorted(gaps),
        "latency": latency, "delivery": client,
    }
    return data, report, observations


def compare(first, second):
    a, original, first_rows = first
    b, repeat, second_rows = second
    gaps = set()
    for name in ("scope", "revision", "mode", "limits"):
        if a[name] != b[name]:
            gaps.add(name + "_changed")
    for name in CONDITIONS:
        if a["conditions"][name] != b["conditions"][name]:
            gaps.add(name + "_changed")
    for name in IDENTITY:
        if a[name] is not None and a[name] == b[name]:
            gaps.add(name + "_not_distinct")
    for name in ARTIFACTS:
        if (a["artifacts"][name] is not None and a["artifacts"][name] == b["artifacts"][name]
                or name in first_rows and first_rows[name] == second_rows.get(name)):
            gaps.add(name + "_not_distinct")
    outcomes = {original["conditional_result"], repeat["conditional_result"]}
    decision = "unverified" if gaps else result("fail" in outcomes, "unverified" in outcomes)
    return {"conditional_result": decision, "comparison_gaps": sorted(gaps)}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("original", type=Path, help="directory with run.json and scorer inputs")
    parser.add_argument("repeat", type=Path, nargs="?", help="independent repeat directory")
    args = parser.parse_args()
    try:
        original = assess(args.original)
        repeat = assess(args.repeat) if args.repeat else None
        report = {"original": original[1], "repeat": repeat[1] if repeat else None,
                  "comparison": compare(original, repeat) if repeat else {
                      "conditional_result": "unverified", "comparison_gaps": ["missing_repeat"]},
                  "hardware_acceptance": "unverified"}
    except (OSError, ValueError, RecursionError):
        parser.exit(2, "Invalid endurance bundle. Check run.json and the scorer inputs.\n")
    print(json.dumps(report, sort_keys=True, indent=2))


if __name__ == "__main__":
    main()
