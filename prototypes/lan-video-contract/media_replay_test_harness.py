"""Test-only transfer and software decode of the pinned synthetic 1080p60 fixture."""

from dataclasses import dataclass
import hashlib
import subprocess
import time

import replay_contract as replay

SUBSCRIPTION = b"synthetic-h264-1080p60-v1"
CHUNK = 4
FIXTURE_SIZE = 21_243
FIXTURE_SHA256 = "b554078b735527a66890672ec2c45586e2554646051d1698ccd8945099d7864a"
FIXTURE_NAME = "synthetic-60.h264"
FRAME_COUNT = 60
DECODE_TIMEOUT = 10.0


@dataclass(frozen=True)
class FixturePin:
    filename: str
    size: int
    sha256: str


PIN_1080P60 = FixturePin(FIXTURE_NAME, FIXTURE_SIZE, FIXTURE_SHA256)


def verify_fixture(payload, pin=PIN_1080P60):
    if (len(payload) != pin.size
            or hashlib.sha256(payload).hexdigest() != pin.sha256):
        raise replay.ContractError("synthetic replay fixture size or digest mismatch")


def require_subscription(sock):
    deadline = time.monotonic() + replay.TIMEOUT
    if replay._recv_frame(sock, deadline) != (replay.SUBSCRIBE, SUBSCRIPTION):
        raise replay.ContractError("only the pinned synthetic video subscription is allowed")


def send_fixture(sock, payload, before_end):
    verify_fixture(payload)
    require_subscription(sock)
    send_chunks(sock, payload)
    before_end()
    replay.send_frame(sock, replay.END, b"")


def send_chunks(sock, payload):
    for offset in range(0, len(payload), replay.MAX_BODY):
        replay.send_frame(sock, CHUNK, payload[offset:offset + replay.MAX_BODY])


def receive_chunks(sock, count, deadline):
    payload = bytearray()
    while len(payload) < count:
        kind, chunk = replay._recv_frame(sock, deadline)
        if kind != CHUNK or not chunk or len(chunk) > count - len(payload):
            raise replay.ContractError("unexpected chunk or incomplete synthetic replay")
        payload.extend(chunk)
    return bytes(payload)


def receive_fixture(sock, on_verified):
    replay.send_frame(sock, replay.SUBSCRIBE, SUBSCRIPTION)
    ready = receive_chunks(sock, FIXTURE_SIZE, time.monotonic() + replay.TIMEOUT)
    verify_fixture(ready)
    receipt = on_verified(ready)
    deadline = time.monotonic() + replay.TIMEOUT
    if replay._recv_frame(sock, deadline) != (replay.END, b""):
        raise replay.ContractError("expected END after the pinned synthetic replay")
    return receipt


def decode_in_software(payload):
    """Report the completed frame count, not the number of encoded packets."""
    result = subprocess.run(
        ["ffmpeg", "-nostdin", "-v", "error", "-xerror", "-hwaccel", "none",
         "-c:v", "h264", "-threads", "1", "-f", "h264", "-i", "pipe:0",
         "-map", "0:v:0", "-fps_mode", "passthrough", "-progress", "pipe:1", "-f", "null", "-"],
        input=payload, check=True, capture_output=True, timeout=DECODE_TIMEOUT,
    )
    lines = result.stdout.splitlines()
    frames = [int(line.partition(b"=")[2]) for line in lines if line.startswith(b"frame=")]
    if not lines or lines[-1] != b"progress=end" or not frames or frames[-1] != FRAME_COUNT:
        raise replay.ContractError("software decoder did not report 60 completed frames")
    return frames[-1]
