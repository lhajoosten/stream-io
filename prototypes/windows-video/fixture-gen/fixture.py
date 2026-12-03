"""Author and verify the offline, synthetic O001 decode fixture (not a capture)."""

import argparse
from dataclasses import dataclass
import hashlib
import json
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile


WIDTH = 1920
HEIGHT = 1080
RATE = FRAME_COUNT = 60
MAX_STREAM_BYTES = 32 * 1024 * 1024
MAX_INDEX_BYTES = 256 * 1024
MAX_MANIFEST_BYTES = 16 * 1024
DEADLINE = 120
INDEX_NAME = "synthetic-60.csv"
STREAM_NAME = "synthetic-60.h264"
MANIFEST_NAME = "manifest.json"
SCHEMA = "stream-io-synthetic-h264-v1"
RUN_ID = "synthetic-60"
ORIGIN = 1
EXPECTED_VIDEO = {
    "codec_name": "h264", "profile": "Main", "level": 42,
    "width": WIDTH, "height": HEIGHT, "pix_fmt": "yuv420p",
    "has_b_frames": 0, "color_space": "bt709", "color_range": "tv",
    "color_transfer": "bt709", "color_primaries": "bt709",
}
EXPECTED_FRAME_FIELDS = {"width": WIDTH, "height": HEIGHT}


@dataclass(frozen=True)
class FixtureProfile:
    run_id: str
    width: int
    height: int
    level: int
    schema: str
    source: str

    @property
    def stream_name(self):
        return f"{self.run_id}.h264"

    @property
    def index_name(self):
        return f"{self.run_id}.csv"

    @property
    def video(self):
        return {**EXPECTED_VIDEO, "width": self.width, "height": self.height, "level": self.level}


BASELINE = FixtureProfile(RUN_ID, WIDTH, HEIGHT, 42, SCHEMA,
                          "synthetic PatternFrame, never desktop capture")
QHD = FixtureProfile("synthetic-1440p60", 2560, 1440, 51,
                     "stream-io-synthetic-h264-1440p-v1",
                     "synthetic 1920x1080 PatternFrame upscaled to 2560x1440, never desktop capture")
PROFILES = {"1080p60": BASELINE, "1440p60": QHD}


def run_tool(args, *, stdin=None, read_trace_log=False):
    """Run one bounded local tool, with stderr allowed for trace_headers only."""
    result = subprocess.run(
        args, stdin=stdin if stdin is not None else subprocess.DEVNULL,
        stdout=subprocess.PIPE, stderr=subprocess.PIPE, timeout=DEADLINE,
    )
    if result.returncode or (result.stderr and not read_trace_log):
        detail = result.stderr.decode("utf-8", "replace").strip()
        raise ValueError(f"{Path(args[0]).name} failed ({result.returncode}): {detail[-2000:]}")
    return result.stderr if read_trace_log else result.stdout


def bounded_file(path, maximum):
    if path.is_symlink() or not path.is_file():
        raise ValueError(f"expected regular file: {path.name}")
    size = path.stat().st_size
    if not 0 < size <= maximum:
        raise ValueError(f"{path.name} must be 1..{maximum} bytes")
    return size


def sha256(path):
    digest = hashlib.sha256()
    with path.open("rb") as stream:
        while chunk := stream.read(1024 * 1024):
            digest.update(chunk)
    return digest.hexdigest()


