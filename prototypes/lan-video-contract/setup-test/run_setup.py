"""Run one approved synthetic LAN setup test on the Windows laptop."""

import argparse
from dataclasses import dataclass
import os
from pathlib import Path
import re
import signal
import subprocess
import sys
import threading
import time

WATCHDOG_SECONDS = 120
MAX_ELAPSED_100NS = WATCHDOG_SECONDS * 10_000_000
MAX_DIAGNOSTICS = 4 * 1024 * 1024  # per stream, including discarded lines
PLAYER_PLACEMENT = re.compile(
    rb"player_mode=(windowed|fullscreen) x=-?\d{1,10} y=-?\d{1,10}"
    rb" width=[1-9]\d{0,9} height=[1-9]\d{0,9}"
)
# ContinuousStats in windows-video/decode/continuous_contract.hpp
PENDING_LIMIT = 60
STALL_GAP = 1_000_000  # 100 ms in 100 ns units
DEADLINE_SLACK = 1_000_000
SUMMARY_FIELDS = (
    "elapsed_100ns submitted unsubmitted verified pre_eos_verified drain_verified "
    "distinct_gdi_blits pre_eos_blits drain_blits pending peak_pending drops late_inputs "
    "missed_blit_deadlines cadence_outliers stalls max_gap_100ns since_last_blit_100ns"
).split()


def synthetic_pts(index):
    return index * 10_000_000 // 60


def check_timing(stats):
    # Local playback is nested inside the launcher's watchdog interval.
    # Bound the summary itself, including time after the last paint.
    elapsed = stats["elapsed_100ns"]
    if elapsed > MAX_ELAPSED_100NS:
        raise ValueError
    # The final gap counts only on incomplete playback. After blit 600,
    # teardown time is reported separately and cannot introduce a stall.
    blits = stats["distinct_gdi_blits"]
    since = stats["since_last_blit_100ns"]
    last = elapsed - since
    tail = since if blits < 600 else 0
    longest = stats["max_gap_100ns"]
    stalls = stats["stalls"]
    paint_stalls = stalls - int(tail > STALL_GAP)
    if not (tail <= longest <= max(last, tail)
            and 0 <= last <= blits * longest
            and (longest > STALL_GAP) == (stalls > 0)
            and 0 <= paint_stalls <= blits
            and paint_stalls * (STALL_GAP + 1) <= last):
        raise ValueError

    # Inputs are paced at their PTS. At peak depth, pending pictures
    # more than six ticks older than the newest input are already late.
    missed = stats["missed_blit_deadlines"]
    last_due = synthetic_pts(blits - 1) if blits else 0
    submitted = stats["submitted"]
    if ((submitted and elapsed < synthetic_pts(submitted - 1))
            or last < last_due or (not missed and last > last_due + DEADLINE_SLACK)
            or stats["peak_pending"] > 7 + missed + stats["drops"]):
        raise ValueError

    # Even the earliest possible N misses require the Nth deadline to
    # have passed. Only actual paints can miss, never the unfinished tail.
    if ((missed and last <= synthetic_pts(missed - 1) + DEADLINE_SLACK)
            or elapsed < synthetic_pts(stats["late_inputs"])):
        raise ValueError

    # Only the first blit lacks a cadence interval. Every subsequent
    # stalled interval necessarily exceeds the cadence tolerance.
    if not (stats["late_inputs"] <= stats["submitted"]
            and missed <= blits
            and stats["cadence_outliers"] <= max(0, blits - 1)
            and paint_stalls <= stats["cadence_outliers"] + 1):
        raise ValueError


