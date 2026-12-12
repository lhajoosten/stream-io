"""Disposable mTLS audio trial. Only synthetic samples on exact loopback."""

import os
from pathlib import Path
import subprocess
import sys
import tempfile

from run_owned_pair import CRATE, prepare


def main():
    if sys.platform != "win32":
        os.umask(0o077)
    with tempfile.TemporaryDirectory(prefix="stream-io-audio-") as temp:
        prepare(Path(temp))
        subprocess.run(
            ["cargo", "test", "--frozen", "-j2", "--features", "loopback-fixture",
             "--test", "audio_trial", "--", "--ignored", "--test-threads=1"],
            cwd=CRATE, env=dict(os.environ, STREAM_IO_FIXTURE_ROOT=temp), check=True,
        )
    if Path(temp).exists():
        raise SystemExit("fixture cleanup failed")
    print("Disposable audio pair removed.")


if __name__ == "__main__":
    try:
        main()
    except (OSError, subprocess.SubprocessError):
        raise SystemExit("Audio pair preparation or verification failed.") from None
