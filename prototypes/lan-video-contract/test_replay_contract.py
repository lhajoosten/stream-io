from concurrent.futures import ThreadPoolExecutor
from contextlib import contextmanager
import hashlib
import json
from os import environ
from pathlib import Path
import signal
import ssl
import subprocess
import sys
import tempfile
from threading import Event
import time
import unittest
from unittest.mock import patch

import media_replay_test_harness as media
import pre_eof_test_harness as pre_eof
import replay_contract as replay
import staged_replay_test_harness as staged
from run_staged_processes import EventReader, MAX_RECORD, run, worker
from unittest.mock import patch
from test_identities import issue_identity, test_ca


class LoopbackReplay(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        temporary = tempfile.TemporaryDirectory(prefix="stream-io-loopback-test-")
        cls.addClassCleanup(temporary.cleanup)
        root = Path(temporary.name)
        ca = test_ca(root)
        server = issue_identity(root, ca, "fixture-host", 1, server=True)
        client = issue_identity(root, ca, "fixture-laptop", 2)
        other = issue_identity(root, ca, "not-enrolled", 3)
        cls.ca = ca[1]
        cls.server = replay.tls_context(True, cls.ca, *server)
        cls.client = replay.tls_context(False, cls.ca, *client)
        cls.other = replay.tls_context(False, cls.ca, *other)
        cls.server_pin = replay.fingerprint(server[0])
        cls.client_pin = replay.fingerprint(client[0])

    @contextmanager
    def host(self, callback):
        with replay.loopback_listener() as listener:
            self.assertEqual(listener.getsockname()[0], "127.0.0.1")
            with ThreadPoolExecutor(max_workers=1) as work:
                def run_host():
                    with replay.accept_enrolled(listener, self.server, self.client_pin) as tls:
                        self.assertEqual(tls.getpeername()[0], "127.0.0.1")
                        self.assertEqual(tls.getsockname()[0], "127.0.0.1")
                        self.assertEqual(tls.version(), "TLSv1.3")
                        callback(tls)
                future = work.submit(run_host)
                yield listener.getsockname()[1], future

    def test_verified_stub_sample_arrives_while_sender_is_open_before_end(self):
        first_verified, end_started, host_finished = Event(), Event(), Event()
        verified = []

        def hold_host():
            self.assertTrue(first_verified.wait(replay.TIMEOUT), "no verified client sample")

        def host_send(tls):
            try:
                replay.send_stub(tls, hold_host, end_started.set)
            finally:
                host_finished.set()

        def client_sink(unit):
            if not verified:
                self.assertFalse(end_started.is_set(), "host already sent END")
                self.assertFalse(host_finished.is_set(), "host already finished sending")
                first_verified.set()
            verified.append(unit)

        with self.host(host_send) as (port, future):
            with replay.connect_enrolled(port, self.client, self.server_pin) as tls:
                self.assertEqual(tls.version(), "TLSv1.3")
                self.assertEqual(replay.receive_stub(tls, client_sink), len(replay.STUB))
            future.result(timeout=replay.TIMEOUT)
        self.assertTrue(end_started.is_set())
        self.assertEqual(verified, list(replay.STUB))

    def test_laptop_cleanly_closes_idle_subscription_and_reconnects(self):
        # The listener stays open across both connections. Only the laptop
        # initiates TLS close; the host responds after observing EOF.
        close_timeout = replay.TIMEOUT / 2
        subscribed = (Event(), Event())
        released = (Event(), Event())

        def close_owned(tls):
            tls.settimeout(close_timeout)
            with tls.unwrap() as raw:
                self.assertNotEqual(raw.fileno(), -1)
            self.assertEqual(raw.fileno(), -1)
            self.assertEqual(tls.fileno(), -1)

        def serve(listener):
            peers = []
            for ready, closed in zip(subscribed, released):
                with replay.accept_enrolled(listener, self.server, self.client_pin) as tls:
                    self.assertEqual(tls.version(), "TLSv1.3")
                    self.assertFalse(tls.session_reused)
                    peers.append(tls.getpeername())
                    replay.require_subscription(tls)
                    tls.settimeout(replay.TIMEOUT)  # Deliberately idle; send no media.
                    ready.set()
                    self.assertEqual(tls.recv(1), b"", "application data after subscription")
                    close_owned(tls)
                closed.set()
            return peers

        # On an assertion failure, close the listener before joining the
        # worker. Every accept, handshake, read, and close is also bounded.
        with ThreadPoolExecutor(max_workers=1) as work, replay.loopback_listener() as listener:
            port = listener.getsockname()[1]
            future = work.submit(serve, listener)

            def wait_for(event, timeout, message):
                if not event.wait(timeout):
                    if future.done():
                        future.result()
                    self.fail(message)

            sockets = []
            peers = []
            for ready, closed in zip(subscribed, released):
                with replay.connect_enrolled(port, self.client, self.server_pin) as tls:
                    self.assertEqual(tls.version(), "TLSv1.3")
                    self.assertFalse(tls.session_reused)
                    sockets.append(tls)
                    peers.append(tls.getsockname())
                    replay.send_subscription(tls)
                    wait_for(ready, replay.TIMEOUT, "host did not consume the subscription")
                    self.assertFalse(closed.is_set(), "host closed before laptop requested it")
                    close_owned(tls)
                wait_for(closed, close_timeout, "host did not release its socket")

            self.assertEqual(future.result(timeout=close_timeout), peers)
            self.assertIsNot(sockets[0], sockets[1])
            self.assertEqual([tls.fileno() for tls in sockets], [-1, -1])
        self.assertEqual(listener.fileno(), -1)

    def test_abrupt_laptop_disconnect_is_not_a_clean_tls_close(self):
        subscribed = Event()

        def await_clean_close(tls):
            replay.require_subscription(tls)
            tls.settimeout(replay.TIMEOUT)
            subscribed.set()
            # Ragged EOF may read as b""; successful unwrap is the gate.
            self.assertEqual(tls.recv(1), b"")
            with tls.unwrap():
                self.fail("abrupt TCP close completed TLS shutdown")

        with self.host(await_clean_close) as (port, future):
            with replay.connect_enrolled(port, self.client, self.server_pin) as tls:
                replay.send_subscription(tls)
                self.assertTrue(subscribed.wait(replay.TIMEOUT))
                # Normal socket close deliberately omits TLS close-notify.
            with self.assertRaises(ssl.SSLError):
                future.result(timeout=replay.TIMEOUT)

    def test_same_ca_but_unenrolled_client_is_rejected(self):
        reached = Event()
        with self.host(lambda _: reached.set()) as (port, future):
            with replay.connect_enrolled(port, self.other, self.server_pin):
                with self.assertRaisesRegex(replay.ContractError, "not enrolled"):
                    future.result(timeout=replay.TIMEOUT)
        self.assertFalse(reached.is_set())

    def test_missing_client_certificate_is_rejected_by_tls(self):
        context = ssl.SSLContext(ssl.PROTOCOL_TLS_CLIENT)
        context.minimum_version = ssl.TLSVersion.TLSv1_3
        context.maximum_version = ssl.TLSVersion.TLSv1_3
        context.load_verify_locations(cafile=str(self.ca))
        reached = Event()
        with self.host(lambda _: reached.set()) as (port, future):
            # The client may observe an alert or an empty read. Neither alone
            # establishes why the host rejected the connection.
            try:
                with replay.connect_enrolled(port, context, self.server_pin) as tls:
                    self.assertEqual(tls.recv(1), b"")
            except ssl.SSLError:
                pass
            with self.assertRaises(ssl.SSLError) as rejected:
                future.result(timeout=replay.TIMEOUT)
            self.assertEqual(rejected.exception.reason, "PEER_DID_NOT_RETURN_A_CERTIFICATE")
        self.assertFalse(reached.is_set())

    def test_host_certificate_must_match_exact_pin_before_subscribe(self):
        with self.host(replay.require_subscription) as (port, future):
            with self.assertRaisesRegex(replay.ContractError, "not enrolled"):
                replay.connect_enrolled(port, self.client, bytes(32))
            with self.assertRaisesRegex(replay.ContractError, "EOF"):
                future.result(timeout=replay.TIMEOUT)

    def test_paired_client_cannot_invoke_a_non_video_operation(self):
        for kind, body in ((0x40, b"not-a-video-request"),
                           (replay.SUBSCRIBE, b"unapproved-session")):
            with self.subTest(kind=kind, body=body):
                with self.host(replay.send_stub) as (port, future):
                    with replay.connect_enrolled(port, self.client, self.server_pin) as tls:
                        replay.send_frame(tls, kind, body)
                        with self.assertRaisesRegex(replay.ContractError, "read-only"):
                            future.result(timeout=replay.TIMEOUT)
                        self.assertEqual(tls.recv(1), b"")

    def require_rejection(self, emit, error, expected=(), timeout=replay.TIMEOUT):
        observed = []

        def host_send(tls):
            replay.require_subscription(tls)
            emit(tls)

        with self.host(host_send) as (port, future):
            with replay.connect_enrolled(port, self.client, self.server_pin) as tls:
                with self.assertRaisesRegex(replay.ContractError, error):
                    replay.receive_stub(tls, observed.append, timeout=timeout)
            future.result(timeout=replay.TIMEOUT)
        self.assertEqual(observed, list(expected))

    def test_tampered_timestamp_payload_or_order_is_not_delivered(self):
        first, second = replay.STUB[:2]
        for unit in (replay.Unit(1, 1, first.payload),
                     replay.Unit(1, 0, first.payload + b"x"), second):
            with self.subTest(unit=unit):
                self.require_rejection(
                    lambda tls: replay.send_frame(tls, replay.AU, replay.unit_body(unit)),
                    "identity or digest",
                )

    def test_duplicate_unit_is_not_redelivered(self):
        first = replay.STUB[0]

        def duplicate(tls):
            for _ in range(2):
                replay.send_frame(tls, replay.AU, replay.unit_body(first))

        self.require_rejection(duplicate, "identity or digest", expected=(first,))

    def test_rejects_oversize_truncated_and_premature_end_frames(self):
        for send_bytes, error in (
            (replay.HEADER.pack(replay.AU, replay.MAX_BODY + 1), "frame length"),
            (replay.HEADER.pack(replay.AU, 17) + b"short", "EOF"),
            (replay.HEADER.pack(replay.END, 0), "complete replay"),
        ):
            with self.subTest(error=error):
                self.require_rejection(lambda tls: tls.sendall(send_bytes), error)

    def test_shared_read_deadline_bounds_idle_peer(self):
        self.require_rejection(lambda _: time.sleep(0.5), "deadline", timeout=0.1)

    def test_synthetic_fixture_rejects_bad_bytes_before_sink(self):
        def premature_end(tls):
            replay.send_frame(tls, media.CHUNK, b"short")
            replay.send_frame(tls, replay.END, b"")

        def tampered(tls):
            wrong = bytes(media.FIXTURE_SIZE)
            for offset in range(0, len(wrong), replay.MAX_BODY):
                replay.send_frame(tls, media.CHUNK, wrong[offset:offset + replay.MAX_BODY])

        for emit, error in ((premature_end, "incomplete"), (tampered, "digest mismatch")):
            with self.subTest(error=error):
                observed = []

                def host_send(tls):
                    media.require_subscription(tls)
                    emit(tls)

                with self.host(host_send) as (port, future):
                    with replay.connect_enrolled(port, self.client, self.server_pin) as tls:
                        with self.assertRaisesRegex(replay.ContractError, error):
                            media.receive_fixture(tls, observed.append)
                    future.result(timeout=replay.TIMEOUT)
                self.assertEqual(observed, [])

    @unittest.skipUnless(environ.get("STREAM_IO_TEST_SYNTHETIC_60_DIR"),
                         "set STREAM_IO_TEST_SYNTHETIC_60_DIR to the verified offline fixture")
    def test_pinned_synthetic_media_decodes_before_transport_end(self):
        path = Path(environ["STREAM_IO_TEST_SYNTHETIC_60_DIR"]) / media.FIXTURE_NAME
        self.assertTrue(path.is_file())
        with path.open("rb") as source:
            fixture = source.read(media.FIXTURE_SIZE + 1)
        media.verify_fixture(fixture)
        decode_done, end_started, host_finished = Event(), Event(), Event()

        def wait_before_end():
            self.assertTrue(decode_done.wait(replay.TIMEOUT + media.DECODE_TIMEOUT),
                            "client did not decode while transport END was held")
            end_started.set()

        def host_send(tls):
            try:
                media.send_fixture(tls, fixture, wait_before_end)
            finally:
                host_finished.set()

        def decode(tls_bytes):
            self.assertEqual(tls_bytes, fixture)
            frames = media.decode_in_software(tls_bytes)
            self.assertFalse(end_started.is_set(), "host already started transport END")
            self.assertFalse(host_finished.is_set(), "host already finished sending")
            decode_done.set()
            return frames

        with self.host(host_send) as (port, future):
            with replay.connect_enrolled(port, self.client, self.server_pin) as tls:
                self.assertEqual(media.receive_fixture(tls, decode), media.FRAME_COUNT)
            future.result(timeout=replay.TIMEOUT)
        self.assertTrue(end_started.is_set() and host_finished.is_set())

    @unittest.skipUnless(environ.get("STREAM_IO_TEST_SYNTHETIC_60_DIR"),
                         "set STREAM_IO_TEST_SYNTHETIC_60_DIR to the verified offline fixture")
    def test_pinned_synthetic_media_yields_matching_frame_before_decoder_stdin_eof(self):
        path = Path(environ["STREAM_IO_TEST_SYNTHETIC_60_DIR"]) / media.FIXTURE_NAME
        self.assertTrue(path.is_file())
        with path.open("rb") as source:
            fixture = source.read(media.FIXTURE_SIZE + 1)
        reference = pre_eof.offline_hashes(fixture)

        def decode(tls_bytes):
            self.assertEqual(tls_bytes, fixture)
            return pre_eof.check_first_before_stdin_eof(tls_bytes, reference)

        def host_send(tls):
            media.send_fixture(tls, fixture, lambda: None)

        with self.host(host_send) as (port, future):
            with replay.connect_enrolled(port, self.client, self.server_pin) as tls:
                self.assertGreater(media.receive_fixture(tls, decode), 0)
            future.result(timeout=replay.TIMEOUT)

    def test_staged_fixture_rejects_bad_prefix_or_tail(self):
        self.check_staged_rejects_bad_prefix_or_tail(staged.HD)

    def test_staged_qhd_fixture_rejects_bad_prefix_or_tail(self):
        self.check_staged_rejects_bad_prefix_or_tail(staged.QHD)

    def check_staged_rejects_bad_prefix_or_tail(self, profile):
        prefix = bytes(profile.prefix_bytes)
        prefix_digest = hashlib.sha256(prefix).digest()
        tail = bytes(profile.pin.size - len(prefix))
        for stage, payload, expected in (
            ("prefix", prefix[:-1], "incomplete"),
            ("prefix", b"x" + prefix[1:], "prefix digest mismatch"),
            ("tail", tail[:-1], "incomplete"),
            ("tail", tail, "fixture size or digest mismatch"),
        ):
            with self.subTest(stage=stage, expected=expected):
                decoder_called, gate_released = Event(), Event()
                accepted_tail = []

                def host_send(tls):
                    staged.require_subscription(tls, profile=profile)
                    if stage == "tail":
                        media.send_chunks(tls, prefix)
                        self.assertTrue(gate_released.wait(replay.TIMEOUT))
                    media.send_chunks(tls, payload)
                    if expected == "incomplete":
                        replay.send_frame(tls, replay.END, b"")

                def decode_prefix(authenticated, finish):
                    self.assertEqual(authenticated, prefix)
                    decoder_called.set()
                    accepted_tail.append(finish())

                with self.host(host_send) as (port, future):
                    with replay.connect_enrolled(port, self.client, self.server_pin) as tls:
                        with self.assertRaisesRegex(replay.ContractError, expected):
                            staged.receive_fixture(tls, prefix_digest, decode_prefix,
                                                   gate_released.set, profile=profile)
                    future.result(timeout=replay.TIMEOUT)
                self.assertEqual(decoder_called.is_set(), stage == "tail")
                self.assertEqual(gate_released.is_set(), stage == "tail")
                self.assertEqual(accepted_tail, [])

    def test_staged_rejects_the_other_profile_subscription(self):
        for host_profile, requested_profile in ((staged.HD, staged.QHD), (staged.QHD, staged.HD)):
            with self.subTest(host_profile=host_profile.subscription):
                def host_check(tls):
                    with self.assertRaisesRegex(replay.ContractError, "only the staged"):
                        staged.require_subscription(tls, profile=host_profile)

                with self.host(host_check) as (port, future):
                    with replay.connect_enrolled(port, self.client, self.server_pin) as tls:
                        replay.send_frame(tls, replay.SUBSCRIBE, requested_profile.subscription)
                        future.result(timeout=replay.TIMEOUT)

    @unittest.skipUnless(environ.get("STREAM_IO_TEST_SYNTHETIC_60_DIR"),
                         "set STREAM_IO_TEST_SYNTHETIC_60_DIR to the verified offline fixture")
    def test_staged_media_decodes_before_host_releases_tail_or_end(self):
        self.check_staged_media(staged.HD, environ["STREAM_IO_TEST_SYNTHETIC_60_DIR"])

    @unittest.skipUnless(environ.get("STREAM_IO_TEST_SYNTHETIC_1440P60_DIR"),
                         "set STREAM_IO_TEST_SYNTHETIC_1440P60_DIR to the verified QHD fixture")
    def test_staged_qhd_media_decodes_before_host_releases_tail_or_end(self):
        self.check_staged_media(staged.QHD, environ["STREAM_IO_TEST_SYNTHETIC_1440P60_DIR"])

    def check_staged_media(self, profile, folder):
        path = Path(folder) / profile.pin.filename
        self.assertTrue(path.is_file())
        with path.open("rb") as source:
            fixture = source.read(profile.pin.size + 1)
        reference = pre_eof.offline_hashes(fixture, pin=profile.pin)
        other = staged.HD if profile is staged.QHD else staged.QHD
        with self.assertRaisesRegex(replay.ContractError, "size or digest mismatch"):
            staged.trusted_prefix_digest(fixture, profile=other)
        prefix_digest = staged.trusted_prefix_digest(fixture, profile=profile)
        gate_released, tail_started, host_finished = Event(), Event(), Event()

        def wait_before_tail():
            self.assertTrue(gate_released.wait(replay.TIMEOUT + media.DECODE_TIMEOUT),
                            "decoder did not release the host before the gate deadline")
            tail_started.set()

        def host_send(tls):
            try:
                staged.send_fixture(tls, fixture, wait_before_tail, profile=profile)
            finally:
                host_finished.set()

        def release_sender():
            self.assertFalse(tail_started.is_set(), "host started its tail or END before decode")
            self.assertFalse(host_finished.is_set(), "host finished before decode")
            gate_released.set()

        def decode_prefix(authenticated, finish):
            return pre_eof.check_verified_prefix(authenticated, reference, finish, pin=profile.pin)

        with self.host(host_send) as (port, future):
            with replay.connect_enrolled(port, self.client, self.server_pin) as tls:
                self.assertGreater(
                    staged.receive_fixture(tls, prefix_digest, decode_prefix, release_sender,
                                           profile=profile), 0)
            future.result(timeout=replay.TIMEOUT)
        self.assertTrue(tail_started.is_set() and host_finished.is_set())


@unittest.skipUnless(sys.platform == "linux", "the subprocess harness requires Linux")
class SeparateProcesses(unittest.TestCase):
    def test_worker_stall_is_stopped_and_reaped(self):
        with self.assertRaisesRegex(replay.ContractError, "worker deadline"):
            with worker([sys.executable, "-c", "import time; time.sleep(30)"]) as child:
                EventReader(child).read(time.monotonic() + 0.1)
        self.assertEqual(child.poll(), -signal.SIGKILL)

    def test_worker_rejects_oversized_control_output(self):
        command = [sys.executable, "-c", f"print('x' * {MAX_RECORD + 1}, flush=True)"]
        with self.assertRaisesRegex(replay.ContractError, "exceeded its limit"):
            with worker(command) as child:
                EventReader(child).read(time.monotonic() + 2.0)

    def test_bad_fixture_does_not_prepare_test_identities_or_launch_workers(self):
        with tempfile.TemporaryDirectory() as directory:
            folder = Path(directory)
            (folder / media.FIXTURE_NAME).write_bytes(b"not the pinned fixture")
            with (patch("run_staged_processes.test_ca") as ca,
                  patch("run_staged_processes.worker") as process):
                with self.assertRaisesRegex(replay.ContractError, "size or digest mismatch"):
                    run(folder)
                ca.assert_not_called()
                process.assert_not_called()

    @unittest.skipUnless(environ.get("STREAM_IO_TEST_SYNTHETIC_60_DIR"),
                         "set STREAM_IO_TEST_SYNTHETIC_60_DIR to the verified offline fixture")
    def test_entrypoint_runs_staged_replay_in_distinct_processes(self):
        entrypoint = Path(__file__).with_name("run_staged_processes.py")
        result = subprocess.run(
            [sys.executable, "-B", str(entrypoint), "--fixture-dir",
             environ["STREAM_IO_TEST_SYNTHETIC_60_DIR"]],
            check=True, capture_output=True, timeout=30,
        )
        receipt = json.loads(result.stdout)
        self.assertEqual(receipt["scenario"], "synthetic-1080p60-staged-loopback")
        self.assertEqual(receipt["tls"], "1.3")
        self.assertEqual(receipt["gate"], "local-test-ipc")
        self.assertEqual(receipt["fixture_sha256"], media.FIXTURE_SHA256)
        self.assertRegex(receipt["first_frame_sha256"], r"^[a-f0-9]{64}$")
        self.assertGreater(receipt["verified_before_tail"], 0)
        self.assertEqual(receipt["matching_frames"], media.FRAME_COUNT)
        self.assertNotEqual(receipt["sender_pid"], receipt["receiver_pid"])


if __name__ == "__main__":
    unittest.main(verbosity=2)
