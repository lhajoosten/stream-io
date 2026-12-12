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
    if len(lines) != len(outcomes):
        raise AssertionError(f"{mode}: expected {len(outcomes)} records, got {len(lines)}")
    gpu = mode.startswith("gpu-")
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
    check(executable, "bars", ["accepted"] * 4)
    for case in ("recover", "display", "display-session", "gpu-recover"):
        check(executable, case, ["accepted", "hidden", "hidden", "accepted", "accepted", "accepted"])
    check(executable, "gpu-drop", [
        "accepted", "busy", "accepted", "superseded", "accepted",
        "readiness", "occluded", "other", "accepted", "hidden",
    ])
    check(executable, "gpu-loss", ["accepted"])
    check(executable, "gpu-pace-close", ["accepted"])
    for case in ("escape", "disconnect", "close", "eof"):
        check(executable, case, ["accepted"])
        check(executable, "gpu-" + case, ["accepted"])
