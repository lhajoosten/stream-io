"""Run the pinned 1080p60 decode experiment on an approved Windows target."""

import argparse
import hashlib
from pathlib import Path
import subprocess
import sys
import tempfile

DEADLINE = 15
FIXTURE = (
    ("synthetic-60.csv", 1926, "d3438b28895849976e046f82c4798d1d40931562b10a3bc22637061299d40419"),
    ("synthetic-60.h264", 21243, "b554078b735527a66890672ec2c45586e2554646051d1698ccd8945099d7864a"),
)


def read_pinned_bundle(folder):
    parts = []
    for name, length, digest in FIXTURE:
        path = folder / name
        if not path.is_file():
            raise ValueError(f"{name}: expected a regular file")
        with path.open("rb") as source:
            data = source.read(length + 1)
        if len(data) != length or hashlib.sha256(data).hexdigest() != digest:
            raise ValueError(f"{name}: pinned length or SHA-256 mismatch")
        parts.append(data)
    return b"".join(parts)


def run_native(executable, arguments, payload=None, *, timeout=DEADLINE):
    command = [str(executable), *arguments]
    if payload is None:
        return subprocess.run(command, stdin=subprocess.DEVNULL, timeout=timeout).returncode
    # Inherit a binary file as stdin. A synchronous producer writing into a
    # pipe can block if a native child never reads that pipe.
    with tempfile.TemporaryFile(mode="w+b") as stdin:
        stdin.write(payload)
        stdin.seek(0)
        return subprocess.run(command, stdin=stdin, timeout=timeout).returncode


def adapter_index(value):
    if (len(value) > 10 or not value.isascii() or not value.isdecimal()
            or int(value) > 0xFFFFFFFF):
        raise argparse.ArgumentTypeError("expected an unsigned 32-bit adapter index")
    return str(int(value))


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--decoder", type=Path, required=True, help="reviewed x64 decoder .exe")
    mode = parser.add_mutually_exclusive_group(required=True)
    mode.add_argument("--list-adapters", action="store_true")
    mode.add_argument("--adapter-index", type=adapter_index)
    parser.add_argument("--fixture-dir", type=Path, help="directory with the pinned 1080p60 pair")
    args = parser.parse_args(argv)
    if args.list_adapters == (args.fixture_dir is not None):
        parser.error("supply --fixture-dir with --adapter-index only")
    if sys.platform != "win32":
        parser.error("use this entry point on the approved Windows target")
    try:
        decoder = args.decoder.resolve(strict=True)
        if not decoder.is_file() or decoder.suffix.lower() != ".exe":
            raise ValueError("--decoder must be a regular .exe file")
        if args.list_adapters:
            return run_native(decoder, ["--list-adapters"])
        bundle = read_pinned_bundle(args.fixture_dir)
        print("fixture=verified profile=1080p60 bytes=23169", flush=True)
        probe = run_native(decoder, ["--probe", args.adapter_index])
        if probe:
            return probe
        return run_native(decoder, ["--pre-eos60", args.adapter_index], bundle)
    except subprocess.TimeoutExpired as failure:
        print(f"{failure.cmd[1]}: direct decoder process timed out", file=sys.stderr)
        return 124
    except (OSError, ValueError) as failure:
        print(f"decoder target: {failure}", file=sys.stderr)
        return 2


if __name__ == "__main__":
    sys.exit(main())
