"""Ephemeral OpenSSL identities for local replay tests only."""

import subprocess


def openssl(*args):
    subprocess.run(
        ["openssl", *map(str, args)], check=True, stdout=subprocess.PIPE,
        stderr=subprocess.PIPE, timeout=20,
    )


def test_ca(root):
    key, cert = root / "ca.key", root / "ca.pem"
    openssl("req", "-new", "-x509", "-newkey", "ec",
            "-pkeyopt", "ec_paramgen_curve:prime256v1", "-nodes", "-days", "1",
            "-subj", "/CN=stream-io-loopback-test-ca",
            "-addext", "basicConstraints=critical,CA:TRUE",
            "-addext", "keyUsage=critical,keyCertSign,cRLSign",
            "-keyout", key, "-out", cert)
    return key, cert


def issue_identity(root, ca, name, serial, server=False):
    key, cert = root / f"{name}.key", root / f"{name}.pem"
    csr, extensions = root / f"{name}.csr", root / f"{name}.ext"
    openssl("req", "-new", "-newkey", "ec",
            "-pkeyopt", "ec_paramgen_curve:prime256v1", "-nodes",
            "-subj", f"/CN={name}", "-keyout", key, "-out", csr)
    purpose = "serverAuth" if server else "clientAuth"
    san = "subjectAltName=IP:127.0.0.1\n" if server else ""
    extensions.write_text(
        f"basicConstraints=critical,CA:FALSE\nkeyUsage=critical,digitalSignature\n"
        f"extendedKeyUsage={purpose}\n{san}", encoding="ascii",
    )
    openssl("x509", "-req", "-in", csr, "-CAkey", ca[0], "-CA", ca[1],
            "-set_serial", serial, "-days", "1", "-sha256",
            "-extfile", extensions, "-out", cert)
    return cert, key
