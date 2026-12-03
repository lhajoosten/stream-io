"""Bounded FFmpeg stdin experiment for pinned synthetic fixtures."""

import os
import re
import select
import subprocess
import time

import media_replay_test_harness as media
from replay_contract import ContractError

MAX_RECEIPT_BYTES = 32_768
COMMAND = [
    "ffmpeg", "-nostdin", "-v", "error", "-xerror", "-hwaccel", "none",
    "-c:v", "h264", "-threads", "1", "-probesize", "2048", "-analyzeduration", "1",
    "-f", "h264", "-i", "pipe:0", "-map", "0:v:0", "-fps_mode", "passthrough",
    "-flush_packets", "1", "-f", "framehash", "-hash", "sha256", "pipe:1",
]


def _hashes(receipt):
    if len(receipt) > MAX_RECEIPT_BYTES:
        raise ContractError("frame hash receipt is oversized")
    output = []
    for line in receipt.splitlines():
        if line.startswith(b"0,"):
            digest = line.rsplit(b",", 1)[-1].strip()
            if re.fullmatch(rb"[0-9a-f]{64}", digest) is None:
                raise ContractError("invalid decoded frame hash")
            output.append(digest)
    return tuple(output)


def offline_hashes(payload, *, pin=media.PIN_1080P60):
    media.verify_fixture(payload, pin)
    result = subprocess.run(
        COMMAND, input=payload, capture_output=True, check=True, timeout=media.DECODE_TIMEOUT,
    )
    hashes = _hashes(result.stdout)
    if len(hashes) != media.FRAME_COUNT:
        raise ContractError("offline reference did not report 60 frame hashes")
    return hashes


def check_first_before_stdin_eof(payload, reference):
    """Feed only the first half until the first decoded hash matches."""
    media.verify_fixture(payload)
    boundary = len(payload) // 2
    return check_verified_prefix(payload[:boundary], reference, lambda: payload[boundary:])


def check_verified_prefix(prefix, reference, finish, *, pin=media.PIN_1080P60):
    """Feed an already authenticated prefix, then request the tail after a matching hash."""
    if len(prefix) != pin.size // 2:
        raise ContractError("unexpected synthetic prefix size")
    if len(reference) != media.FRAME_COUNT:
        raise ContractError("expected 60 reference hashes")
    boundary = len(prefix)
    written = 0
    receipt = bytearray()
    deadline = time.monotonic() + media.DECODE_TIMEOUT

    with subprocess.Popen(COMMAND, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                          stderr=subprocess.PIPE, bufsize=0) as decoder:
        try:
            while True:
                remaining = deadline - time.monotonic()
                if remaining <= 0:
                    raise ContractError("no matching decoded frame while decoder stdin was open")
                pending = [decoder.stdin] if written < boundary else []
                readable, writable, _ = select.select([decoder.stdout], pending, [], remaining)
                if readable:
                    part = os.read(decoder.stdout.fileno(), 4096)
                    if not part:
                        raise ContractError("decoder exited before the first matching frame")
                    receipt.extend(part)
                    if len(receipt) > MAX_RECEIPT_BYTES:
                        raise ContractError("pre-EOF frame hash receipt is oversized")
                    complete = receipt.rpartition(b"\n")[0]
                    before_tail = _hashes(complete)
                    if before_tail:
                        if before_tail != reference[:len(before_tail)]:
                            raise ContractError("pre-EOF decoded hashes differ from offline reference")
                        break
                if writable:
                    written += os.write(decoder.stdin.fileno(),
                                        prefix[written:min(boundary, written + 4096)])

            tail = finish()
            media.verify_fixture(prefix + tail, pin)
            remaining = deadline - time.monotonic()
            if remaining <= 0:
                raise ContractError("decoder deadline expired before feeding the withheld tail")
            tail_receipt, _ = decoder.communicate(prefix[written:] + tail, timeout=remaining)
            if decoder.returncode != 0:
                raise ContractError("software decoder failed after feeding withheld bytes")
            if _hashes(receipt + tail_receipt) != reference:
                raise ContractError("completed decode differs from offline reference")
            return len(before_tail)
        finally:
            if decoder.poll() is None:
                decoder.kill()
                decoder.wait(timeout=2)
