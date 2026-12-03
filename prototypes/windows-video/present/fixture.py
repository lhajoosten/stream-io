"""Write the presenter-owned packed NV12 color-bars fixture, without overwrite."""

import sys
from pathlib import Path

WIDTH, VISIBLE, CODED = 1920, 1080, 1088
BARS = ((16, 128, 128), (235, 128, 128), (63, 102, 240), (32, 240, 118))


def fixture():
    y = bytearray()
    uv = bytearray()
    for row in range(CODED):
        colors = ((235, 16, 240),) * len(BARS) if row >= VISIBLE else (
            BARS if row < VISIBLE // 2 else tuple(reversed(BARS))
        )
        for luma, u, v in colors:
            y.extend(bytes([luma]) * 480)
            if row % 2 == 0:
                uv.extend(bytes([u, v]) * 240)
    assert len(y) == WIDTH * CODED and len(uv) == WIDTH * CODED // 2
    return y + uv


if __name__ == "__main__":
    if len(sys.argv) != 2:
        raise SystemExit("usage: python fixture.py NEW_FILE")
    with Path(sys.argv[1]).open("xb") as target:
        target.write(fixture())