def parse_summary(line):
    fields = line.decode("ascii").split()
    if fields[0] != "continuous_summary":
        raise ValueError
    stats = {}
    for key, field in zip(SUMMARY_FIELDS, fields[1:], strict=True):
        name, _, number = field.partition("=")
        if name != key or not number.isdecimal() or len(number) > 20:
            raise ValueError
        stats[key] = int(number)
        if stats[key] >= 1 << 64:
            raise ValueError
    submitted = stats["submitted"]
    verified = stats["verified"]
    blits = stats["distinct_gdi_blits"]
    # Each verified output is presented synchronously before the next
    # output. A failed paint ends playback, including before drain.
    if verified > blits + 1 or (stats["drain_verified"]
                               and stats["pre_eos_verified"] != stats["pre_eos_blits"]):
        raise ValueError
    if not (blits <= verified <= submitted <= 600
            and stats["unsubmitted"] == 600 - submitted
            and stats["pending"] == submitted - verified
            and stats["drops"] == submitted - blits
            and stats["pre_eos_verified"] + stats["drain_verified"] == verified
            and stats["pre_eos_blits"] + stats["drain_blits"] == blits
            and stats["pre_eos_blits"] <= stats["pre_eos_verified"]
            and stats["drain_blits"] <= stats["drain_verified"]
            and (not stats["drain_verified"] or submitted == 600)):
        raise ValueError
    # A submission enters the queue before any output is pulled. All
    # drain outputs and any final failed paint were pending when the
    # final input was accepted. A failed drain paint counts only once.
    final_outputs = max(stats["drain_verified"], verified - blits)
    minimum_peak = max(int(submitted > 0), stats["pending"] + final_outputs)
    if not minimum_peak <= stats["peak_pending"] <= min(submitted, PENDING_LIMIT):
        raise ValueError
    check_timing(stats)
    return stats


def playback_rate(stats):
    elapsed = stats.get("elapsed_100ns")
    if not elapsed:
        return "Distinct GDI blits/s unknown"
    seconds = elapsed / 10_000_000
    rate = stats["distinct_gdi_blits"] / seconds
    return f"{rate:.6g} distinct GDI blits/s over {seconds:.6g} s"


@dataclass
class Evidence:
    windowed: bool = False
    # Each reader owns its fields until that reader finishes.
    connected: bool = False
    received: bool = False
    declined_or_failed: bool = False
    player_started: bool = False
    timing: str = "unknown"
    stats: dict | None = None
    complete: bool = False

    def laptop_line(self, line):
        if self.declined_or_failed or self.received:
            raise ValueError
        if line == b"setup test connected" and not self.connected:
            self.connected = True
        elif line == b"setup test received 600 pictures" and self.connected:
            self.received = True
        elif line == b"setup test failed or declined":
            self.declined_or_failed = True
        else:
            raise ValueError

    def decoder_line(self, line):
        if self.complete:
            raise ValueError
        if line.startswith(b"player_mode="):
            # The first placement is windowed. Subsequent local toggles or
            # display changes do not change the requested setup mode. Discard
            # desktop coordinates along with other private diagnostics.
            placement = PLAYER_PLACEMENT.fullmatch(line)
            if (not self.windowed or self.timing != "unknown" or self.stats is not None
                    or not placement or (not self.player_started and placement[1] != b"windowed")):
                raise ValueError
            self.player_started = True
        elif line.startswith(b"window_timing="):
            raise ValueError  # Local file playback is never a setup result.
        elif line.startswith(b"received_timing="):
            if (self.timing != "unknown" or self.stats is not None
                    or self.windowed != self.player_started):
                raise ValueError
            value = line.split(b"=", 1)[1]
            if value not in (b"within_limits", b"outside_limits"):
                raise ValueError
            self.timing = value.decode("ascii")
        elif line.startswith(b"continuous_summary"):
            if self.stats is not None:
                raise ValueError
            self.stats = parse_summary(line)
        elif line.startswith(b"status="):
            expected = (b"status=received_window_complete frames=600" if self.windowed
                        else b"status=received_complete frames=600")
            if line != expected or self.stats is None or self.timing == "unknown":
                raise ValueError
            self.complete = True

    def consistent_summary(self):
        # A controlled abort can report partial work. A timing verdict or
        # completion marker, however, requires all 600 distinct paints.
        s = self.stats
        if s is None:
            return False
        if not self.complete and self.timing == "unknown":
            return True
        if s["distinct_gdi_blits"] != 600 or not s["pre_eos_blits"]:
            return False
        # Mirror ContinuousStats::within_limits to reject conflicting receipts.
        within = (s["late_inputs"] == s["missed_blit_deadlines"] == s["stalls"] == 0
                  and s["cadence_outliers"] * 20 <= 599)
        return self.timing == "unknown" or within == (self.timing == "within_limits")

    def valid(self):
        return (self.received and self.complete and self.timing != "unknown"
                and self.consistent_summary())

    def result_and_action(self, reason):
        if reason == "cleanup_unconfirmed":
            return "Cleanup unconfirmed", "Stop both setup processes and verify listener closure."
        if reason == "complete":
            if self.timing == "outside_limits":
                return "Playback complete", "Record this as a timing failure."
            return "Playback complete", "Check the host result and visible playback separately."
        if reason == "cancelled":
            return "Cancelled", "Confirm the host and listener have stopped."
        if reason == "timeout":
            return "Timed out", "Confirm the host and listener have stopped."
        if reason == "launch_failed":
            return "Launch failed", "Verify the approved executable paths locally."
        if reason == "invalid_diagnostics" or (self.stats and not self.consistent_summary()):
            return "Invalid diagnostics", "Verify the reviewed binaries on both PCs."
        decoder_check = "Confirm the selected adapter passed the approved decoder check."
        if reason == "decoder_failed":
            return "Decoder stopped", decoder_check
        if not self.connected:
            return "Setup incomplete", "Check approvals, pairing pins and the host listener locally."
        if reason == "laptop_failed":
            return "Receiver stopped", "Check the host result and both fixture copies."
        if not self.received:
            return "Setup incomplete", "Check the host result and both fixture copies."
        if self.stats and self.stats["distinct_gdi_blits"] < 600:
            return "Playback incomplete", decoder_check
        return "Missing evidence", "Verify the reviewed binaries on both PCs."

    def report(self, reason):
        print(f"synthetic_setup={reason}",
              "requested_view=windowed" if self.windowed else "requested_view=fixed",
              "connection=authenticated" if self.connected else "connection=unconfirmed",
              "received=600" if self.received else "received=incomplete_or_unconfirmed")
        if self.stats is not None:
            print(f"native_decoded={self.stats['verified']}",
                  f"distinct_gdi_blits={self.stats['distinct_gdi_blits']}",
                  f"drops={self.stats['drops']}")
        else:
            print("native_decoded=unknown distinct_gdi_blits=unknown")
        print("received_timing=" + (self.timing if reason == "complete" else "unknown"),
              "hardware_decode=unverified host_encoding=unverified physical_display=unverified")
        print()
        self.player_report(reason)

    def player_report(self, reason):
        stats = self.stats if self.consistent_summary() else {}
        result, action = self.result_and_action(reason)
        timing = self.timing.replace("_", " ") if reason == "complete" else "unknown"
        view = "windowed" if self.windowed else "fixed"
        print(f"Synthetic 1080p60 (600 pictures) - {result} - {view} requested")
        print("Authentication", "confirmed" if self.connected else "unconfirmed",
              "| Transfer", "600/600" if self.received else "unconfirmed")
        print("Native decode", stats.get("verified", "unknown"),
              "| Distinct GDI blits", stats.get("distinct_gdi_blits", "unknown"),
              "| Drops", stats.get("drops", "unknown"))
        print("Timing", timing, "| Stalls", stats.get("stalls", "unknown"))
        print("Local playback (start to summary) -", playback_rate(stats))
        print("Unverified - host encoding, hardware use, physical refresh, network cause,"
              " end-to-end latency.")
        print(action)


