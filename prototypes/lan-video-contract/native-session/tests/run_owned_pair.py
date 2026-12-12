"""Disposable integration runner. No supplied devices or addresses."""

import argparse
import hashlib
import os
import shutil
from pathlib import Path
import subprocess
import sys
import tempfile

CRATE = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(CRATE.parent))
from test_identities import openssl, test_ca  # noqa: E402


def issue(folder, ca, name, serial, *, server=False, ip="127.0.0.1",
          days=1, key_name=None, eku=None, usage="digitalSignature"):
    key = folder / f"{key_name or name}.key"
    if key_name is None:
        openssl("genpkey", "-algorithm", "EC", "-pkeyopt",
                "ec_paramgen_curve:prime256v1", "-out", key)
    csr = folder / f"{name}.csr"
    openssl("req", "-new", "-key", key, "-subj", "/CN=fixture", "-out", csr)
    purpose = eku or ("serverAuth" if server else "clientAuth")
    extensions = folder / "leaf.ext"
    extensions.write_text(
        f"basicConstraints=critical,CA:FALSE\nkeyUsage=critical,{usage}\n"
        f"extendedKeyUsage={purpose}\nsubjectAltName=IP:{ip}\n", encoding="ascii",
    )
    if days < 0:
        # openssl x509's -not_after is unavailable on older Windows runners.
        index = folder / "index"
        index.touch()
        counter = folder / "counter"
        counter.write_text("06\n", encoding="ascii")
        config = folder / "ca.conf"
        config.write_text(
            "[ca]\ndefault_ca=fixture\n[fixture]\ndefault_md=sha256\npolicy=names\n"
            f'serial="{counter.as_posix()}"\ndatabase="{index.as_posix()}"\n[names]\ncommonName=supplied\n',
            encoding="utf-8",
        )
        openssl("ca", "-batch", "-config", config, "-keyfile", ca[0], "-cert", ca[1],
                "-in", csr, "-outdir", folder, "-out", folder / "expired.pem",
                "-startdate", "20000101000000Z", "-enddate", "20000102000000Z",
                "-extfile", extensions, "-notext")
        openssl("x509", "-in", folder / "expired.pem", "-outform", "DER",
                "-out", folder / f"{name}.der")
    else:
        openssl("x509", "-req", "-in", csr, "-CAkey", ca[0], "-CA", ca[1],
                "-set_serial", serial, "-days", days, "-sha256", "-extfile", extensions,
                "-outform", "DER", "-out", folder / f"{name}.der")
    openssl("pkcs8", "-topk8", "-nocrypt", "-in", key, "-outform", "DER",
            "-out", folder / f"{name}-key.der")


