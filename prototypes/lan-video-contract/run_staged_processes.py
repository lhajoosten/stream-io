"""Run one pinned 1080p60 staged software replay across two Linux processes."""

import argparse
from contextlib import contextmanager, ExitStack, suppress
import json
import os
from pathlib import Path
import re
import select
import signal
import subprocess
import sys
import tempfile
import time

import media_replay_test_harness as media
import pre_eof_test_harness as pre_eof
import replay_contract as replay
import staged_replay_test_harness as staged
from test_identities import issue_identity, test_ca

WORKER_SECONDS = 20.0
MAX_RECORD = 1024
GATE = b"release-tail\n"


def _remaining(deadline):
    remaining = deadline - time.monotonic()
    if remaining <= 0:
        raise replay.ContractError("worker deadline expired")
    return remaining


class EventReader:
    def __init__(self, process):
        self.stream = process.stdout
        self.pending = b""

    def read(self, deadline):
        while b"\n" not in self.pending:
            if not select.select([self.stream], [], [], _remaining(deadline))[0]:
                raise replay.ContractError("worker deadline expired")
            part = os.read(self.stream.fileno(), MAX_RECORD)
            if not part:
                raise replay.ContractError("worker quit before a complete receipt")
            self.pending += part
            if len(self.pending) > MAX_RECORD:
                raise replay.ContractError("worker control output exceeded its limit")
        line, _, self.pending = self.pending.partition(b"\n")
        record = json.loads(line)
        if not isinstance(record, dict):
            raise replay.ContractError("invalid worker control record")
        return record


@contextmanager
def worker(command):
    process = subprocess.Popen(command, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                               bufsize=0, start_new_session=True)
    try:
        yield process
    finally:
        if process.returncode is None:
            # Only the private group created by this Popen is signalled.
            with suppress(ProcessLookupError):
                os.killpg(process.pid, signal.SIGKILL)
            process.wait(timeout=2)
        process.stdin.close()
        process.stdout.close()


def _pinned_payload(folder):
    path = folder / media.FIXTURE_NAME
    if not path.is_file():
        raise replay.ContractError("expected a regular pinned H.264 fixture")
    with path.open("rb") as source:
        payload = source.read(media.FIXTURE_SIZE + 1)
    media.verify_fixture(payload)
    return payload


def _emit(event, **fields):
    print(json.dumps({"event": event, "pid": os.getpid(), **fields}), flush=True)


def _child(role, root, folder, port):
    fixture = _pinned_payload(folder)
    ca = root / "ca.pem"
    own = root / (role + ".pem")
    peer = root / ("receiver.pem" if role == "sender" else "sender.pem")
    sending = role == "sender"
    context = replay.tls_context(sending, ca, own, root / (role + ".key"))
    if sending:
        with replay.loopback_listener() as listener:
            _emit("ready", port=listener.getsockname()[1])

            def wait_for_gate():
                if not select.select([sys.stdin.buffer], [], [],
                                     replay.TIMEOUT + media.DECODE_TIMEOUT)[0]:
                    raise replay.ContractError("sender never received the local test gate")
                if os.read(sys.stdin.fileno(), len(GATE) + 1) != GATE:
                    raise replay.ContractError("invalid local test gate")

            with replay.accept_enrolled(listener, context, replay.fingerprint(peer)) as tls:
                staged.send_fixture(tls, fixture, wait_for_gate)
        _emit("sent", tls="1.3")
        return

    reference = pre_eof.offline_hashes(fixture)
    prefix_digest = staged.trusted_prefix_digest(fixture)

    def signal_first_frame():
        # This callback is reachable only after the pipe pump matches a decoded frame.
        _emit("first_frame", sha256=reference[0].decode("ascii"))

    def decode_prefix(authenticated, finish):
        return pre_eof.check_verified_prefix(authenticated, reference, finish)

    with replay.connect_enrolled(port, context, replay.fingerprint(peer)) as tls:
        early = staged.receive_fixture(tls, prefix_digest, decode_prefix, signal_first_frame)
    _emit("verified", frames=len(reference), early_frames=early, tls="1.3")


def run(folder):
    _pinned_payload(folder)
    with tempfile.TemporaryDirectory(prefix="stream-io-process-replay-") as directory:
        root = Path(directory)
        ca = test_ca(root)
        issue_identity(root, ca, "sender", 1, server=True)
        issue_identity(root, ca, "receiver", 2)
        command = [sys.executable, "-B", str(Path(__file__).resolve()), "--_worker"]
        deadline = time.monotonic() + WORKER_SECONDS
        with ExitStack() as stack:
            sender = stack.enter_context(worker([*command, "sender", str(root), str(folder), "0"]))
            sent = EventReader(sender)
            ready = sent.read(deadline)
            port = ready.get("port")
            if (ready != {"event": "ready", "pid": sender.pid, "port": port}
                    or type(port) is not int or not 1 <= port <= 65535):
                raise replay.ContractError("unexpected sender readiness receipt")
            receiver = stack.enter_context(
                worker([*command, "receiver", str(root), str(folder), str(port)]))
            received = EventReader(receiver)
            first = received.read(deadline)
            digest = first.get("sha256")
            if (first != {"event": "first_frame", "pid": receiver.pid, "sha256": digest}
                    or not isinstance(digest, str) or re.fullmatch(r"[a-f0-9]{64}", digest) is None):
                raise replay.ContractError("unexpected first frame receipt")
            if os.write(sender.stdin.fileno(), GATE) != len(GATE):
                raise replay.ContractError("could not release the sender test gate")
            finished = received.read(deadline)
            early = finished.get("early_frames")
            if (finished != {"event": "verified", "pid": receiver.pid, "tls": "1.3",
                             "frames": media.FRAME_COUNT, "early_frames": early}
                    or type(early) is not int or not 1 <= early <= media.FRAME_COUNT):
                raise replay.ContractError("unexpected frame verification receipt")
            if sent.read(deadline) != {"event": "sent", "pid": sender.pid, "tls": "1.3"}:
                raise replay.ContractError("unexpected sender completion receipt")
            for child in (sender, receiver):
                if child.wait(timeout=_remaining(deadline)) != 0:
                    raise replay.ContractError("worker failed")
            if len({os.getpid(), sender.pid, receiver.pid}) != 3:
                raise replay.ContractError("worker roles did not have distinct processes")
            return {
                "scenario": "synthetic-1080p60-staged-loopback",
                "sender_pid": sender.pid, "receiver_pid": receiver.pid,
                "tls": "1.3", "gate": "local-test-ipc",
                "fixture_sha256": media.FIXTURE_SHA256,
                "first_frame_sha256": digest, "verified_before_tail": early,
                "matching_frames": media.FRAME_COUNT,
            }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--fixture-dir", type=Path, required=True)
    try:
        if sys.platform != "linux":
            parser.error("this subprocess harness requires Linux")
        if sys.argv[1:2] == ["--_worker"]:
            _, role, root, folder, port = sys.argv[1:]
            if role not in ("sender", "receiver"):
                raise replay.ContractError("unknown worker role")
            _child(role, Path(root), Path(folder), int(port))
        else:
            print(json.dumps(run(parser.parse_args().fixture_dir), sort_keys=True))
    except (OSError, ValueError, subprocess.SubprocessError, replay.ContractError) as error:
        print(f"staged replay: {error}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
