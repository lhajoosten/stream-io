"""No-media policy and owned loopback verification; no product integration."""

from collections.abc import Callable, Iterator
from concurrent.futures import Future, ThreadPoolExecutor
from contextlib import contextmanager
import hashlib
from pathlib import Path
import socket
import ssl
import tempfile
from threading import Event
import unittest
from unittest.mock import patch

from enrollment_policy_fixture import EnrollmentPolicy, PolicyDenied, PolicyWriteError
import replay_contract as replay
from test_identities import issue_identity, test_ca


_RECEIPT = b"fixture-approved\n"


class EnrollmentPolicyTests(unittest.TestCase):
    server: ssl.SSLContext

    def setUp(self) -> None:
        temp = tempfile.TemporaryDirectory(prefix="stream-io-enrollment-")
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        self.path = self.root / "policy"
        self.pin = bytes(32)

    def test_missing_and_malformed_policy_deny_before_writes(self) -> None:
        for record in (None, b"", b"invalid policy"):
            with self.subTest(present=record is not None):
                if record is not None:
                    self.path.write_bytes(record)
                policy = EnrollmentPolicy(self.path)
                with self.assertRaises(PolicyDenied):
                    policy.admit(self.pin)
                with self.assertRaises(PolicyDenied):
                    policy.write(1, lambda: self.fail("unapproved write started"))
                if record is not None:
                    with self.assertRaises(PolicyDenied):
                        policy.approve(self.pin)

    def test_failed_replace_fences_locally_but_does_not_commit(self) -> None:
        policy = EnrollmentPolicy(self.path)
        policy.approve(self.pin)
        original = self.path.read_bytes()
        generation = policy.admit(self.pin)
        with patch(
            "enrollment_policy_fixture.os.replace",
            side_effect=OSError("synthetic replace failure"),
        ):
            with self.assertRaises(PolicyWriteError):
                policy.revoke()

        with self.assertRaises(PolicyDenied):
            policy.admit(self.pin)
        with self.assertRaises(PolicyDenied):
            policy.write(generation, lambda: self.fail("stale write started"))
        self.assertTrue(self.path.read_bytes() == original, "committed record changed")
        self.assertFalse(any(self.root.glob(".enrollment-*")), "staging file leaked")
        # No crash-recovery marker is claimed: a clean reload still sees only
        # the previous committed state after a failed revocation.
        self.assertEqual(EnrollmentPolicy(self.path).admit(self.pin), generation)

    @contextmanager
    def host(
        self, callback: Callable[[ssl.SSLSocket, bytes], None],
    ) -> Iterator[tuple[int, Future[None]]]:
        with ThreadPoolExecutor(max_workers=1) as work, replay.loopback_listener() as listener:
            def accept() -> None:
                raw, _ = listener.accept()
                with raw:
                    raw.settimeout(replay.TIMEOUT)
                    with self.server.wrap_socket(raw, server_side=True) as tls:
                        self.assertEqual(tls.version(), "TLSv1.3")
                        self.assertFalse(tls.session_reused)
                        der = tls.getpeercert(binary_form=True)
                        if not der:
                            self.fail("missing authenticated peer")
                        callback(tls, hashlib.sha256(der).digest())

            yield listener.getsockname()[1], work.submit(accept)
        self.assertEqual(listener.fileno(), -1)

    def test_tls_rejects_wrong_role_and_expected_host_address(self) -> None:
        ca = test_ca(self.root)
        host = issue_identity(self.root, ca, "fixture-host", 1, server=True)
        client = issue_identity(self.root, ca, "fixture-client", 2)
        self.server = replay.tls_context(True, ca[1], *host)
        laptop = replay.tls_context(False, ca[1], *client)
        wrong_role = replay.tls_context(False, ca[1], *host)
        host_pin = replay.fingerprint(host[0])
        policy = EnrollmentPolicy(self.path)

        def control(tls: ssl.SSLSocket, pin: bytes) -> None:
            policy.write(policy.admit(pin), lambda: tls.sendall(_RECEIPT))

        # Give the serverAuth-only leaf an otherwise valid synthetic pin, so a
        # rejection certifies the TLS role gate rather than policy denial.
        policy.approve(host_pin)
        with self.host(control) as (port, future):
            try:
                with replay.connect_enrolled(port, wrong_role, host_pin) as tls:
                    self.assertEqual(tls.recv(1), b"")
            except ssl.SSLError:
                pass  # The client may observe the TLS alert instead of EOF.
            with self.assertRaises(ssl.SSLCertVerificationError) as denied:
                future.result(timeout=replay.TIMEOUT)
            self.assertEqual(denied.exception.verify_code, 26)  # INVALID_PURPOSE

        policy.revoke()
        policy.approve(replay.fingerprint(client[0]))
        with self.host(control) as (port, future):
            # Connect only to the same owned 127.0.0.1 listener. Change the
            # expected peer identity, not the address used for the connection.
            with socket.create_connection(("127.0.0.1", port), timeout=replay.TIMEOUT) as raw:
                with self.assertRaises(ssl.SSLCertVerificationError) as denied:
                    laptop.wrap_socket(raw, server_hostname="127.0.0.2").close()
                self.assertEqual(denied.exception.verify_code, 64)  # IP_ADDRESS_MISMATCH
            with self.assertRaises(ssl.SSLError):
                future.result(timeout=replay.TIMEOUT)

    def test_revoke_held_session_reopen_and_rotate_over_loopback(self) -> None:
        ca = test_ca(self.root)
        host = issue_identity(self.root, ca, "fixture-host", 1, server=True)
        client = issue_identity(self.root, ca, "fixture-client", 2)
        replacement = issue_identity(self.root, ca, "fixture-replacement", 3)
        self.server = replay.tls_context(True, ca[1], *host)
        laptop = replay.tls_context(False, ca[1], *client)
        next_laptop = replay.tls_context(False, ca[1], *replacement)
        host_pin = replay.fingerprint(host[0])
        client_pin = replay.fingerprint(client[0])
        next_pin = replay.fingerprint(replacement[0])
        policy = EnrollmentPolicy(self.path)

        def connect(
            current: EnrollmentPolicy, context: ssl.SSLContext, *, allowed: bool,
        ) -> None:
            def control(tls: ssl.SSLSocket, pin: bytes) -> None:
                generation = current.admit(pin)
                current.write(generation, lambda: tls.sendall(_RECEIPT))

            with self.host(control) as (port, future):
                with replay.connect_enrolled(port, context, host_pin) as tls:
                    self.assertFalse(tls.session_reused)
                    if allowed:
                        with tls.makefile("rb") as stream:
                            self.assertEqual(stream.read(len(_RECEIPT)), _RECEIPT)
                        future.result(timeout=replay.TIMEOUT)
                    else:
                        with self.assertRaises(PolicyDenied):
                            future.result(timeout=replay.TIMEOUT)
                        self.assertEqual(tls.recv(1), b"")

        connect(policy, laptop, allowed=False)
        policy.approve(client_pin)
        connect(policy, next_laptop, allowed=False)

        fenced = Event()

        def held(tls: ssl.SSLSocket, pin: bytes) -> None:
            generation = policy.admit(pin)
            policy.write(generation, lambda: tls.sendall(_RECEIPT))
            self.assertTrue(fenced.wait(replay.TIMEOUT), "revocation did not complete")
            with self.assertRaises(PolicyDenied):
                policy.write(generation, lambda: self.fail("stale socket write started"))

        with self.host(held) as (port, future):
            with replay.connect_enrolled(port, laptop, host_pin) as tls:
                with tls.makefile("rb") as stream:
                    self.assertEqual(stream.read(len(_RECEIPT)), _RECEIPT)
                    policy.revoke()
                    fenced.set()
                    future.result(timeout=replay.TIMEOUT)
                    self.assertEqual(stream.read(1), b"")
            self.assertEqual(tls.fileno(), -1)

        connect(policy, laptop, allowed=False)
        reloaded = EnrollmentPolicy(self.path)
        connect(reloaded, laptop, allowed=False)
        with self.assertRaises(PolicyDenied):
            reloaded.approve(client_pin)
        reloaded.approve(next_pin)
        connect(reloaded, next_laptop, allowed=True)
        connect(reloaded, laptop, allowed=False)


if __name__ == "__main__":
    unittest.main(verbosity=2)
