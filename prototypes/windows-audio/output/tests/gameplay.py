"""Disposable Linux gameplay pair with generated video and mock audio devices."""
import hashlib
import json
import os
from pathlib import Path
import select
import shutil
import socket
import subprocess
import sys
import tempfile

OUTPUT = Path(__file__).resolve().parents[1]
TESTS = OUTPUT.parents[1] / "lan-video-contract/native-session/tests"
sys.path.insert(0, str(TESTS))
from run_owned_pair import prepare  # noqa: E402


def test_binary():
    built = subprocess.run(
        ["cargo", "test", "--frozen", "-j2", "--bin", "stream-io-audio-output",
         "--no-run", "--message-format=json"],
        cwd=OUTPUT, check=True, stdout=subprocess.PIPE, text=True,
    )
    binaries = [row["executable"] for line in built.stdout.splitlines()
                if (row := json.loads(line)).get("executable")]
    if len(binaries) != 1:
        raise SystemExit("Expected one output test executable.")
    return binaries[0]


def run(root, binary):
    prepare(root)
    encoder = root / "video-share.exe"
    subprocess.run(["rustc", "--edition=2024", "-Dwarnings",
                    TESTS / "owned_pair/live_codec.rs", "-o", encoder], check=True)
    shutil.copy(encoder, root / "video-decode.exe")
    pin = hashlib.sha256(encoder.read_bytes()).hexdigest()
    hint = hashlib.sha256((root / "laptop.der").read_bytes()).hexdigest()[:16].upper()
    with socket.socket() as reservation:
        reservation.bind(("127.0.0.1", 0))
        port = reservation.getsockname()[1]
        for local, peer in [("host", "laptop"), ("laptop", "host")]:
            profile = root / local
            profile.mkdir()
            for source, target in [
                ("root", "root"), (local, "identity"), (local + "-key", "identity-key"),
                (peer, "peer"),
            ]:
                shutil.copyfile(root / (source + ".der"), profile / (target + ".der"))
            (profile / "host-address.txt").write_text(f"127.0.0.1:{port}", encoding="ascii")
            (profile / "client-ip.txt").write_text("127.0.0.1", encoding="ascii")

    args = [binary, "--ignored", "--exact", "--nocapture",
            "game::tests::live::simultaneous_video_audio_device_replacement_and_held_input"]
    env = dict(os.environ, STREAM_IO_FIXTURE_ROOT=str(root), STREAM_IO_FIXTURE_PIN=pin,
               STREAM_IO_FIXTURE_HINT=hint)
    env.pop("STREAM_IO_FIXTURE_SESSION", None)
    with subprocess.Popen(args, env=dict(env, STREAM_IO_FIXTURE_ROLE="host"),
                          stderr=subprocess.PIPE) as host:
        try:
            if not select.select([host.stderr], [], [], 10)[0] or (
                host.stderr.readline().strip() != b"listener open for 60 seconds"
            ):
                raise SystemExit("Gameplay test listener did not start.")
            subprocess.run(args, env=dict(env, STREAM_IO_FIXTURE_ROLE="laptop"),
                           check=True, timeout=15)
            if host.wait(timeout=10) != 0:
                raise SystemExit("Host fixture failed.")
        finally:
            if host.poll() is None:
                host.kill()


if __name__ == "__main__":
    if not sys.platform.startswith("linux") or len(sys.argv) != 1:
        raise SystemExit("Run without arguments on Linux.")
    os.umask(0o077)
    binary = test_binary()
    with tempfile.TemporaryDirectory(prefix="stream-io-game-") as temp:
        run(Path(temp), binary)
    if Path(temp).exists():
        raise SystemExit("Fixture cleanup failed.")
    print("Disposable gameplay pair removed.")
