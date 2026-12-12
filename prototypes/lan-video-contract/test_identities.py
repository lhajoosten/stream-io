"""Fresh loopback identities from the native test generator, in Python SSL format."""

import base64
import os
from pathlib import Path
import ssl
import sys
import textwrap
from typing import NamedTuple

sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "crates/session/tests"))
from run_owned_pair import prepare  # noqa: E402


class Identity(NamedTuple):
    cert: Path
    key: Path


class ReplayIdentities:
    """Fixed paths shared by the test supervisor and its replay workers."""

    def __init__(self, folder: Path):
        self.folder = folder
        self.ca = folder / "root.pem"
        self.host = Identity(folder / "host.pem", folder / "host.key")
        self.laptop = Identity(folder / "laptop.pem", folder / "laptop.key")
        self.alternate = Identity(folder / "alternate-laptop.pem", folder / "alternate-laptop.key")


def prepare_identities(root: Path) -> ReplayIdentities:
    """Generate once inside a caller-owned temporary directory."""
    folder = root.resolve() / "identities"
    folder.mkdir(mode=0o700)
    prepare(folder)
    identities = ReplayIdentities(folder)

    def convert_cert(path):
        der = path.with_suffix(".der").read_bytes()
        with path.open("x", encoding="ascii") as output:
            output.write(ssl.DER_cert_to_PEM_cert(der))

    convert_cert(identities.ca)
    for leaf in (identities.host, identities.laptop, identities.alternate):
        convert_cert(leaf.cert)
        key = (folder / f"{leaf.key.stem}-key.der").read_bytes()
        encoded = textwrap.fill(base64.b64encode(key).decode("ascii"), width=64)
        with open(leaf.key, "x", encoding="ascii",
                  opener=lambda path, flags: os.open(path, flags, 0o600)) as output:
            output.write(f"-----BEGIN PRIVATE KEY-----\n{encoded}\n-----END PRIVATE KEY-----\n")
    return identities
