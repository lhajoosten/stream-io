"""Score one reconciled capture cohort using exact integer nanoseconds."""

import argparse
import json
from pathlib import Path
import sys


TARGET_NS = 50_000_000
MAX_UINT64 = (1 << 64) - 1
EVIDENCE_FIELDS = (
    "manifest_approved",
    "measurement_qualified",
    "completeness_limits_met",
)
FRAME_FIELDS = {"stream_epoch", "frame_id", "outcome"}
OUTCOME_FIELDS = {
    "matched": {"lower_ns", "upper_ns"},
    "dropped": set(),
    "censored": {"lower_ns"},
    "unknown": set(),
}


def unique_object(pairs):
    result = {}
    for key, value in pairs:
        if key in result:
            raise ValueError(f"duplicate JSON key {key!r}")
        result[key] = value
    return result


def parse_integer(token):
    if len(token.lstrip("-")) > 20:
        raise ValueError("integer literals may contain at most 20 digits")
    return int(token)


def reject_noninteger(_token):
    raise ValueError("numbers must use JSON integer syntax")


def require_fields(value, expected, label):
    if not isinstance(value, dict):
        raise ValueError(f"{label} must be an object")
    missing = expected - value.keys()
    extra = value.keys() - expected
    if missing or extra:
        raise ValueError(f"{label} has missing fields {sorted(missing)!r} and extra fields {sorted(extra)!r}")


def require_uint64(value, label):
    if type(value) is not int or not 0 <= value <= MAX_UINT64:
        raise ValueError(f"{label} must be a nonnegative 64-bit integer")
    return value


def read_cohort(path):
    cohort = json.loads(
        path.read_text(encoding="utf-8"),
        object_pairs_hook=unique_object,
        parse_int=parse_integer,
        parse_float=reject_noninteger,
        parse_constant=reject_noninteger,
    )
    return validate_cohort(cohort)


def validate_cohort(cohort):
    require_fields(cohort, {"cohort_size", "evidence", "frames"}, "cohort")
    size = cohort["cohort_size"]
    if size is not None:
        require_uint64(size, "cohort_size")
    evidence = cohort["evidence"]
    require_fields(evidence, set(EVIDENCE_FIELDS), "evidence")
    for field in EVIDENCE_FIELDS:
        if type(evidence[field]) is not bool:
            raise ValueError(f"evidence.{field} must be a boolean")

    frames = cohort["frames"]
    if not isinstance(frames, list):
        raise ValueError("frames must be an array")
    if size is not None and size != len(frames):
        raise ValueError("cohort_size must equal the number of frame rows")

    seen = set()
    intervals_by_outcome = {outcome: [] for outcome in OUTCOME_FIELDS}
    for index, frame in enumerate(frames):
        label = f"frames[{index}]"
        if not isinstance(frame, dict):
            raise ValueError(f"{label} must be an object")
        outcome = frame.get("outcome")
        if not isinstance(outcome, str) or outcome not in OUTCOME_FIELDS:
            raise ValueError(f"{label}.outcome must be one of {', '.join(OUTCOME_FIELDS)}")
        require_fields(frame, FRAME_FIELDS | OUTCOME_FIELDS[outcome], label)
        epoch = require_uint64(frame["stream_epoch"], f"{label}.stream_epoch")
        frame_id = require_uint64(frame["frame_id"], f"{label}.frame_id")
        identity = (epoch, frame_id)
        if identity in seen:
            raise ValueError(f"{label} duplicates stream_epoch/frame_id {identity}")
        seen.add(identity)

        lower = 0 if outcome == "unknown" else None
        upper = None
        if "lower_ns" in frame:
            lower = require_uint64(frame["lower_ns"], f"{label}.lower_ns")
        if "upper_ns" in frame:
            upper = require_uint64(frame["upper_ns"], f"{label}.upper_ns")
            if lower > upper:
                raise ValueError(f"{label}.lower_ns must not exceed upper_ns")
        intervals_by_outcome[outcome].append((lower, upper))

    return size, evidence, intervals_by_outcome


def ranked_endpoint(endpoints, rank):
    # None represents positive infinity, which sorts after every finite endpoint.
    finite = sorted(endpoint for endpoint in endpoints if endpoint is not None)
    return finite[rank - 1] if rank <= len(finite) else None


def p95_interval(intervals):
    if not intervals:
        return None
    rank = (95 * len(intervals) + 99) // 100
    return {
        "rank": rank,
        "lower_ns": ranked_endpoint((lower for lower, _ in intervals), rank),
        "upper_ns": ranked_endpoint((upper for _, upper in intervals), rank),
    }


def disposition(size, evidence, p95):
    if size is None:
        return "unverified", "cohort_size_unknown"
    if size == 0:
        return "unverified", "empty_cohort"
    if not evidence["manifest_approved"]:
        return "unverified", "manifest_unapproved"
    if not evidence["measurement_qualified"]:
        return "unverified", "measurement_unqualified"
    if p95["lower_ns"] is None or p95["lower_ns"] > TARGET_NS:
        return "fail", "lower_p95_above_target"
    if p95["upper_ns"] is None or p95["upper_ns"] > TARGET_NS:
        return "unverified", "bounds_straddle_target"
    if not evidence["completeness_limits_met"]:
        return "unverified", "completeness_limits_unmet"
    return "pass", "upper_p95_at_or_below_target"


def score(size, evidence, intervals_by_outcome):
    counts = {outcome: len(intervals) for outcome, intervals in intervals_by_outcome.items()}
    all_p95 = None
    matched_p95 = None
    matched_size = None
    if size is not None:
        all_p95 = p95_interval([pair for group in intervals_by_outcome.values() for pair in group])
        matched = intervals_by_outcome["matched"]
        matched_size = len(matched)
        matched_p95 = p95_interval(matched)
        if matched_p95 is not None:
            doubled_midpoints = sorted(lower + upper for lower, upper in matched)
            matched_p95["midpoint_twice_ns"] = doubled_midpoints[matched_p95["rank"] - 1]

    decision, reason = disposition(size, evidence, all_p95)
    return {
        "all_capture": {"sample_size": size, "p95": all_p95},
        "matched_only": {"sample_size": matched_size, "p95": matched_p95},
        "observed_rows": sum(counts.values()),
        "outcome_counts": counts,
        "target_ns": TARGET_NS,
        "evidence": evidence,
        "conditional_latency_disposition": decision,
        "reason": reason,
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("cohort", type=Path, help="UTF-8 JSON file containing one reconciled cohort")
    args = parser.parse_args()
    try:
        cohort = read_cohort(args.cohort)
    except (OSError, ValueError, RecursionError) as error:
        parser.exit(2, f"{parser.prog}: {error}\n")
    print(json.dumps(score(*cohort), indent=2, sort_keys=True))


if __name__ == "__main__":
    main()
