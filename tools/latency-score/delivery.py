"""Score delivery in one reconciled 1080p60 window (measurement protocol C3)."""

import argparse
import json
from pathlib import Path

from score import (
    parse_integer, reject_noninteger, require_fields, require_uint64, unique_object,
)


SECOND = 1_000_000_000
MAX_GAP_NS = 100_000_000
MIN_FPS_TENTHS = 588
MAX_DROP_PERCENT = 1
OUTCOMES = ("matched", "dropped", "censored", "unknown")
STAGES = ("encoded", "decoded", "coalesced", "duplicate_arrivals",
          "reordered_arrivals", "reordered_displays", "repeated_displays")
ATTESTATIONS = {"manifest_approved", "measurement_qualified"}
COUNTERS = {"captured", "first_displays", "trace_losses", "observed_ns",
            "reconnects", "process_restarts"}


def row(values, length):
    if not isinstance(values, list) or len(values) != length:
        raise ValueError("invalid row length")
    for value in values:
        require_uint64(value, "row value")
    return values


def check_capture_order(identities):
    # Within each epoch the fixed host window selects a single interval of IDs.
    previous_epoch = None
    for identity in sorted(identities):
        if identity[0] != previous_epoch:
            previous_epoch = identity[0]
            previous_second = None
            past_window = False
        second = identities[identity]
        if second is None:
            past_window = previous_second is not None
        elif past_window or (previous_second is not None and second < previous_second):
            raise ValueError("inconsistent capture order")
        else:
            previous_second = second


def check_display_order(times, displays, identities, reported):
    if reported is None:
        return
    highest = {}
    counts = [0] * len(reported)
    for time in times:
        identity = displays[time]
        epoch, frame_id = identity
        if frame_id > highest.get(epoch, -1):
            highest[epoch] = frame_id
        else:
            # Outside images affect order, but only host captures own bins.
            second = identities[identity]
            if second is not None:
                counts[second] += 1
    if counts != reported:
        raise ValueError("unreconciled display order")


def read_delivery(path):
    limit = 32 * 1024 * 1024
    with path.open("rb") as source:
        raw = source.read(limit + 1)
    if len(raw) > limit:
        raise ValueError("delivery file too large")
    data = json.loads(raw.decode("utf-8"), object_pairs_hook=unique_object,
                      parse_int=parse_integer, parse_float=reject_noninteger,
                      parse_constant=reject_noninteger)
    return validate_delivery(data)


def validate_delivery(data):
    require_fields(data, {"duration_s", "client_start_ns", "evidence", "stage_bins",
                          "other_first_displays", *OUTCOMES}, "delivery")
    seconds = require_uint64(data["duration_s"], "duration_s")
    if seconds not in (120, 3600):
        raise ValueError("unsupported duration")
    bounds = data["client_start_ns"]
    if bounds is not None:
        lo, hi = row(bounds, 2)
        if lo > hi:
            raise ValueError("inverted bounds")
        require_uint64(hi + seconds * SECOND, "window end")

    evidence = data["evidence"]
    require_fields(evidence, ATTESTATIONS | COUNTERS, "evidence")
    for name in ATTESTATIONS:
        if type(evidence[name]) is not bool:
            raise ValueError("invalid attestation")
    for name in COUNTERS:
        if evidence[name] is not None:
            require_uint64(evidence[name], name)

    bins = data["stage_bins"]
    require_fields(bins, set(STAGES), "stage_bins")
    for counts in bins.values():
        if counts is not None:
            row(counts, seconds)

    bins["captured"] = [0] * seconds
    identities = {}
    displays = {}
    for outcome in (*OUTCOMES, "other_first_displays"):
        rows = data[outcome]
        if not isinstance(rows, list):
            raise ValueError("expected frame array")
        in_cohort = outcome in OUTCOMES
        if in_cohort:
            bins[outcome] = [0] * seconds
        for frame in rows:
            row(frame, 4 if outcome == "matched" else 3)
            identity = (frame[0], frame[1])
            if identity in identities:
                raise ValueError("duplicate identity")
            identities[identity] = frame[2] if in_cohort else None
            if in_cohort:
                second = frame[2]
                if second >= seconds:
                    raise ValueError("capture outside cohort")
                bins["captured"][second] += 1
                bins[outcome][second] += 1
            if outcome in ("matched", "other_first_displays"):
                if frame[-1] in displays:
                    raise ValueError("simultaneous displays on single output")
                displays[frame[-1]] = identity

    check_capture_order(identities)
    times = sorted(displays)
    check_display_order(times, displays, identities, bins["reordered_displays"])
    for name, count in (("captured", sum(bins["captured"])), ("first_displays", len(displays))):
        if evidence[name] is not None and count != evidence[name]:
            raise ValueError("unreconciled count")
    for i in range(seconds):
        counts = [bins[name][i] for name in ("captured", "encoded", "decoded", "matched")
                  if bins[name] is not None]
        if counts != sorted(counts, reverse=True):
            raise ValueError("inconsistent stage counts")
        encoded = bins["encoded"] if bins["encoded"] is not None else bins["captured"]
        if bins["reordered_arrivals"] is not None and bins["reordered_arrivals"][i] > encoded[i]:
            raise ValueError("invalid arrival reordering count")
        for stage, parents in (("coalesced", bins["captured"]), ("duplicate_arrivals", encoded),
                               ("repeated_displays", bins["matched"])):
            if bins[stage] is not None and bins[stage][i] and not parents[i]:
                raise ValueError("stage events without originating images")
    return seconds, bounds, evidence, bins, times