def prepare(folder):
    if sys.platform == "win32":
        # Python 3.13+ may grant Administrators explicit access for mode 0700.
        # Start with inherited ACLs on the EMPTY disposable root, then restrict
        # it to the runner before creating any files. Never reset a profile.
        subprocess.run(["icacls", str(folder), "/reset"], check=True,
                       stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        subprocess.run(
            ["icacls", str(folder), "/inheritance:r", "/grant:r",
             f"{os.environ['USERDOMAIN']}\\{os.environ['USERNAME']}:(OI)(CI)F"],
            check=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
        )
    ca = test_ca(folder)
    openssl("x509", "-in", ca[1], "-outform", "DER", "-out", folder / "root.der")
    issue(folder, ca, "host", 1, server=True)
    issue(folder, ca, "laptop", 2)
    issue(folder, ca, "alternate-host", 3, server=True)
    issue(folder, ca, "alternate-laptop", 4)
    issue(folder, ca, "wrong-san", 5, server=True, ip="127.0.0.2")
    issue(folder, ca, "expired", 6, days=-1)
    issue(folder, ca, "reissued", 7, key_name="laptop")
    issue(folder, ca, "dual", 8, eku="serverAuth,clientAuth")
    issue(folder, ca, "wrong-key-usage", 10, usage="keyAgreement")
    other = folder / "other"
    other.mkdir()
    issue(folder, test_ca(other), "foreign", 9)


def prepare_video(bundle, folder, *, check_decode):
    import media_replay_test_harness as media
    import pre_eof_test_harness as decoder

    # Only the existing local generator output and its canonical v1 index.
    for name, size, digest in [
        (media.FIXTURE_NAME, media.FIXTURE_SIZE, media.FIXTURE_SHA256),
        ("synthetic-60.csv", 1926, "d3438b28895849976e046f82c4798d1d40931562b10a3bc22637061299d40419"),
    ]:
        source = bundle / name
        if source.is_symlink() or not source.is_file():
            raise SystemExit("Expected a regular fixture file.")
        with source.open("rb") as stream:
            payload = stream.read(size + 1)
        if len(payload) != size or hashlib.sha256(payload).hexdigest() != digest:
            raise SystemExit("Synthetic fixture pin mismatch.")
        (folder / name).write_bytes(payload)
    if not check_decode:
        return
    reference = decoder.offline_hashes((folder / media.FIXTURE_NAME).read_bytes())
    (folder / "offline.sha256").write_bytes(b"\n".join(reference))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    modes = parser.add_mutually_exclusive_group()
    modes.add_argument("--live-test", action="store_true",
                       help="verify the live trial with disposable codec processes")
    modes.add_argument("--first-run", action="store_true",
                       help="generate credentials and exercise all presets with OpenSSL 3")
    modes.add_argument("--setup-test", type=Path, metavar="BUNDLE",
                       help="verify the separate 600-picture setup process and pipe")
    modes.add_argument("--synthetic-video", type=Path, metavar="BUNDLE",
                        help="also verify only the pinned synthetic 1080p60 fixture")
    args = parser.parse_args()
    if sys.platform != "win32":
        os.umask(0o077)
    features = "loopback-fixture"
    with tempfile.TemporaryDirectory(prefix="stream-io-native-") as temp:
        folder = Path(temp)
        filters = ["--skip", "video::"]
        if args.synthetic_video is not None:
            prepare_video(args.synthetic_video, folder, check_decode=True)
            filters = ["--show-output"]
        elif args.setup_test is not None:
            prepare_video(args.setup_test, folder, check_decode=False)
            features += ",setup-test"
            filters = ["setup::", "--show-output"]
        elif args.live_test or args.first_run:
            features += ",live-test"
            filters = (["live::guided_first_run", "--show-output"] if args.first_run
                       else ["live::", "--skip", "guided_first_run", "--show-output"])
            codecs = folder / "codecs"
            codecs.mkdir()
            encoder = codecs / "video-encode.exe"
            subprocess.run(
                ["rustc", "--edition=2024", "-Dwarnings",
                 CRATE / "tests" / "owned_pair" / "live_codec.rs", "-o", encoder],
                check=True, cwd=codecs,
            )
            shutil.copy(encoder, codecs / "video-decode.exe")
        prepare(folder)
        env = os.environ.copy()
        env["STREAM_IO_FIXTURE_ROOT"] = temp
        if args.first_run:
            subprocess.run(
                ["cargo", "test", "--frozen", "--features", features, "--lib",
                 "first_run::tests", "--", "--ignored", "--test-threads=1"],
                cwd=CRATE, env=env, check=True,
            )
        subprocess.run(
            ["cargo", "test", "--frozen", "--features", features,
             "--test", "owned_pair", "--", "--ignored", "--test-threads=1", *filters],
            cwd=CRATE, env=env, check=True,
        )
    if folder.exists():
        raise SystemExit("fixture cleanup failed")
    print("Disposable native pair removed.")


if __name__ == "__main__":
    try:
        main()
    except (OSError, subprocess.SubprocessError):
        raise SystemExit("Native pair preparation or verification failed.") from None
