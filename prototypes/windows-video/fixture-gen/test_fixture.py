import json
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

import fixture


def packets():
    return [
        {"pos": str(i * 5), "size": "5", "flags": "K_" if i == 0 else "__"}
        for i in range(fixture.FRAME_COUNT)
    ]


def frames():
    return [
        {
            **fixture.EXPECTED_FRAME_FIELDS,
            "key_frame": 1 if i == 0 else 0,
            "pict_type": "I" if i == 0 else "P",
        }
        for i in range(fixture.FRAME_COUNT)
    ]


TRACE_60HZ = b"""\
[trace_headers] 62 frame_mbs_only_flag 1 = 1
[trace_headers] 107 num_units_in_tick 00000001 = 1
[trace_headers] 139 time_scale 01111000 = 120
[trace_headers] 171 fixed_frame_rate_flag 1 = 1
"""


class FixtureContract(unittest.TestCase):
    def test_requires_progressive_fixed_60hz_vui(self):
        fixture.validate_timing(TRACE_60HZ)
        for actual, replacement in ((b"= 120", b"= 119"),
                                    (b"num_units_in_tick", b"unknown"),
                                    (b"frame_mbs_only_flag 1 = 1", b"frame_mbs_only_flag 0 = 0")):
            with self.subTest(field=actual):
                with self.assertRaisesRegex(ValueError, "timing field"):
                    fixture.validate_timing(TRACE_60HZ.replace(actual, replacement))

    def test_exact_v1_index_and_integer_pts(self):
        lines = fixture.fixture_index(packets(), 300).decode("ascii").splitlines()
        self.assertEqual(lines[:3], [
            "stream-io-fixture-index,1",
            "run_id,stream_epoch,qpc_frequency,pattern_start_qpc",
            "synthetic-60,0,60,1",
        ])
        self.assertEqual(lines[4], "1,0,5,1,1,1,0")
        self.assertEqual(lines[5], "2,5,5,2,2,2,166666")
        self.assertEqual(lines[63], "60,295,5,60,60,60,9833333")
        timestamps = [int(line.rsplit(",", 1)[1]) for line in lines[4:]]
        self.assertTrue(all(b > a for a, b in zip(timestamps, timestamps[1:])))

    def test_rejects_bad_count_offsets_lengths_and_keyframes(self):
        with self.assertRaisesRegex(ValueError, "exactly 60"):
            fixture.fixture_index(packets()[:-1], 300)
        for i, key, value in ((1, "pos", "6"), (59, "size", "6"),
                              (1, "size", "0"), (0, "flags", "__"),
                              (1, "flags", "K_"), (1, "pos", "N/A")):
            with self.subTest(field=key, value=value):
                changed = packets()
                changed[i][key] = value
                with self.assertRaises(ValueError):
                    fixture.fixture_index(changed, 300)
        with self.assertRaisesRegex(ValueError, "cover"):
            fixture.fixture_index(packets(), 301)

    def test_rejects_wrong_decoded_frame_count_b_frames_and_dimensions(self):
        fixture.validate_frames(frames())
        with self.assertRaisesRegex(ValueError, "exactly 60"):
            fixture.validate_frames(frames()[:-1])
        for key, invalid in (("pict_type", "B"), ("width", 1280), ("key_frame", 1)):
            with self.subTest(field=key):
                changed = frames()
                changed[-1][key] = invalid
                with self.assertRaisesRegex(ValueError, "tick 59"):
                    fixture.validate_frames(changed)

    def test_inspection_requires_ffmpeg_software_decode_and_accepts_exact_metadata(self):
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / fixture.STREAM_NAME
            path.write_bytes(b"x" * 300)
            expected = fixture.fixture_index(packets(), 300)
            with patch.object(fixture, "run_tool", side_effect=[
                json.dumps({"streams": [fixture.EXPECTED_VIDEO], "packets": packets()}).encode(),
                json.dumps({"frames": frames()}).encode(),
                TRACE_60HZ,
                b"",
            ]) as run:
                self.assertEqual(fixture.inspect_stream(path, "ffprobe", "ffmpeg"), expected)
            decoder = run.call_args.args[0]
            self.assertEqual(decoder[0], "ffmpeg")
            self.assertIn("-xerror", decoder)
            self.assertIn("-hwaccel", decoder)
            self.assertIn("none", decoder)
            self.assertIn("null", decoder)

    def test_verify_rejects_unmatched_hash_before_any_decoder(self):
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp)
            (path / fixture.INDEX_NAME).write_bytes(b"index")
            (path / fixture.STREAM_NAME).write_bytes(b"stream")
            manifest = {
                **fixture.describe_pair(path),
                "tools": {
                    "ffmpeg": {"version": "example", "sha256": "a" * 64},
                    "ffprobe": {"version": "example", "sha256": "b" * 64},
                    "pattern_sha256": "c" * 64,
                },
            }
            (path / fixture.MANIFEST_NAME).write_text(json.dumps(manifest), encoding="utf-8")
            (path / fixture.STREAM_NAME).write_bytes(b"tamper")
            with patch.object(fixture, "run_tool") as run:
                with self.assertRaisesRegex(ValueError, "does not match"):
                    fixture.verify(path, "fixture-check", "ffprobe", "ffmpeg")
            run.assert_not_called()


    def test_qhd_has_separate_identity_and_requires_exact_coded_geometry(self):
        qhd = fixture.QHD
        lines = fixture.fixture_index(packets(), 300, qhd).decode("ascii").splitlines()
        self.assertEqual(lines[0], "stream-io-fixture-index,1")
        self.assertEqual(lines[2], "synthetic-1440p60,0,60,1")
        self.assertEqual(lines[-1], "60,295,5,60,60,60,9833333")
        coded = (
            b"[trace_headers] 50 pic_width_in_mbs_minus1 00000001 = 159\n"
            b"[trace_headers] 51 pic_height_in_map_units_minus1 00000001 = 89\n"
            b"[trace_headers] 55 frame_cropping_flag 0 = 0\n"
        )
        fixture.validate_timing(TRACE_60HZ + coded, qhd)
        for trace in (TRACE_60HZ, TRACE_60HZ + coded.replace(b"= 159", b"= 119"),
                      TRACE_60HZ + coded.replace(b"= 89", b"= 67"),
                      TRACE_60HZ + coded.replace(b"frame_cropping_flag 0 = 0",
                                                 b"frame_cropping_flag 1 = 1")):
            with self.subTest(trace=trace):
                with self.assertRaisesRegex(ValueError, "timing field"):
                    fixture.validate_timing(trace, qhd)

    def test_each_profile_rejects_the_other_profiles_manifest_and_frames(self):
        for trusted, wrong in ((fixture.BASELINE, fixture.QHD), (fixture.QHD, fixture.BASELINE)):
            with self.subTest(trusted=trusted.run_id):
                wrong_frames = [dict(frame, width=wrong.width, height=wrong.height)
                                for frame in frames()]
                with self.assertRaisesRegex(ValueError, "unexpected decoded picture"):
                    fixture.validate_frames(wrong_frames, trusted)
                with tempfile.TemporaryDirectory() as tmp:
                    path = Path(tmp)
                    # Rename the files to the expected names to exercise manifest
                    # rejection rather than merely missing filenames.
                    for profile in (trusted, wrong):
                        (path / profile.index_name).write_bytes(b"index")
                        (path / profile.stream_name).write_bytes(b"stream")
                    proof = fixture.describe_pair(path, wrong)
                    (path / fixture.MANIFEST_NAME).write_text(
                        json.dumps({**proof, "tools": {}}), encoding="utf-8")
                    with patch.object(fixture, "run_tool") as run:
                        with self.assertRaisesRegex(ValueError, "does not match"):
                            fixture.verify(path, "fixture-check", "ffprobe", "ffmpeg", trusted)
                    run.assert_not_called()

    def test_generate_wont_reuse_destination(self):
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp)
            sentinel = path / "existing.txt"
            sentinel.write_bytes(b"retain")
            with patch.object(fixture, "encode") as encode:
                with self.assertRaisesRegex(ValueError, "must not already exist"):
                    fixture.generate(path, None, None, None, None)
            encode.assert_not_called()
            self.assertEqual(sentinel.read_bytes(), b"retain")


if __name__ == "__main__":
    unittest.main()
