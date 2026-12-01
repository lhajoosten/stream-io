import subprocess
import sys
import tempfile
import unittest
from pathlib import Path


VERSION = b"stream-io-fixture-index,1"
METADATA_HEADER = b"run_id,stream_epoch,qpc_frequency,pattern_start_qpc"
FRAME_HEADER = (
    b"frame_id,byte_offset,byte_length,acquire_start_qpc,acquire_return_qpc,"
    b"source_update_qpc,pts_100ns"
)
METADATA = ("example-run", 0, 10_000_000, 1000)
MAX_FIXTURE_BYTES = 32 * 1024 * 1024

# These are authored NAL envelope markers and dummy payload bytes.
SPS = b"\x00\x00\x00\x01\x67\x80"
PPS = b"\x00\x00\x01\x68\x80"
IDR = b"\x00\x00\x01\x65\x80"
SLICE = b"\x00\x00\x01\x41\x80"
INIT = SPS + PPS + IDR


def index_bytes(rows, metadata=METADATA, newline=b"\n"):
    def row_bytes(row):
        return ",".join(map(str, row)).encode("ascii")

    return newline.join([
        VERSION, METADATA_HEADER, row_bytes(metadata), FRAME_HEADER,
        *map(row_bytes, rows), b"",
    ])


def frame_rows(units):
    rows = []
    offset = 0
    for frame_number, unit in enumerate(units):
        frame_id = 1 + 2 * frame_number
        pts = 166_667 * frame_number
        update = METADATA[3] + pts
        # A buffered update may precede the acquisition call.
        start = update + 2 if frame_number % 2 else update - 2
        rows.append((frame_id, offset, len(unit), start, update + 3, update, pts))
        offset += len(unit)
    return rows


