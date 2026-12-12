"""Bound one reconciled capture cohort using offline four-stamp QPC probes (C2)."""

import argparse
from bisect import bisect_left, bisect_right
from collections import Counter
import json
from pathlib import Path
import sys
from typing import NamedTuple

import score


SECOND = 1_000_000_000
MAX_LOCAL = 128
MANIFEST = {
    "host_hz", "client_hz", "host_origin", "client_origin", "start", "end",
    "drain_ns", "cutoff", "cadence_ns", "max_gap_ns", "max_width_ns",
    "b_ns", "e_ns", "rho_ppb", "holdout_every",
}
ATTESTATIONS = {"errors_justified", "rate_justified", "clocks_continuous"}


def read_run(path):
    if not path.is_file() or path.is_symlink():
        raise ValueError("expected regular file")
    limit = 32 * 1024 * 1024
    with path.open("rb") as source:
        raw = source.read(limit + 1)
    if (len(raw) > limit or raw.count(b",") > 1_600_000
            or raw.count(b"[") + raw.count(b"{") > 310_000):
        raise ValueError("oversized input")
    return json.loads(raw.decode("utf-8"), object_pairs_hook=score.unique_object,
                      parse_int=score.parse_integer, parse_float=score.reject_noninteger,
                      parse_constant=score.reject_noninteger)


