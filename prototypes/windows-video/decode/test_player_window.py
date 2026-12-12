"""Bound each synthetic Win32 child and check the production FRAME pipe."""

import subprocess
import sys
from pathlib import Path


def check(binary, mode, paints):
    # Only normal completion receives the matching END1 count. Other modes
    # either cancel locally or exercise an unexpected pipe EOF during playback.
    complete = mode in ("recover", "display", "display-session", "bars", "gpu-recover", "gpu-drop")
    data = b"END1" + len(paints).to_bytes(4, "big") if complete else b""
    child = subprocess.run(
        [binary, mode], input=data, stdout=subprocess.PIPE, timeout=15, check=True
    )
    lines = child.stdout.splitlines()
    if len(lines) != len(paints):
        raise AssertionError(f"{mode}: expected {len(paints)} FRAME records, got {len(lines)}")
    for tick, (line, painted) in enumerate(zip(lines, paints)):
        marker, index, decoded, paint = line.split()
        if (marker != b"FRAME" or int(index) != tick or int(decoded) <= 0
                or (int(paint) < int(decoded) if painted else int(paint) != 0)):
            raise AssertionError(f"{mode}: unexpected FRAME record at tick {tick}")
    print(f"player case={mode} frames={len(lines)} paints={sum(paints)} teardown=ok", flush=True)


if __name__ == "__main__":
    executable = Path(sys.argv[1]).resolve(strict=True)
    check(executable, "bars", [True] * 4)
    for case in ("recover", "display", "display-session"):
        check(executable, case, [True, False, False, True, True, True])
    check(executable, "gpu-drop", [True, False, True, False])
    check(executable, "gpu-loss", [True])
    check(executable, "gpu-recover", [True, False, False, True, True, True])
    for case in ("escape", "disconnect", "close", "eof"):
        check(executable, case, [True])
        check(executable, "gpu-" + case, [True])