def fixture_index(packets, stream_size, profile=BASELINE):
    """Make canonical v1 metadata; timestamps are synthetic, never QPC observations."""
    if len(packets) != FRAME_COUNT:
        raise ValueError(f"expected exactly {FRAME_COUNT} access units")
    lines = [
        "stream-io-fixture-index,1",
        "run_id,stream_epoch,qpc_frequency,pattern_start_qpc",
        f"{profile.run_id},0,{RATE},{ORIGIN}",
        "frame_id,byte_offset,byte_length,acquire_start_qpc,acquire_return_qpc,"
        "source_update_qpc,pts_100ns",
    ]
    offset = 0
    for tick, packet in enumerate(packets):
        try:
            position, length = int(packet["pos"]), int(packet["size"])
            key = "K" in packet["flags"]
        except (KeyError, TypeError, ValueError) as error:
            raise ValueError("invalid ffprobe packet metadata") from error
        if position != offset or length <= 0 or length > stream_size - position:
            raise ValueError(f"invalid or discontinuous access unit at tick {tick}")
        if key != (tick == 0):
            raise ValueError(f"unexpected keyframe flag at tick {tick}")
        qpc = ORIGIN + tick
        pts = tick * 10_000_000 // RATE
        lines.append(f"{tick + 1},{offset},{length},{qpc},{qpc},{qpc},{pts}")
        offset += length
    if offset != stream_size:
        raise ValueError("access units do not cover the Annex B stream")
    return ("\n".join(lines) + "\n").encode("ascii")


def validate_frames(frames, profile=BASELINE):
    if len(frames) != FRAME_COUNT:
        raise ValueError(f"software decoder did not produce exactly {FRAME_COUNT} frames")
    for tick, frame in enumerate(frames):
        expected = {
            "width": profile.width, "height": profile.height,
            "key_frame": 1 if tick == 0 else 0,
            "pict_type": "I" if tick == 0 else "P",
        }
        if (not isinstance(frame, dict)
            or any(frame.get(key) != value for key, value in expected.items())):
            raise ValueError(f"unexpected decoded picture at tick {tick}: {frame}")


def validate_timing(trace, profile=BASELINE):
    # Raw H.264 demuxer rates can be guesses. Check the actual progressive SPS VUI.
    expected = {"frame_mbs_only_flag": 1, "num_units_in_tick": 1,
                "time_scale": 2 * RATE, "fixed_frame_rate_flag": 1}
    if profile == QHD:
        expected.update(pic_width_in_mbs_minus1=159, pic_height_in_map_units_minus1=89,
                        frame_cropping_flag=0)
    for field, value in expected.items():
        matches = re.findall(rb"\b" + field.encode("ascii") + rb"\s+[01]+\s+=\s+(\d+)", trace)
        if not matches or any(int(found) != value for found in matches):
            raise ValueError(f"unexpected coded 60 Hz timing field: {field}")


def inspect_stream(path, ffprobe, ffmpeg, profile=BASELINE):
    size = bounded_file(path, MAX_STREAM_BYTES)
    common = [ffprobe, "-v", "error", "-f", "h264", "-i", str(path),
              "-select_streams", "v:0", "-of", "json"]
    video = profile.video
    entries = "stream=" + ",".join(video) + ":packet=pos,size,flags"
    probe = json.loads(run_tool([
        *common, "-read_intervals", "%+#61", "-show_streams", "-show_packets", "-show_entries", entries,
    ]))
    streams = probe.get("streams", [])
    if (len(streams) != 1
        or any(streams[0].get(key) != value for key, value in video.items())):
        raise ValueError(f"unexpected H.264 stream attributes: {streams}")
    index = fixture_index(probe.get("packets", []), size, profile)
    decoded = json.loads(run_tool([
        *common, "-err_detect", "explode", "-show_frames", "-show_entries",
        "frame=width,height,key_frame,pict_type",
    ]))
    validate_frames(decoded.get("frames", []), profile)
    trace = run_tool([
        ffmpeg, "-nostdin", "-v", "info", "-xerror", "-f", "h264", "-i", str(path),
        "-map", "0:v:0", "-c:v", "copy", "-bsf:v", "trace_headers", "-f", "null", "-",
    ], read_trace_log=True)
    validate_timing(trace, profile)
    # Decode the entire stream via the software H.264 decoder without retaining pixels.
    run_tool([ffmpeg, "-nostdin", "-v", "error", "-xerror", "-err_detect", "explode",
              "-hwaccel", "none", "-c:v", "h264", "-threads", "1",
              "-f", "h264", "-i", str(path), "-map", "0:v:0", "-f", "null", "-"])
    return index


