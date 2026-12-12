"""Bound each synthetic Win32 child and check the production receipt pipe."""

import re
import subprocess
import sys
from pathlib import Path


def check(binary, mode, outcomes):
    # Only normal completion receives the matching END1 count. Other modes
    # either cancel locally or exercise an unexpected pipe EOF during playback.
    complete = mode in ("recover", "display", "display-session", "bars", "gpu-recover", "gpu-drop")
    data = b"END1" + len(outcomes).to_bytes(4, "big") if complete else b""
    child = subprocess.run(
        [binary, mode], input=data, stdout=subprocess.PIPE, timeout=15, check=True
    )
    lines = child.stdout.splitlines(keepends=True)
    gpu = mode.startswith("gpu-")
    if complete:
        if not lines or lines.pop() != f"DONE {len(outcomes)}\n".encode("ascii"):
            raise AssertionError(f"{mode}: missing DONE")
        if gpu:
            stats = lines.pop() if lines else b""
            number = rb"(0|[1-9][0-9]*)"
            match = re.fullmatch(b"STATS " + b" ".join([number] * 6) + b"\n", stats)
            if not match or len(stats) >= 96:
                raise AssertionError(f"{mode}: invalid STATS")
            wait, expired, limit, observed, intervals, gap = map(int, match.groups())
            misses = int(mode == "gpu-drop")
            if (expired, limit, observed) != (misses, misses, outcomes.count("accepted")):
                raise AssertionError(f"{mode}: wrong slot or observation counts")
            if intervals >= observed or gap != (2 if intervals else 0) or wait != misses * 16000:
                raise AssertionError(f"{mode}: wrong wait or refresh samples")
    if len(lines) != len(outcomes):
        raise AssertionError(f"{mode}: expected {len(outcomes)} records, got {len(lines)}")
    for tick, (line, outcome) in enumerate(zip(lines, outcomes)):
        marker = "GPU" if gpu else "FRAME"
        suffix = f" {outcome}" if gpu else ""
        pattern = rf"{marker} {tick} ([1-9][0-9]*) (0|[1-9][0-9]*){suffix}\n"
        match = re.fullmatch(pattern.encode("ascii"), line)
        if not match:
            raise AssertionError(f"{mode}: unexpected {marker} record at tick {tick}")
        decoded, presented = map(int, match.groups())
        valid = presented >= decoded if outcome == "accepted" else presented == 0
        if not valid:
            raise AssertionError(f"{mode}: wrong present timestamp at tick {tick}")
    paints = outcomes.count("accepted")
    print(f"player case={mode} frames={len(lines)} paints={paints} teardown=ok", flush=True)


if __name__ == "__main__":
    executable = Path(sys.argv[1]).resolve(strict=True)
    if sys.argv[2:] == ["--desktop-1440"]:
        for case in ("display", "display-session"):
            check(executable, case, ["accepted", "hidden", "hidden", "accepted", "accepted", "accepted"])
        sys.exit(0)
    check(executable, "bars", ["accepted"] * 4)
    for case in ("recover", "display", "display-session", "gpu-recover"):
        check(executable, case, ["accepted", "hidden", "hidden", "accepted", "accepted", "accepted"])
    check(executable, "gpu-drop", [
        "accepted", "busy", "accepted", "superseded", "accepted",
        "readiness", "occluded", "other", "accepted", "hidden", "readiness",
    ])
    check(executable, "gpu-loss", ["accepted"])
    check(executable, "gpu-pace-close", ["accepted"])
    for case in ("escape", "disconnect", "close", "eof"):
        check(executable, case, ["accepted"])
        check(executable, "gpu-" + case, ["accepted"])