def disposition_across_starts(lo, hi, ranges, inside, outside):
    """Test coverage of [lo, hi] by ordered inclusive integer ranges."""
    covered = lo - 1
    for start, end in ranges:
        if start > hi:
            break
        if start > end or end < lo:
            continue
        if start > covered + 1:
            return "unverified"  # some covered starts and at least one hole
        covered = max(covered, end)
        if covered >= hi:
            return inside
    return outside if covered < lo else "unverified"


def display_metrics(seconds, bounds, displays):
    lo, hi = bounds
    duration = seconds * SECOND
    start = (lo + hi) // 2
    times = [t for t in displays if lo <= t < hi + duration]
    nominal = [t for t in times if start <= t < start + duration]
    bins = [0] * seconds
    for t in nominal:
        bins[(t - start) // SECOND] += 1
    edges = [start, *nominal, start + duration]
    gaps = [b - a for a, b in zip(edges, edges[1:])]

    # A block of N first displays fits in [s, s+D) iff last-D < s <= first.
    required = seconds * MIN_FPS_TENTHS // 10
    passing = ((times[i + required - 1] - duration + 1, times[i])
               for i in range(len(times) - required + 1))
    cadence = disposition_across_starts(lo, hi, passing, "pass", "fail")

    # A gap [a,b] longer than G overlaps [s,s+D] by >G iff a+G-D < s < b-G.
    # Pad the full envelope with its edges so this includes empty windows.
    edges = [lo, *times, hi + duration]
    failing = ((a + MAX_GAP_NS - duration + 1, b - MAX_GAP_NS - 1)
               for a, b in zip(edges, edges[1:]) if b - a > MAX_GAP_NS)
    stall = disposition_across_starts(lo, hi, failing, "fail", "pass")
    return {
        "start_ns": start,
        "unique": len(nominal),
        "unique_per_second": len(nominal) / seconds,
        "unique_bins": bins,
        "gaps_including_edges_ns": gaps,
        "longest_gap_ns": max(gaps),
    }, cadence, stall


def score_delivery(seconds, bounds, evidence, bins, displays):
    totals = {name: None if counts is None else sum(counts) for name, counts in bins.items()}
    elapsed = evidence["observed_ns"]
    interrupts = (evidence["reconnects"], evidence["process_restarts"])
    continuity = "unverified"
    if any(interrupts) or (elapsed is not None and elapsed < seconds * SECOND):
        continuity = "fail"
    elif elapsed is not None and None not in interrupts and evidence["manifest_approved"]:
        continuity = "pass"

    cadence = stall = loss = "unverified"
    nominal = None
    complete = (continuity == "pass" and evidence["measurement_qualified"]
                and evidence["trace_losses"] == 0 and evidence["captured"] is not None
                and evidence["first_displays"] is not None and not totals["unknown"])
    if complete and bounds is not None:
        nominal, cadence, stall = display_metrics(seconds, bounds, displays)
    if complete and totals["captured"] and not totals["censored"] and None not in totals.values():
        loss = ("pass" if 100 * totals["dropped"] <= MAX_DROP_PERCENT * totals["captured"]
                else "fail")

    return {
        "duration_s": seconds,
        "client_start_ns": bounds,
        "evidence": evidence,
        "limits": {"min_fps_tenths": MIN_FPS_TENTHS, "max_gap_ns": MAX_GAP_NS,
                   "max_drop_percent": MAX_DROP_PERCENT},
        "observed_host_cohort_bins": bins,
        "observed_host_cohort_totals": totals,
        "nominal_client": nominal,
        "conditional_dispositions": {"continuity": continuity, "cadence": cadence,
                                     "stall": stall, "permanent_drop": loss},
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("delivery", type=Path, help="UTF-8 JSON with reconciled delivery data")
    args = parser.parse_args()
    try:
        report = score_delivery(*read_delivery(args.delivery))
    except (OSError, ValueError, RecursionError):
        # Do not echo paths, arbitrary keys or input contents from an invalid file.
        parser.exit(2, "Invalid delivery file. Check the schema and ledger counts.\n")
    print(json.dumps(report, sort_keys=True))


if __name__ == "__main__":
    main()