def describe_pair(folder, profile=BASELINE):
    stream = folder / profile.stream_name
    index = folder / profile.index_name
    return {
        "schema": profile.schema, "source": profile.source,
        "frame_count": FRAME_COUNT, "video": profile.video, "encoded_fps": RATE,
        "clock": {"kind": "synthetic", "ticks_per_second": RATE, "origin": ORIGIN},
        "stream": {"name": profile.stream_name, "bytes": bounded_file(stream, MAX_STREAM_BYTES),
                   "sha256": sha256(stream)},
        "index": {"name": profile.index_name, "bytes": bounded_file(index, MAX_INDEX_BYTES),
                  "sha256": sha256(index)},
    }


def valid_digest(value):
    return isinstance(value, str) and re.fullmatch(r"[a-f0-9]{64}", value) is not None


def verify(folder, fixture_check, ffprobe, ffmpeg, profile=BASELINE):
    manifest_path = folder / MANIFEST_NAME
    bounded_file(manifest_path, MAX_MANIFEST_BYTES)
    manifest = json.loads(manifest_path.read_bytes())
    proof = describe_pair(folder, profile)
    if not isinstance(manifest, dict) or set(manifest) != {*proof, "tools"}:
        raise ValueError("invalid manifest fields")
    if any(manifest[key] != value for key, value in proof.items()):
        raise ValueError("manifest does not match the fixed contract or fixture bytes")
    tools = manifest["tools"]
    if not isinstance(tools, dict) or set(tools) != {"ffmpeg", "ffprobe", "pattern_sha256"}:
        raise ValueError("invalid generator provenance")
    for tool in (tools["ffmpeg"], tools["ffprobe"]):
        if (not isinstance(tool, dict) or set(tool) != {"version", "sha256"}
            or not isinstance(tool["version"], str) or not tool["version"]
            or not valid_digest(tool["sha256"])):
            raise ValueError("invalid FFmpeg tool provenance")
    if not valid_digest(tools["pattern_sha256"]):
        raise ValueError("invalid pattern executable fingerprint")
    index = folder / profile.index_name
    media = folder / profile.stream_name
    if inspect_stream(media, ffprobe, ffmpeg, profile) != index.read_bytes():
        raise ValueError("v1 index differs from independently derived access unit metadata")
    run_tool([fixture_check, str(index), str(media)])
    return proof["stream"]["sha256"]


def encode(media, pattern_emitter, ffmpeg, profile=BASELINE):
    # The emitter and raw input stay 1080p. Only the opt-in profile resizes.
    geometry = "2560:1440:" if profile == QHD else ""
    level = f"{profile.level // 10}.{profile.level % 10}"
    command = [
        ffmpeg, "-nostdin", "-v", "error", "-xerror", "-n",
        "-f", "rawvideo", "-pixel_format", "bgr0", "-video_size", f"{WIDTH}x{HEIGHT}",
        "-framerate", str(RATE), "-i", "pipe:0",
        "-vf", f"scale={geometry}in_range=pc:out_range=tv:out_color_matrix=bt709,format=yuv420p",
        "-filter_threads", "1", "-threads", "1",
        "-frames:v", str(FRAME_COUNT), "-an", "-c:v", "libx264",
        "-preset", "veryfast", "-tune", "zerolatency", "-profile:v", "main",
        "-level:v", level, "-crf", "18", "-g", str(FRAME_COUNT), "-bf", "0",
        "-x264-params", "cabac=1:scenecut=0:repeat-headers=1:aud=1:"
        "colorprim=bt709:transfer=bt709:colormatrix=bt709",
        "-colorspace", "bt709", "-color_range", "tv", "-color_trc", "bt709",
        "-color_primaries", "bt709", "-fs", str(MAX_STREAM_BYTES), "-f", "h264", str(media),
    ]
    with subprocess.Popen([pattern_emitter], stdout=subprocess.PIPE) as pattern:
        try:
            run_tool(command, stdin=pattern.stdout)
            pattern.stdout.close()
            if pattern.wait(timeout=10) != 0:
                raise ValueError("synthetic pattern emitter failed")
        finally:
            if pattern.poll() is None:
                pattern.kill()