class FixtureCheck(unittest.TestCase):
    def setUp(self):
        scratch = tempfile.TemporaryDirectory()
        self.addCleanup(scratch.cleanup)
        directory = Path(scratch.name)
        self.index = directory / "fixture index.csv"
        self.media = directory / "fixture data.h264"

    def run_cli(self, *args):
        return subprocess.run(
            [str(self.binary), *map(str, args)], capture_output=True, timeout=10,
        )

    def check_fixture(self, index, media, *, error=None, frames=1, run_id="example-run", epoch=0):
        self.index.write_bytes(index)
        self.media.write_bytes(media)
        result = self.run_cli(self.index, self.media)
        if error is None:
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertEqual(result.stderr, b"")
            expected = f"ok run_id={run_id} stream_epoch={epoch} frames={frames} bytes={len(media)}"
            self.assertEqual(result.stdout.strip(), expected.encode("ascii"))
        else:
            self.assert_rejection(result, error)

    def assert_rejection(self, result, error):
        self.assertEqual(result.returncode, 1, (result.stdout, result.stderr))
        self.assertEqual(result.stdout, b"")
        self.assertTrue(result.stderr.startswith(b"error: "), result.stderr)
        self.assertIn(error.encode("ascii"), result.stderr)

    def test_ordered_frames_with_omitted_ids_and_pacing_gaps(self):
        units = [INIT, SLICE, INIT + IDR]
        rows = frame_rows(units)
        rows[2] = (9, rows[2][1], rows[2][2], 501_001, 501_003, 501_000, 500_000)
        for newline in (b"\n", b"\r\n"):
            with self.subTest(newline=newline):
                self.check_fixture(
                    index_bytes(rows, ("test_2", 7, *METADATA[2:]), newline), b"".join(units),
                    frames=3, run_id="test_2", epoch=7,
                )

    def test_exact_timestamp_conversion_at_bounds(self):
        for frequency, delta, pts in (
            (3, 2, 6_666_666),
            (1_000_000_000_000, 999_999_999_999, 9_999_999),
            (10_000_000, 200_000_000, 200_000_000),
        ):
            with self.subTest(frequency=frequency, delta=delta):
                update = (1 << 63) - 1
                origin = update - delta
                rows = [((1 << 64) - 1, 0, len(INIT), update - 1, update, update, pts)]
                self.check_fixture(index_bytes(rows, ("example-run", 0, frequency, origin)), INIT)

    def test_bad_index_encoding_and_shape(self):
        index = index_bytes(frame_rows([INIT]))
        for name, malformed, error in (
            ("empty", b"", "index size"),
            ("bom", b"\xef\xbb\xbf" + index, "index line 1"),
            ("version", index.replace(VERSION, b"stream-io-fixture-index,2"), "index line 1"),
            ("metadata header", index.replace(METADATA_HEADER, b"metadata"), "index line 2"),
            ("frame header", index.replace(FRAME_HEADER, b"fields"), "index line 4"),
            ("blank row", index + b"\n", "index line 6"),
            ("missing field", index.replace(b",1000,0\n", b",1000\n"), "7 comma-separated"),
            ("extra field", index.replace(b",1000,0\n", b",1000,0,9\n"), "7 comma-separated"),
            ("spaces", index.replace(b",1000,0\n", b", 1000,0\n"), "canonical uint64"),
            ("sign", index.replace(b",1000,0\n", b",1000,-0\n"), "canonical uint64"),
            ("leading zero", index.replace(b",1000,0\n", b",1000,00\n"), "canonical uint64"),
            ("nonnumeric", index.replace(b",1000,0\n", b",1000,1e2\n"), "canonical uint64"),
            ("NUL", index.replace(b",1000,0\n", b",1000,0\x00\n"), "canonical uint64"),
            ("overflow", index.replace(b",1000,0\n", b",1000,18446744073709551616\n"),
             "canonical uint64"),
            ("unterminated", index[:-1], "expected a line ending"),
        ):
            with self.subTest(case=name):
                self.check_fixture(malformed, INIT, error=error)

    def test_invalid_metadata(self):
        invalid_metadata = (
            (("", *METADATA[1:]), "run_id"),
            (("x" * 65, *METADATA[1:]), "run_id"),
            (('"example-run"', *METADATA[1:]), "run_id"),
            (("example-run", -1, *METADATA[2:]), "stream_epoch"),
            (("example-run", 0, 0, 1000), "invalid QPC"),
            (("example-run", 0, 1_000_000_000_001, 1000), "invalid QPC"),
            (("example-run", 0, 10_000_000, 1 << 63), "invalid QPC"),
        )
        for metadata, error in invalid_metadata:
            with self.subTest(metadata=metadata):
                self.check_fixture(index_bytes(frame_rows([INIT]), metadata), INIT, error=error)

    def test_invalid_ids_acquisitions_and_timestamps(self):
        units = [INIT, SLICE]
        first, second = frame_rows(units)
        for name, frame_id, start, finish, update, pts, error in (
            ("zero ID", 0, *second[3:], "frame_id"),
            ("duplicate ID", first[0], *second[3:], "strictly increase"),
            ("reversed call", 3, 1200, 1100, 1100, 100, "invalid acquisition"),
            ("overlap", 3, 1002, 1100, 1100, 100, "cannot overlap"),
            ("update after return", 3, 1101, 1102, 1103, 103, "invalid acquisition"),
            ("source before origin", 3, 1101, 1102, 999, 0, "invalid acquisition"),
            ("pointer only", 3, 1101, 1102, 0, 0, "invalid acquisition"),
            ("signed QPC overflow", 3, 1101, 1 << 63, 1100, 100, "invalid acquisition"),
            ("duplicate source and PTS", 3, 1101, 1102, 1000, 0, "strictly increase"),
            ("wrong PTS", 3, 1101, 1102, 1102, 101, "must equal the QPC-derived"),
            ("source beyond window", 3, 200_001_002, 200_001_004, 200_001_001, 200_000_001,
             "beyond the 20-second"),
        ):
            with self.subTest(case=name):
                row = (frame_id, second[1], second[2], start, finish, update, pts)
                self.check_fixture(index_bytes([first, row]), b"".join(units), error=error)

    def test_pts_must_be_unique_even_when_source_updates_differ(self):
        units = [INIT, SLICE]
        rows = [
            (1, 0, len(INIT), 998, 1000, 1000, 0),
            (2, len(INIT), len(SLICE), 1000, 1001, 1001, 0),
        ]
        metadata = ("example-run", 0, 1_000_000_000_000, 1000)
        self.check_fixture(index_bytes(rows, metadata), b"".join(units), error="strictly increase")

    def test_index_must_cover_the_fixture_without_holes_or_overlaps(self):
        units = [INIT, SLICE]
        first, second = frame_rows(units)
        for name, rows, error in (
            ("no rows", [], "cover the entire fixture"),
            ("partial coverage", [first], "cover the entire fixture"),
            ("starts late", [(first[0], 1, *first[2:]), second], "byte_offset"),
            ("gap", [first, (second[0], second[1] + 1, *second[2:])], "byte_offset"),
            ("overlap", [first, (second[0], second[1] - 1, *second[2:])], "byte_offset"),
            ("zero length", [(*first[:2], 0, *first[3:]), second], "byte_length"),
            ("past end", [first, (*second[:2], second[2] + 1, *second[3:])], "byte_length"),
            ("overflowing sum", [first, (*second[:2], (1 << 64) - 1, *second[3:])], "byte_length"),
            ("split payload", [(*first[:2], first[2] - 1, *first[3:]),
                               (second[0], second[1] - 1, second[2] + 1, *second[3:])],
             "no payload bytes"),
            ("split start code", [(*first[:2], first[2] + 1, *first[3:]),
                                  (second[0], second[1] + 1, second[2] - 1, *second[3:])],
             "begin with an Annex B start code"),
        ):
            with self.subTest(case=name):
                self.check_fixture(index_bytes(rows), b"".join(units), error=error)

    def test_initialization_and_nal_envelopes(self):
        for name, units, error in (
            ("prefix", [b"\xff" + INIT], "begin with an Annex B start code"),
            ("initial non-IDR", [SLICE], "first access unit must contain an IDR"),
            ("no picture", [INIT, SPS + PPS], "must contain a picture slice"),
            ("missing PPS", [SPS + IDR], "requires SPS then PPS"),
            ("missing SPS", [PPS + IDR], "requires SPS then PPS"),
            ("order", [PPS + SPS + IDR], "requires SPS then PPS"),
            ("late PPS", [SPS + IDR + PPS], "requires SPS then PPS"),
            ("no init at later IDR", [INIT, IDR], "requires SPS then PPS"),
            ("mixed slices", [INIT, INIT + SLICE], "mixes IDR and non-IDR"),
            ("start with no header", [INIT + b"\x00\x00\x01"], "has no NAL header"),
            ("empty SPS", [SPS[:-1] + PPS + IDR], "has no payload bytes"),
            ("empty PPS", [SPS + PPS[:-1] + IDR], "has no payload bytes"),
            ("empty IDR", [INIT[:-1]], "has no payload bytes"),
            ("zero IDR tail", [INIT[:-1] + b"\x00\x00"], "has no payload bytes"),
            ("forbidden bit", [INIT[:-2] + b"\xe5\x80"], "unsupported Annex B NAL header"),
            ("reserved type", [INIT, b"\x00\x00\x01\x1f\x80"], "unsupported Annex B NAL header"),
        ):
            with self.subTest(case=name):
                self.check_fixture(index_bytes(frame_rows(units)), b"".join(units), error=error)

    def test_fixture_size_limits(self):
        self.check_fixture(index_bytes(frame_rows([INIT])), b"", error="fixture size")
        maximum = INIT + b"\x80" * (MAX_FIXTURE_BYTES - len(INIT))
        self.check_fixture(index_bytes(frame_rows([maximum])), maximum)
        self.check_fixture(index_bytes(frame_rows([INIT])), maximum + b"\x80", error="fixture size")
        self.check_fixture(b"a" * (256 * 1024 + 1), INIT, error="index size")

    def test_frame_count_limit(self):
        units = [INIT] + [SLICE] * 1199
        self.check_fixture(index_bytes(frame_rows(units)), b"".join(units), frames=1200)
        units.append(SLICE)
        self.check_fixture(index_bytes(frame_rows(units)), b"".join(units), error="more than 1200")

    def test_cli_usage_and_file_errors(self):
        result = self.run_cli()
        self.assertEqual(result.returncode, 2, result.stderr)
        self.assertEqual(result.stdout, b"")
        self.assertIn(b"usage: fixture-check ", result.stderr)
        self.assert_rejection(self.run_cli(self.index, self.media), "index path")
        self.index.write_bytes(index_bytes(frame_rows([INIT])))
        self.assert_rejection(self.run_cli(self.index, self.media), "fixture path")
        self.assert_rejection(self.run_cli(self.index.parent, self.media), "index path")


if __name__ == "__main__":
    if len(sys.argv) != 2:
        sys.exit("usage: python3 test_fixture_index.py <fixture-check binary>")
    FixtureCheck.binary = Path(sys.argv[1]).resolve()
    unittest.main(argv=[sys.argv[0]], verbosity=2)
