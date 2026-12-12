"""Disposable Linux loopback with the pinned video fixture and mock output."""

import os
from pathlib import Path
import subprocess
import sys
import tempfile

OUTPUT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(OUTPUT.parents[1] / "lan-video-contract/native-session/tests"))
from run_owned_pair import prepare, prepare_video  # noqa: E402


def main():
    if not sys.platform.startswith("linux") or len(sys.argv) != 2:
        raise SystemExit("Run on Linux with the pinned synthetic-60 bundle directory.")
    os.umask(0o077)
    with tempfile.TemporaryDirectory(prefix="stream-io-output-") as temp:
        prepare_video(Path(sys.argv[1]), Path(temp), check_decode=False)
        prepare(Path(temp))
        subprocess.run(
            ["cargo", "test", "--frozen", "-j2", "--bin", "stream-io-audio-output",
             "trial::tests::continuity::", "--", "--ignored", "--test-threads=1"],
            cwd=OUTPUT, env=dict(os.environ, STREAM_IO_FIXTURE_ROOT=temp), check=True,
        )
    if Path(temp).exists():
        raise SystemExit("Fixture cleanup failed.")
    print("Disposable audio and video pairs removed.")


if __name__ == "__main__":
    try:
        main()
    except (OSError, subprocess.SubprocessError):
        raise SystemExit("Disposable output check failed.") from None