def drain(stream, consume, invalid):
    # The decoder emits hundreds of KiB of potentially identifying diagnostics.
    # Retain only validated counters. Never accumulate an unterminated line.
    remaining = MAX_DIAGNOSTICS
    try:
        with stream:
            while line := stream.readline(4096):
                remaining -= len(line)
                if remaining < 0 or not line.endswith(b"\n"):
                    raise ValueError
                consume(line[:-1].removesuffix(b"\r"))
    except (OSError, ValueError):
        invalid.set()


def monitor(children, readers, evidence, invalid, cancelled, deadline):
    while True:
        if cancelled():
            return "cancelled", 130
        if invalid.is_set():
            return "invalid_diagnostics", 1
        if time.monotonic() >= deadline:
            return "timeout", 124
        for role, child in children.items():
            status = child.poll()
            if status not in (None, 0):
                return role + "_failed", 1
            if status == 0 and not readers[role].is_alive():
                # Even a clean exit is premature if its terminal marker is
                # missing. Don't leave a stalled peer waiting on the watchdog.
                if not (evidence.complete if role == "decoder" else evidence.received):
                    return "inconsistent_or_missing_evidence", 1
        if all(child.returncode == 0 for child in children.values()):
            return "complete", 0
        time.sleep(0.025)


def run(laptop, decoder, cancelled, *, windowed=False):
    evidence = Evidence(windowed=windowed)
    invalid = threading.Event()
    children = {}
    readers = {}
    deadline = time.monotonic() + WATCHDOG_SECONDS
    cleaned = True
    try:
        # Start the sink first. Pass binary data directly through the OS pipe.
        # Release *both* parent handles so a broken pipe and EOF propagate.
        source, sink = os.pipe()
        with os.fdopen(source, "rb") as incoming, os.fdopen(sink, "wb") as outgoing:
            if not cancelled():
                children["decoder"] = subprocess.Popen(
                    decoder, stdin=incoming, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL)
            if not cancelled():
                children["laptop"] = subprocess.Popen(
                    laptop, stdin=subprocess.DEVNULL, stdout=outgoing, stderr=subprocess.PIPE)
        for role, child in children.items():
            stream = child.stdout if role == "decoder" else child.stderr
            consume = evidence.decoder_line if role == "decoder" else evidence.laptop_line
            reader = threading.Thread(target=drain, args=(stream, consume, invalid), daemon=True)
            reader.start()
            readers[role] = reader
        reason, code = monitor(children, readers, evidence, invalid, cancelled, deadline)
    except (OSError, RuntimeError, ValueError, subprocess.SubprocessError):
        reason, code = "launch_failed", 1
    finally:
        # These two reviewed executables have no subprocesses of their own.
        for child in children.values():
            if child.poll() is None:
                try:
                    child.kill()
                except OSError:
                    cleaned = False
        for child in children.values():
            try:
                child.wait(timeout=2)
            except (OSError, subprocess.TimeoutExpired):
                cleaned = False
        for reader in readers.values():
            reader.join(timeout=2)
            if reader.is_alive():
                cleaned = False
        if cleaned:
            # Also close pipes without a reader after a partial launch.
            for child in children.values():
                (child.stdout or child.stderr).close()

    if not cleaned:
        # A reader might still own its fields. Use no observations from it.
        Evidence(windowed=windowed).player_report("cleanup_unconfirmed")
        return 1
    if cancelled():
        reason, code = "cancelled", 130
    elif invalid.is_set() and code == 0:
        reason, code = "invalid_diagnostics", 1
    elif code == 0 and not evidence.valid():
        reason, code = "inconsistent_or_missing_evidence", 1
    if invalid.is_set():
        evidence = Evidence(windowed=windowed)
    evidence.report(reason)
    return code


