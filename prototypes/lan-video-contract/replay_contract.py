"""Loopback-only test contract for authenticated read-only stub replay."""

from dataclasses import dataclass
import hashlib
import hmac
import socket
import ssl
import struct
import time


LOOPBACK = "127.0.0.1"
TIMEOUT = 4.0
MAX_BODY = 1024
HEADER = struct.Struct("!BI")
AU_HEADER = struct.Struct("!HQ")
SUBSCRIBE, AU, END = 1, 2, 3
SUBSCRIPTION = b"stub-video-v1"


class ContractError(Exception):
    """The authenticated peer or bounded replay contract was rejected."""


@dataclass(frozen=True)
class Unit:
    frame_id: int
    pts_100ns: int
    payload: bytes


# These are test markers, not codec access units. Each side already owns this fixture.
STUB = (
    Unit(1, 0, b"stub-picture-\x00\x01"),
    Unit(2, 166_666, b"stub-picture-\x00\x02"),
    Unit(3, 333_333, b"stub-picture-\x00\x03"),
)
STUB_MANIFEST = tuple(
    (item.frame_id, item.pts_100ns, hashlib.sha256(item.payload).digest())
    for item in STUB
)


def tls_context(server, ca, cert, key):
    role = ssl.PROTOCOL_TLS_SERVER if server else ssl.PROTOCOL_TLS_CLIENT
    context = ssl.SSLContext(role)
    context.minimum_version = ssl.TLSVersion.TLSv1_3
    context.maximum_version = ssl.TLSVersion.TLSv1_3
    context.verify_mode = ssl.CERT_REQUIRED
    context.load_verify_locations(cafile=str(ca))
    context.load_cert_chain(certfile=str(cert), keyfile=str(key))
    if server:
        context.num_tickets = 0
    return context


def fingerprint(cert):
    return hashlib.sha256(ssl.PEM_cert_to_DER_cert(cert.read_text(encoding="ascii"))).digest()


def _pinned(tls, enrolled):
    peer = tls.getpeercert(binary_form=True)
    if not peer or not hmac.compare_digest(hashlib.sha256(peer).digest(), enrolled):
        raise ContractError("peer certificate is not enrolled")


def loopback_listener():
    sock = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
    try:
        sock.settimeout(TIMEOUT)
        sock.bind((LOOPBACK, 0))
        sock.listen(1)
        return sock
    except BaseException:
        sock.close()
        raise


def _check_loopback(sock):
    if sock.getsockname()[0] != LOOPBACK or sock.getpeername()[0] != LOOPBACK:
        raise ContractError("only IPv4 loopback endpoints are allowed")


def accept_enrolled(listener, context, client_pin):
    if listener.family != socket.AF_INET or listener.getsockname()[0] != LOOPBACK:
        raise ContractError("only an IPv4 loopback listener is allowed")
    raw, _ = listener.accept()
    tls = None
    try:
        raw.settimeout(TIMEOUT)
        _check_loopback(raw)
        tls = context.wrap_socket(raw, server_side=True)
        _pinned(tls, client_pin)
        return tls
    except BaseException:
        (tls if tls is not None else raw).close()
        raise


def connect_enrolled(port, context, server_pin):
    raw = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
    tls = None
    try:
        raw.settimeout(TIMEOUT)
        raw.bind((LOOPBACK, 0))
        raw.connect((LOOPBACK, port))
        _check_loopback(raw)
        tls = context.wrap_socket(raw, server_hostname=LOOPBACK)
        _pinned(tls, server_pin)
        return tls
    except BaseException:
        (tls if tls is not None else raw).close()
        raise


def _recv_exact(sock, size, deadline):
    received = bytearray()
    while len(received) < size:
        remaining = deadline - time.monotonic()
        if remaining <= 0:
            raise ContractError("replay read deadline exceeded")
        sock.settimeout(remaining)
        try:
            part = sock.recv(size - len(received))
        except TimeoutError as error:
            raise ContractError("replay read deadline exceeded") from error
        if not part:
            raise ContractError("unexpected transport EOF")
        received.extend(part)
    return bytes(received)


def _recv_frame(sock, deadline):
    kind, length = HEADER.unpack(_recv_exact(sock, HEADER.size, deadline))
    if length > MAX_BODY:
        raise ContractError("frame length exceeds the replay limit")
    return kind, _recv_exact(sock, length, deadline)


def send_frame(sock, kind, body):
    if len(body) > MAX_BODY:
        raise ContractError("frame length exceeds the replay limit")
    sock.sendall(HEADER.pack(kind, len(body)) + body)


def send_subscription(sock):
    send_frame(sock, SUBSCRIBE, SUBSCRIPTION)


def require_subscription(sock):
    if _recv_frame(sock, time.monotonic() + TIMEOUT) != (SUBSCRIBE, SUBSCRIPTION):
        raise ContractError("only the fixed read-only video subscription is allowed")


def unit_body(unit):
    return AU_HEADER.pack(unit.frame_id, unit.pts_100ns) + unit.payload


def send_stub(sock, after_first=lambda: None, before_end=lambda: None):
    require_subscription(sock)
    for position, unit in enumerate(STUB):
        send_frame(sock, AU, unit_body(unit))
        if position == 0:
            after_first()
    before_end()
    send_frame(sock, END, b"")


def receive_stub(sock, on_verified, timeout=TIMEOUT):
    send_subscription(sock)
    deadline = time.monotonic() + timeout
    position = 0
    while True:
        kind, body = _recv_frame(sock, deadline)
        if kind == END and not body:
            if position != len(STUB_MANIFEST):
                raise ContractError("END arrived before the complete replay")
            return position
        if kind != AU or not AU_HEADER.size < len(body) <= MAX_BODY:
            raise ContractError("unexpected replay message")
        if position == len(STUB_MANIFEST):
            raise ContractError("too many access unit markers")
        frame_id, pts = AU_HEADER.unpack_from(body)
        payload = body[AU_HEADER.size:]
        expected_id, expected_pts, digest = STUB_MANIFEST[position]
        if (frame_id != expected_id or pts != expected_pts or
            not hmac.compare_digest(hashlib.sha256(payload).digest(), digest)):
            raise ContractError("access unit marker identity or digest mismatch")
        on_verified(Unit(frame_id, pts, payload))
        position += 1
