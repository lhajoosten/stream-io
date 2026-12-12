"""Disposable integration runner. No supplied devices or addresses."""

import argparse
import hashlib
import os
import shutil
from pathlib import Path
import subprocess
import sys
import tempfile

CRATE = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(CRATE.parents[1] / "prototypes" / "lan-video-contract"))


def restrict_access(folder):
    if sys.platform == "win32":
        if folder.is_symlink() or any(folder.iterdir()):
            raise ValueError("Expected an empty temporary directory.")
        # Python 3.13+ may grant Administrators explicit access for mode 0700.
        # Start with inherited ACLs on the EMPTY disposable root, then restrict
        # it to the runner before creating any files. Never reset a profile.
        subprocess.run(["icacls", str(folder), "/reset"], check=True,
                       stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        subprocess.run(
            ["icacls", str(folder), "/inheritance:r", "/grant:r",
             f"{os.environ['USERDOMAIN']}\\{os.environ['USERNAME']}:(OI)(CI)F"],
            check=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
        )


def prepare(folder):
    restrict_access(folder)
    subprocess.run(
        ["cargo", "test", "--frozen", "--features", "loopback-fixture,live-test",
         "--test", "certificates", "--", "--ignored"],
        cwd=CRATE, env=dict(os.environ, STREAM_IO_FIXTURE_ROOT=str(folder)),
        stdout=sys.stderr, check=True,
    )


def prepare_video(bundle, folder, *, check_decode):
    import media_replay_test_harness as media
    import pre_eof_test_harness as decoder

    # Only the existing local generator output and its canonical v1 index.
    for name, size, digest in [
        (media.FIXTURE_NAME, media.FIXTURE_SIZE, media.FIXTURE_SHA256),
        ("synthetic-60.csv", 1926, "d3438b28895849976e046f82c4798d1d40931562b10a3bc22637061299d40419"),
    ]:
        source = bundle / name
        if source.is_symlink() or not source.is_file():
            raise SystemExit("Expected a regular fixture file.")
        with source.open("rb") as stream:
            payload = stream.read(size + 1)
        if len(payload) != size or hashlib.sha256(payload).hexdigest() != digest:
            raise SystemExit("Synthetic fixture pin mismatch.")
        (folder / name).write_bytes(payload)
    if not check_decode:
        return
    reference = decoder.offline_hashes((folder / media.FIXTURE_NAME).read_bytes())
    (folder / "offline.sha256").write_bytes(b"\n".join(reference))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    modes = parser.add_mutually_exclusive_group()
    modes.add_argument("--live-test", action="store_true",
                       help="verify the live trial with disposable codec processes")
    modes.add_argument("--first-run", action="store_true",
                       help="pair by code on loopback and exercise all presets")
    modes.add_argument("--setup-test", type=Path, metavar="BUNDLE",
                       help="verify the separate 600-picture setup process and pipe")
    modes.add_argument("--synthetic-video", type=Path, metavar="BUNDLE",
                        help="also verify only the pinned synthetic 1080p60 fixture")
    args = parser.parse_args()
    if sys.platform != "win32":
        os.umask(0o077)
    features = "loopback-fixture"
    with tempfile.TemporaryDirectory(prefix="stream-io-native-") as temp:
        folder = Path(temp)
        if args.first_run:
            restrict_access(folder)
        else:
            prepare(folder)
        filters = ["--skip", "video::"]
        if args.synthetic_video is not None:
            prepare_video(args.synthetic_video, folder, check_decode=True)
            filters = ["--show-output"]
        elif args.setup_test is not None:
            prepare_video(args.setup_test, folder, check_decode=False)
            features += ",setup-test"
            filters = ["setup::", "--show-output"]
        elif args.live_test or args.first_run:
            features += ",live-test"
            filters = (["live::guided_first_run", "--show-output"] if args.first_run
                       else ["live::", "--skip", "guided_first_run", "--show-output"])
            codecs = folder / "codecs"
            codecs.mkdir()
            encoder = codecs / "video-encode.exe"
            subprocess.run(
                ["rustc", "--edition=2024", "-Dwarnings",
                 CRATE / "tests" / "owned_pair" / "live_codec.rs", "-o", encoder],
                check=True, cwd=codecs,
            )
            shutil.copy(encoder, codecs / "video-decode.exe")
        env = os.environ.copy()
        env["STREAM_IO_FIXTURE_ROOT"] = temp
        if args.first_run:
            subprocess.run(
                ["cargo", "test", "--frozen", "--features", features, "--lib",
                 "first_run::tests", "--", "--ignored", "--test-threads=1"],
                cwd=CRATE, env=env, check=True,
            )
        subprocess.run(
            ["cargo", "test", "--frozen", "--features", features,
             "--test", "owned_pair", "--", "--ignored", "--test-threads=1", *filters],
            cwd=CRATE, env=env, check=True,
        )
    if folder.exists():
        raise SystemExit("fixture cleanup failed")
    print("Disposable native pair removed.")


if __name__ == "__main__":
    try:
        main()
    except (OSError, subprocess.SubprocessError):
        raise SystemExit("Native pair preparation or verification failed.") from None
