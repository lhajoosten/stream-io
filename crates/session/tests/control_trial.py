"""Run only loopback control tests, using the existing disposable pair builder."""
import os
from pathlib import Path
import subprocess
import sys
import tempfile

from run_owned_pair import CRATE, prepare


if __name__ == "__main__":
    if sys.platform != "win32":
        os.umask(0o077)
    with tempfile.TemporaryDirectory(prefix="stream-io-control-") as temp:
        folder = Path(temp)
        prepare(folder)
        subprocess.run(
            ["cargo", "test", "--frozen", "-j2", "--features", "loopback-fixture",
             "--lib", "control_trial::tests::", "--", "--ignored", "--test-threads=1"],
            cwd=CRATE, env=dict(os.environ, STREAM_IO_FIXTURE_ROOT=temp), check=True,
        )
    if folder.exists():
        raise SystemExit("fixture cleanup failed")
    print("Disposable control pair removed.")
