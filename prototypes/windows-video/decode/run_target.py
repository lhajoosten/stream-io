"""Run the pinned 1080p60 decode experiment on an approved Windows target."""

import argparse
import hashlib
from pathlib import Path
import subprocess
import sys
import tempfile

DEADLINE = 15
PREVIEW_DEADLINE = 20
CONTINUOUS_DEADLINE = 40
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


def preview_duration(value):
    if (len(value) not in (3, 4) or not value.isascii() or not value.isdecimal()
            or value.startswith("0") or not 100 <= int(value) <= 5000):
        raise argparse.ArgumentTypeError("expected 100 to 5000 milliseconds without leading zeros")
    return value


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument("--decoder", type=Path, required=True, help="reviewed x64 decoder .exe")
    mode = parser.add_mutually_exclusive_group(required=True)
    mode.add_argument("--list-adapters", action="store_true")
    mode.add_argument("--adapter-index", type=adapter_index)
    parser.add_argument("--fixture-dir", type=Path, help="directory with the pinned 1080p60 pair")
    display = parser.add_mutually_exclusive_group()
    display.add_argument("--show-final-ms", type=preview_duration,
                         help="opt in to a single final-frame window for 100 to 5000 ms")
    display.add_argument("--show-continuous60", action="store_true",
                         help="opt in to ten seconds of paced synthetic 1080p60 native playback")
    display.add_argument("--show-window60", action="store_true",
                         help="opt in to a resizable ten-second synthetic player check")
    args = parser.parse_args(argv)
    if args.show_final_ms is not None and args.adapter_index is None:
        parser.error("--show-final-ms requires --adapter-index and --fixture-dir")
    if args.show_continuous60 and args.adapter_index is None:
        parser.error("--show-continuous60 requires --adapter-index and --fixture-dir")
    if args.show_window60 and args.adapter_index is None:
        parser.error("--show-window60 requires --adapter-index and --fixture-dir")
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
        if args.show_final_ms is not None:
            return run_native(decoder, ["--show-reference-bgra60", args.adapter_index,
                                        args.show_final_ms], bundle, timeout=PREVIEW_DEADLINE)
        probe = run_native(decoder, ["--probe", args.adapter_index])
        if probe:
            return probe
        if args.show_continuous60 or args.show_window60:
            option = "--show-window60" if args.show_window60 else "--show-continuous60"
            return run_native(decoder, [option, args.adapter_index],
                              bundle, timeout=CONTINUOUS_DEADLINE)
        return run_native(decoder, ["--pre-eos60", args.adapter_index], bundle)
    except subprocess.TimeoutExpired as failure:
        print(f"{failure.cmd[1]}: direct decoder process timed out", file=sys.stderr)
        return 124
    except (OSError, ValueError) as failure:
        print(f"decoder target: {failure}", file=sys.stderr)
        return 2


if __name__ == "__main__":
    sys.exit(main())