def tool_provenance(tool):
    return {"version": run_tool([tool, "-version"]).decode("utf-8").splitlines()[0],
            "sha256": sha256(tool)}


def tool_path(command):
    path = shutil.which(command)
    if path is None:
        raise ValueError(f"executable not found: {command}")
    return Path(path).resolve(strict=True)


def generate(folder, fixture_check, ffprobe, ffmpeg, pattern_emitter, profile=BASELINE):
    if folder.exists() or folder.is_symlink():
        raise ValueError("output bundle path must not already exist")
    with tempfile.TemporaryDirectory(prefix=".stream-io-fixture-", dir=folder.parent) as temp:
        staging = Path(temp)
        stream = staging / profile.stream_name
        index = staging / profile.index_name
        encode(stream, pattern_emitter, ffmpeg, profile)
        index.write_bytes(inspect_stream(stream, ffprobe, ffmpeg, profile))
        run_tool([fixture_check, str(index), str(stream)])
        manifest = {
            **describe_pair(staging, profile),
            "tools": {
                "ffmpeg": tool_provenance(ffmpeg),
                "ffprobe": tool_provenance(ffprobe),
                "pattern_sha256": sha256(pattern_emitter),
            },
        }
        (staging / MANIFEST_NAME).write_text(
            json.dumps(manifest, sort_keys=True, indent=2) + "\n", encoding="utf-8",
        )
        folder.mkdir()  # Reserve a new destination; never use an existing bundle.
        moved = []
        try:
            # The manifest is the completion marker, published after both other files.
            for name in (profile.stream_name, profile.index_name, MANIFEST_NAME):
                target = folder / name
                with (staging / name).open("rb") as source, target.open("xb") as destination:
                    moved.append(target)
                    shutil.copyfileobj(source, destination)
        except OSError:
            for path in reversed(moved):
                path.unlink()
            if not any(folder.iterdir()):
                folder.rmdir()
            raise
        return manifest["stream"]["sha256"]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("mode", choices=("generate", "verify"))
    parser.add_argument("bundle", type=Path)
    parser.add_argument("--fixture-check", required=True, type=Path)
    parser.add_argument("--pattern-emitter", type=Path)
    parser.add_argument("--ffmpeg", default="ffmpeg")
    parser.add_argument("--ffprobe", default="ffprobe")
    parser.add_argument("--profile", choices=PROFILES, default="1080p60")
    args = parser.parse_args()
    if args.mode == "generate" and args.pattern_emitter is None:
        parser.error("generate requires --pattern-emitter")
    try:
        # Keep the final destination itself unresolved, so a symlink is rejected.
        folder = args.bundle.parent.resolve(strict=True) / args.bundle.name
        checker = args.fixture_check.resolve(strict=True)
        ffmpeg, ffprobe = tool_path(args.ffmpeg), tool_path(args.ffprobe)
        if args.mode == "generate":
            emitter = args.pattern_emitter.resolve(strict=True)
            result = generate(folder, checker, ffprobe, ffmpeg, emitter, PROFILES[args.profile])
        else:
            result = verify(folder, checker, ffprobe, ffmpeg, PROFILES[args.profile])
        print(f"ok synthetic_aus={FRAME_COUNT} sha256={result}")
        return 0
    except (OSError, ValueError, UnicodeError, subprocess.SubprocessError) as error:
        print(f"error: {error}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    sys.exit(main())
