"""Disposable single-process enrollment policy used only by no-media tests."""

from collections.abc import Callable
from dataclasses import dataclass
import hmac
import os
from pathlib import Path
import struct
import tempfile
from threading import Lock


_RECORD = struct.Struct("!4sQB32s")
_MAGIC = b"SI01"
_MAX_GENERATION = (1 << 64) - 1


class PolicyDenied(ValueError):
    """The test policy did not authorize this exact peer and generation."""


class PolicyWriteError(OSError):
    """The requested policy change was not committed to the fixture file."""


@dataclass(frozen=True)
class _Record:
    generation: int
    enabled: bool
    pin: bytes


def _read_record(path: Path) -> _Record | None:
    try:
        with path.open("rb") as source:
            raw = source.read(_RECORD.size + 1)
    except FileNotFoundError:
        return None
    if len(raw) != _RECORD.size:
        raise PolicyDenied("invalid fixture policy")
    magic, generation, enabled, pin = _RECORD.unpack(raw)
    if magic != _MAGIC or not generation or enabled not in (0, 1):
        raise PolicyDenied("invalid fixture policy")
    return _Record(generation, bool(enabled), pin)


def _commit(path: Path, record: _Record) -> None:
    """Replace only with a complete record; this is not power-loss durability."""
    staged: Path | None = None
    try:
        with tempfile.NamedTemporaryFile(
            dir=path.parent, prefix=".enrollment-", delete=False,
        ) as sink:
            staged = Path(sink.name)
            sink.write(
                _RECORD.pack(_MAGIC, record.generation, record.enabled, record.pin),
            )
            sink.flush()
            os.fsync(sink.fileno())
        os.replace(staged, path)
    except OSError:
        if staged is not None:
            try:
                staged.unlink(missing_ok=True)
            except OSError:
                raise PolicyWriteError("fixture staging cleanup failed") from None
        raise PolicyWriteError("fixture policy was not committed") from None


class EnrollmentPolicy:
    """Own one fixture file and serialize admission, writes and revocation."""

    def __init__(self, path: Path) -> None:
        self._path = path
        self._lock = Lock()
        self._write_failed = False
        try:
            self._current = _read_record(path)
            self._load_ok = True
        except (OSError, PolicyDenied):
            self._current = None
            self._load_ok = False

    def _next_generation(self) -> int:
        generation = 0 if self._current is None else self._current.generation
        if generation == _MAX_GENERATION:
            raise PolicyDenied("fixture generation exhausted")
        return generation + 1

    def approve(self, pin: bytes) -> None:
        """Model an explicit approved enrollment; never replace an active peer."""
        with self._lock:
            if (
                not self._load_ok
                or self._write_failed
                or type(pin) is not bytes
                or len(pin) != 32
                or (
                    self._current is not None
                    and (
                        self._current.enabled
                        or hmac.compare_digest(self._current.pin, pin)
                    )
                )
            ):
                raise PolicyDenied("fixture enrollment not approved")
            record = _Record(self._next_generation(), True, pin)
            _commit(self._path, record)
            self._current = record

    def revoke(self) -> None:
        """Fence this process immediately, even when the file cannot be saved."""
        with self._lock:
            current = self._current
            if current is None or not current.enabled:
                raise PolicyDenied("no active fixture enrollment")
            revoked = _Record(current.generation, False, current.pin)
            self._current = revoked
            try:
                _commit(self._path, revoked)
            except PolicyWriteError:
                self._write_failed = True
                raise

    def admit(self, pin: bytes) -> int:
        """Return the current generation only for an exact authenticated pin."""
        with self._lock:
            current = self._current
            if (
                current is None
                or not current.enabled
                or not hmac.compare_digest(current.pin, pin)
            ):
                raise PolicyDenied("fixture peer is not approved")
            return current.generation

    def write(self, generation: int, send: Callable[[], None]) -> None:
        """Keep the generation check and one bounded fixture write indivisible."""
        with self._lock:
            current = self._current
            if (
                current is None
                or not current.enabled
                or current.generation != generation
            ):
                raise PolicyDenied("fixture session is no longer approved")
            send()
