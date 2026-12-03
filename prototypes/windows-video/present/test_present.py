"""Run exact executable checks without a window or a hardware device."""

import subprocess
import sys
import tempfile
from pathlib import Path

from fixture import fixture


def main():
    binary = Path(sys.argv[1]).resolve(strict=True)
    with tempfile.TemporaryDirectory(prefix="stream-io presenter ") as root:
        good = Path(root) / "synthetic frame.nv12"
        payload = fixture()
        good.write_bytes(payload)

        def run(args, code, marker):
            result = subprocess.run(
                [str(binary), *map(str, args)], capture_output=True, timeout=8, check=False
            )
            if result.returncode != code or marker not in result.stdout + result.stderr:
                raise AssertionError((result.returncode, result.stdout, result.stderr))
            if b"synthetic-gdi-blit" in result.stdout:
                raise AssertionError("hosted CI must not show a window")

        run(("--check-fixture", good), 0, b"scope=headless-synthetic-conversion")
        run(("--check-fixture", Path(root)), 3, b"stage=invalid-synthetic-fixture")
        run(("--show-fixture", good, 99), 2, b"usage:")
        run(("--show-fixture", good, 5001), 2, b"usage:")
        run(("--show-fixture", good, "01e3"), 2, b"usage:")
        run((good,), 2, b"usage:")
        for data in (payload[:-1], payload + b"x", payload[:100] + b"\x00" + payload[101:]):
            wrong = Path(root) / "wrong.nv12"
            wrong.write_bytes(data)
            run(("--show-fixture", wrong, 100), 3, b"stage=invalid-synthetic-fixture")
    print("presenter: fixture and all no-window CLI gates passed")


if __name__ == "__main__":
    main()