def checked_path(value, expected_name=None):
    if not value.is_absolute() or (os.name == "nt" and len(value.drive) != 2):
        raise ValueError
    path = value.resolve(strict=True)
    if os.name == "nt" and len(path.drive) != 2:
        raise ValueError
    if expected_name is None:
        if not path.is_dir():
            raise ValueError
    elif path.name.lower() != expected_name or not path.is_file():
        raise ValueError
    return str(path)


class PrivateParser(argparse.ArgumentParser):
    def error(self, message):
        # argparse's default diagnostic can echo private command-line values.
        self.print_usage(sys.stderr)
        self.exit(2, "Invalid setup arguments. Check paths and adapter index.\n")


def main(argv=None):
    parser = PrivateParser(prog="run_setup.py", description=__doc__, allow_abbrev=False)
    parser.add_argument("--laptop", type=Path, required=True)
    parser.add_argument("--decoder", type=Path, required=True)
    parser.add_argument("--fixture-dir", type=Path, required=True)
    parser.add_argument("--adapter-index", required=True)
    parser.add_argument("--windowed", action="store_true",
                        help="Fit received pictures in a resizable player (F11 toggles fullscreen, Esc exits).")
    args = parser.parse_args(argv)
    if sys.platform != "win32":
        print("Use this setup test only on the approved Windows laptop.", file=sys.stderr)
        return 2
    try:
        index = args.adapter_index
        if not (index.isascii() and index.isdecimal() and len(index) <= 10
                and int(index) <= 0xffffffff):
            raise ValueError
        laptop = checked_path(args.laptop, "stream-io-setup-test.exe")
        decoder = checked_path(args.decoder, "video-decode.exe")
        fixture = checked_path(args.fixture_dir)
    except (OSError, RuntimeError, ValueError):
        print("Check absolute paths, executable names and approved adapter index.", file=sys.stderr)
        return 2

    # Defer Ctrl+C even across Popen, so both child handles stay accounted for.
    interrupted = False

    def cancel(*_):
        nonlocal interrupted
        interrupted = True

    previous = signal.signal(signal.SIGINT, cancel)
    try:
        mode = "--show-received-window60" if args.windowed else "--show-received60"
        return run([laptop, "laptop", fixture], [decoder, mode, str(int(index))],
                   lambda: interrupted, windowed=args.windowed)
    finally:
        signal.signal(signal.SIGINT, previous)


if __name__ == "__main__":
    sys.exit(main())