def ceil_div(value, divisor):
    return -(-value // divisor)


class Clock:
    def __init__(self, m):
        score.require_fields(m, MANIFEST, "manifest")
        self.rho = m["rho_ppb"]
        for key in MANIFEST:
            if key != "rho_ppb" or self.rho is not None:
                score.require_uint64(m[key], key)
        if (not all(m[key] for key in ("host_hz", "client_hz", "cadence_ns",
                                       "max_gap_ns", "drain_ns"))
                or m["start"] >= m["end"] or m["holdout_every"] < 2
                or (self.rho is not None and self.rho >= SECOND)):
            raise ValueError("invalid calibration limits")

        # Units per ns. The extra factor of 10^9 keeps ppb * elapsed exact,
        # even across different QPC frequencies and integer-ns limits.
        self.unit = m["host_hz"] * m["client_hz"] * SECOND
        self.host_tick = SECOND * self.unit // m["host_hz"]
        self.client_tick = SECOND * self.unit // m["client_hz"]
        self.host_origin = m["host_origin"]
        self.client_origin = m["client_origin"]
        self.start = self.host(m["start"])
        self.end = self.host(m["end"])
        self.cutoff = self.client(m["cutoff"])
        self.drain = m["drain_ns"] * self.unit
        self.gap = m["max_gap_ns"] * self.unit
        self.width = m["max_width_ns"] * self.unit
        self.b = m["b_ns"] * self.unit
        self.e = m["e_ns"] * self.unit

    def host(self, tick):
        delta = score.require_uint64(tick, "host tick") - self.host_origin
        return score.require_uint64(delta, "host delta") * self.host_tick

    def client(self, tick):
        delta = score.require_uint64(tick, "client tick") - self.client_origin
        return score.require_uint64(delta, "client delta") * self.client_tick

    def ns(self, lo, hi):
        return [lo // self.unit, ceil_div(hi, self.unit)]


class Probe(NamedTuple):
    row: int
    h1: int
    c2: int
    c3: int
    h4: int


def partition(rows, clock, every):
    ids = Counter()
    for row in rows:
        if not isinstance(row, list) or len(row) != 6:
            raise ValueError("invalid probe")
        ids[score.require_uint64(row[0], "probe id")] += 1
    anchors, holdouts, statuses = [], [], []
    previous_send = previous_id = None
    faults = set()
    for index, (number, status, h1, c2, c3, h4) in enumerate(rows):
        if status not in ("ok", "timeout", "ambiguous", "invalid"):
            raise ValueError("unknown probe status")
        for tick in (h1, c2, c3, h4):
            if tick is not None:
                score.require_uint64(tick, "probe tick")
        if status == "ok" and None in (h1, c2, c3, h4):
            raise ValueError("incomplete probe")
        if ids[number] > 1:
            status = "duplicate"
        if status == "ok":
            p = Probe(index, clock.host(h1), clock.client(c2), clock.client(c3), clock.host(h4))
            if p.h1 > p.h4 or p.c2 > p.c3:
                status = "reversed"
                faults.add("clock_order")
            else:
                if previous_id is not None and number <= previous_id:
                    raise ValueError("out of order probe number")
                previous_id = number
                if previous_send is not None and p.h1 < previous_send:
                    faults.add("clock_order")
                previous_send = p.h1
                if number % every == 0:
                    holdouts.append(p)
                    status = "holdout"
                else:
                    anchors.append(p)
                    status = "anchor"
        statuses.append(status)
    return sorted(anchors, key=lambda p: p.h1), holdouts, statuses, faults


def ordered(events):
    """Check all lower observations against all later uppers (including ties)."""
    strongest = None
    for _, upper, value in sorted(events):
        if not upper:
            strongest = value if strongest is None else max(strongest, value)
        elif strongest is not None and strongest > value:
            return False
    return True


def consistent(clock, probes):
    """Check all causal constraints, even far from captures and across long gaps."""
    # Lower observations f(h4) >= c3-b must fit all later uppers f(h1) <= c2+b
    # when host ordering survives the error on both stamps.
    events = [(p.h4 + 2 * clock.b, False, p.c3 - clock.b) for p in probes]
    events.extend((p.h1, True, p.c2 + clock.b) for p in probes)
    if not ordered(events):
        return False

    if clock.rho is not None:
        # In each direction compare every lower with every subsequent upper
        # after subtracting the allowed drift. No quadratic probe-pair scan.
        for sign in (1, -1):
            events = [(sign * p.h4, False, p.c3 - p.h4 - clock.b) for p in probes]
            events.extend((sign * p.h1, True, p.c2 - p.h1 + clock.b) for p in probes)
            if not ordered((stamp, upper, offset + clock.rho * (stamp // SECOND))
                           for stamp, upper, offset in events):
                return False
    return True


def covers(start, end, spans, open_left):
    """Cover [start,end] with (lo,hi] or [lo,hi) spans, including touching spans."""
    through = None
    for lo, hi in sorted(spans):
        if hi <= lo or hi < start:
            continue
        if through is None:
            if lo > start or (lo == start and open_left):
                return False
            through = hi
        elif lo <= through:
            through = max(through, hi)
        else:
            return False
        if through > end or (through == end and open_left):
            return True
    return False


class Mapping:
    def __init__(self, clock, anchors):
        self.clock = clock
        self.anchors = anchors
        self.starts = [p.h1 for p in anchors]

    def continuous(self):
        c = self.clock
        end = c.end + c.drain
        # A usable anchor has both endpoints within the gap and must lie
        # strictly on the requested side after padding.
        before = ((p.h4 + 2 * c.b, p.h1 + c.gap) for p in self.anchors)
        after = ((p.h4 - c.gap, p.h1 - 2 * c.b) for p in self.anchors)
        return (covers(c.start, end, before, open_left=True)
                and covers(c.start, end, after, open_left=False)
                and any(p.h1 > end + 2 * c.b and p.h4 <= end + c.gap
                        and p.c2 >= c.cutoff + c.b
                        for p in self.anchors))

    def at(self, h):
        c = self.clock
        first = bisect_left(self.starts, h - c.gap)
        stop = bisect_right(self.starts, h + c.gap)
        if stop - first > MAX_LOCAL:
            raise ValueError("too many local probes")
        lo = hi = before = after = None
        lo_row = hi_row = None
        for p in self.anchors[first:stop]:
            if p.h4 > h + c.gap:
                continue
            if h - p.h4 > 2 * c.b:
                gap = h - p.h4
                before = gap if before is None else min(before, gap)
                bound = p.c3 - h - c.b
                if lo is None or bound > lo:
                    lo, lo_row = bound, p.row
            if p.h1 - h > 2 * c.b:
                gap = p.h1 - h
                after = gap if after is None else min(after, gap)
                bound = p.c2 - h + c.b
                if hi is None or bound < hi:
                    hi, hi_row = bound, p.row
            if c.rho is not None:
                lower = p.c3 - p.h4 - c.b - c.rho * (abs(h - p.h4) // SECOND)
                upper = p.c2 - p.h1 + c.b + c.rho * (abs(h - p.h1) // SECOND)
                if lo is None or lower > lo:
                    lo, lo_row = lower, p.row
                if hi is None or upper < hi:
                    hi, hi_row = upper, p.row

        if before is None or after is None:
            return None, {"reason": "anchor_gap"}
        if lo > hi:
            return None, {"reason": "empty_intersection"}
        audit = {"offset_ns": c.ns(lo, hi), "width_ns": ceil_div(hi - lo, c.unit),
                 "rows": [lo_row, hi_row],
                 "gaps_ns": [ceil_div(before, c.unit), ceil_div(after, c.unit)]}
        if hi - lo > c.width:
            return None, {**audit, "reason": "excess_width"}
        return (lo, hi), audit


def calibration(mapping, holdouts, faults):
    c = mapping.clock
    if not mapping.continuous():
        faults.add("probe_coverage")
    if not consistent(c, mapping.anchors + holdouts):
        faults.add("inconsistent_clocks")
    if not any(c.start <= p.h1 < c.end for p in holdouts):
        faults.add("missing_holdout")
    checks = []
    for p in holdouts:
        sent, first = mapping.at(p.h1)
        received, last = mapping.at(p.h4)
        compatible = (sent is not None and received is not None
                      and p.h1 + sent[0] <= p.c2 + c.b and p.h4 + received[1] >= p.c3 - c.b)
        if not compatible:
            faults.add("holdout_failed")
        checks.append({"row": p.row, "compatible": compatible, "send": first, "receive": last})

    start, first = mapping.at(c.start)
    end, last = mapping.at(c.end)
    rate = midpoint = origin = None
    if start is None or end is None:
        faults.add("window_mapping")
    else:
        if c.cutoff < c.end + end[1] + c.drain + c.e:
            faults.add("short_drain")
        origin = c.ns(c.start + start[0], c.start + start[1])
        elapsed = c.end - c.start
        change = (sum(end) - sum(start)) * SECOND
        midpoint = [change // (2 * elapsed), ceil_div(change, 2 * elapsed)]
        rate = [(end[0] - start[1]) * SECOND // elapsed,
                ceil_div((end[1] - start[0]) * SECOND, elapsed)]
    return {"start": first, "end": last, "holdouts": checks,
            "apparent_rate_ppb": rate, "apparent_midpoint_ppb": midpoint,
            "client_start_ns": origin}


def frame_bounds(mapping, frames, faults, audit):
    c = mapping.clock
    last_id, displays = {}, set()
    previous = c.start
    output = []
    for row in frames:
        if not isinstance(row, list) or len(row) != 5:
            raise ValueError("invalid frame")
        epoch, number, tick, outcome, display = row
        score.require_uint64(epoch, "epoch")
        score.require_uint64(number, "frame id")
        h = c.host(tick)
        if (number <= last_id.get(epoch, -1) or not previous <= h < c.end
                or outcome not in ("matched", "dropped", "censored", "unknown")):
            raise ValueError("invalid capture ledger")
        last_id[epoch] = number
        previous = h
        d = c.cutoff
        if outcome == "matched":
            d = c.client(display)
            if d > c.cutoff or d in displays:
                raise ValueError("invalid display")
            displays.add(d)
        elif display is not None:
            raise ValueError("unexpected display")
        frame = {"stream_epoch": epoch, "frame_id": number, "outcome": outcome}
        interval, detail = mapping.at(h)
        if interval is None:
            faults.add(detail["reason"])
        elif outcome in ("matched", "censored"):
            lo = d - h - interval[1] - c.e
            hi = d - h - interval[0] + c.e
            if hi < 0:
                detail["reason"] = "negative_latency"
                faults.add("negative_latency")
            else:
                frame["lower_ns"] = max(0, lo // c.unit)
                if outcome == "matched":
                    frame["upper_ns"] = ceil_div(hi, c.unit)
        if audit is not None:
            audit.append(detail)
        output.append(frame)
    # A clock failure can affect the whole run. Keep the denominator and
    # separately established dispositions, never claim a finite timed bound.
    if faults:
        for frame in output:
            if frame["outcome"] in ("censored", "matched"):
                frame["outcome"] = "unknown"
                frame.pop("lower_ns", None)
                frame.pop("upper_ns", None)
    return output


def analyze(data, audit=False):
    score.require_fields(data, {"manifest", "evidence", "cohort_size", "frames", "probes"}, "run")
    for key, limit in (("frames", 250_000), ("probes", 50_000)):
        if not isinstance(data[key], list) or len(data[key]) > limit:
            raise ValueError("invalid row count")
    clock = Clock(data["manifest"])
    evidence = data["evidence"]
    score.require_fields(evidence, ATTESTATIONS | set(score.EVIDENCE_FIELDS), "evidence")
    if not all(type(value) is bool for value in evidence.values()):
        raise ValueError("invalid evidence")
    anchors, holdouts, statuses, faults = partition(
        data["probes"], clock, data["manifest"]["holdout_every"])
    if not evidence["clocks_continuous"]:
        faults.add("clock_discontinuity")
    if not evidence["errors_justified"]:
        faults.add("unjustified_errors")
    if clock.rho is not None and not evidence["rate_justified"]:
        faults.add("unjustified_rate")
        clock.rho = None
    mapping = Mapping(clock, anchors)
    report = calibration(mapping, holdouts, faults)
    report["probe_counts"] = Counter(statuses)
    report["probe_status"] = statuses
    rtts = sorted((p.h4 - p.h1) - (p.c3 - p.c2) for p in anchors + holdouts)
    report["nominal_rtt_p95_ns"] = None
    if rtts:
        p95 = rtts[(95 * len(rtts) - 1) // 100]
        report["nominal_rtt_p95_ns"] = clock.ns(p95, p95)
    details = [] if audit else None
    output = frame_bounds(mapping, data["frames"], faults, details)
    if audit:
        report["frame_mapping"] = details
    report["faults"] = sorted(faults)
    attestations = {key: evidence[key] for key in score.EVIDENCE_FIELDS}
    if faults:
        report["client_start_ns"] = None
        attestations["measurement_qualified"] = False
    cohort = {"cohort_size": data["cohort_size"], "evidence": attestations, "frames": output}
    report["score"] = score.score(*score.validate_cohort(cohort))
    return report, cohort


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("run", type=Path)
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--cohort", action="store_true", help="emit the score.py input instead")
    mode.add_argument("--audit", action="store_true", help="include per-frame mapping diagnostics")
    args = parser.parse_args()
    try:
        report, cohort = analyze(read_run(args.run), args.audit)
    except (OSError, ValueError, RecursionError):
        parser.exit(2, "Invalid calibration file. Check the schema, limits and ledger.\n")
    json.dump(cohort if args.cohort else report, sys.stdout, separators=(",", ":"))
    print()


if __name__ == "__main__":
    main()
