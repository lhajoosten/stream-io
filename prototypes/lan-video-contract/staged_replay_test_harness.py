"""Test-only staged transport for pinned fixtures and a software decoder."""

from dataclasses import dataclass
import hashlib
import time

import media_replay_test_harness as media
import replay_contract as replay


@dataclass(frozen=True)
class StagedProfile:
    subscription: bytes
    pin: media.FixturePin

    @property
    def prefix_bytes(self):
        return self.pin.size // 2


HD = StagedProfile(b"synthetic-h264-1080p60-staged-v1", media.PIN_1080P60)
QHD = StagedProfile(
    b"synthetic-h264-1440p60-staged-v1",
    media.FixturePin(
        "synthetic-1440p60.h264", 42_738,
        "eeb04817eb98fcf91474746f2c96630a06c83723ad6e59cbde9d97f85f3b2371",
    ),
)


def trusted_prefix_digest(local_fixture, *, profile=HD):
    media.verify_fixture(local_fixture, profile.pin)
    return hashlib.sha256(local_fixture[:profile.prefix_bytes]).digest()


def require_subscription(sock, *, profile=HD):
    deadline = time.monotonic() + replay.TIMEOUT
    if replay._recv_frame(sock, deadline) != (replay.SUBSCRIBE, profile.subscription):
        raise replay.ContractError("only the staged synthetic subscription is allowed")


def send_fixture(sock, payload, wait_for_decoder, *, profile=HD):
    media.verify_fixture(payload, profile.pin)
    require_subscription(sock, profile=profile)
    media.send_chunks(sock, payload[:profile.prefix_bytes])
    wait_for_decoder()
    media.send_chunks(sock, payload[profile.prefix_bytes:])
    replay.send_frame(sock, replay.END, b"")


def receive_fixture(sock, prefix_digest, decode_prefix, release_sender, *, profile=HD):
    replay.send_frame(sock, replay.SUBSCRIBE, profile.subscription)
    deadline = time.monotonic() + replay.TIMEOUT
    prefix = media.receive_chunks(sock, profile.prefix_bytes, deadline)
    if hashlib.sha256(prefix).digest() != prefix_digest:
        raise replay.ContractError("synthetic replay prefix digest mismatch")

    finished = False

    def finish():
        nonlocal finished
        if finished:
            raise replay.ContractError("synthetic staged replay tail was requested twice")
        release_sender()
        tail_deadline = time.monotonic() + replay.TIMEOUT
        tail = media.receive_chunks(sock, profile.pin.size - profile.prefix_bytes, tail_deadline)
        media.verify_fixture(prefix + tail, profile.pin)
        if replay._recv_frame(sock, tail_deadline) != (replay.END, b""):
            raise replay.ContractError("expected END after the pinned synthetic replay")
        finished = True
        return tail

    receipt = decode_prefix(prefix, finish)
    if not finished:
        raise replay.ContractError("decoder did not complete the staged synthetic replay")
    return receipt
