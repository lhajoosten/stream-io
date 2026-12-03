"""Test-only staged transport for one pinned fixture and a software decoder."""

import hashlib
import time

import media_replay_test_harness as media
import replay_contract as replay

SUBSCRIPTION = b"synthetic-h264-1080p60-staged-v1"
PREFIX_BYTES = media.FIXTURE_SIZE // 2


def trusted_prefix_digest(local_fixture):
    media.verify_fixture(local_fixture)
    return hashlib.sha256(local_fixture[:PREFIX_BYTES]).digest()


def require_subscription(sock):
    deadline = time.monotonic() + replay.TIMEOUT
    if replay._recv_frame(sock, deadline) != (replay.SUBSCRIBE, SUBSCRIPTION):
        raise replay.ContractError("only the staged synthetic subscription is allowed")


def send_fixture(sock, payload, wait_for_decoder):
    media.verify_fixture(payload)
    require_subscription(sock)
    media.send_chunks(sock, payload[:PREFIX_BYTES])
    wait_for_decoder()
    media.send_chunks(sock, payload[PREFIX_BYTES:])
    replay.send_frame(sock, replay.END, b"")


def receive_fixture(sock, prefix_digest, decode_prefix, release_sender):
    replay.send_frame(sock, replay.SUBSCRIBE, SUBSCRIPTION)
    deadline = time.monotonic() + replay.TIMEOUT
    prefix = media.receive_chunks(sock, PREFIX_BYTES, deadline)
    if hashlib.sha256(prefix).digest() != prefix_digest:
        raise replay.ContractError("synthetic replay prefix digest mismatch")

    finished = False

    def finish():
        nonlocal finished
        if finished:
            raise replay.ContractError("synthetic staged replay tail was requested twice")
        release_sender()
        tail_deadline = time.monotonic() + replay.TIMEOUT
        tail = media.receive_chunks(sock, media.FIXTURE_SIZE - PREFIX_BYTES, tail_deadline)
        media.verify_fixture(prefix + tail)
        if replay._recv_frame(sock, tail_deadline) != (replay.END, b""):
            raise replay.ContractError("expected END after the pinned synthetic replay")
        finished = True
        return tail

    receipt = decode_prefix(prefix, finish)
    if not finished:
        raise replay.ContractError("decoder did not complete the staged synthetic replay")
    return receipt
