import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { test } from "node:test";

const VERSION = "stream-io-fixture-index,1";
const METADATA_HEADER = "run_id,stream_epoch,qpc_frequency,pattern_start_qpc";
const FRAME_HEADER =
  "frame_id,byte_offset,byte_length,acquire_start_qpc,acquire_return_qpc," +
  "source_update_qpc,pts_100ns";
const METADATA = ["example-run", 0, 10_000_000, 1000];
const MAX_FIXTURE_BYTES = 32 * 1024 * 1024;
const MAX_U64 = (1n << 64n) - 1n;
const MAX_I64 = (1n << 63n) - 1n;
const ERROR_PREFIX = Buffer.from("error: ");

// These are authored NAL envelope markers and dummy payload bytes.
const SPS = Buffer.from([0x00, 0x00, 0x00, 0x01, 0x67, 0x80]);
const PPS = Buffer.from([0x00, 0x00, 0x01, 0x68, 0x80]);
const IDR = Buffer.from([0x00, 0x00, 0x01, 0x65, 0x80]);
const SLICE = Buffer.from([0x00, 0x00, 0x01, 0x41, 0x80]);
const INIT = Buffer.concat([SPS, PPS, IDR]);

if (process.argv.length !== 3) {
  console.error("usage: node test_fixture_index.mjs <fixture-check binary>");
  process.exit(1);
}
const binary = resolve(process.argv[2]);

function indexText(rows, metadata = METADATA, newline = "\n") {
  return [
    VERSION,
    METADATA_HEADER,
    metadata.join(","),
    FRAME_HEADER,
    ...rows.map((row) => row.join(",")),
    "",
  ].join(newline);
}

function frameRows(units) {
  let offset = 0;
  return units.map((unit, frameNumber) => {
    const frameId = 1 + 2 * frameNumber;
    const pts = 166_667 * frameNumber;
    const update = METADATA[3] + pts;
    // A buffered update may precede the acquisition call.
    const start = frameNumber % 2 ? update + 2 : update - 2;
    const row = [frameId, offset, unit.length, start, update + 3, update, pts];
    offset += unit.length;
    return row;
  });
}

function runCli(...args) {
  const result = spawnSync(binary, args, { timeout: 10_000, killSignal: "SIGKILL" });
  assert.ifError(result.error);
  return result;
}

function assertRejection(result, error) {
  assert.equal(result.status, 1, [result.stdout, result.stderr].join("\n"));
  assert.equal(result.stdout.length, 0);
  assert.ok(result.stderr.subarray(0, ERROR_PREFIX.length).equals(ERROR_PREFIX), result.stderr.toString());
  assert.ok(result.stderr.includes(error), result.stderr.toString());
}

function fixtureCheck(t) {
  const directory = mkdtempSync(join(tmpdir(), "stream-io-fixture-index-"));
  t.after(() => rmSync(directory, { recursive: true, force: true }));
  const index = join(directory, "fixture index.csv");
  const media = join(directory, "fixture data.h264");

  function checkFixture(text, bytes, { error, frames = 1, runId = "example-run", epoch = 0 } = {}) {
    // Preserve each byte of malformed cases such as the UTF-8 BOM and NUL.
    writeFileSync(index, text, "latin1");
    writeFileSync(media, bytes);
    const result = runCli(index, media);
    if (error !== undefined) {
      assertRejection(result, error);
      return;
    }
    assert.equal(result.status, 0, result.stderr.toString());
    assert.equal(result.stderr.length, 0);
    const expected = "ok run_id=" + runId + " stream_epoch=" + epoch +
      " frames=" + frames + " bytes=" + bytes.length;
    // Strip the same ASCII whitespace at the CLI output boundary as bytes.strip().
    assert.equal(result.stdout.toString("latin1").replace(/^[\x09-\x0d ]+|[\x09-\x0d ]+$/g, ""), expected);
  }

  return { directory, index, media, checkFixture };
}

test("test_ordered_frames_with_omitted_ids_and_pacing_gaps", async (t) => {
  const { checkFixture } = fixtureCheck(t);
  const units = [INIT, SLICE, Buffer.concat([INIT, IDR])];
  const rows = frameRows(units);
  rows[2] = [9, rows[2][1], rows[2][2], 501_001, 501_003, 501_000, 500_000];
  const metadata = ["test_2", 7, ...METADATA.slice(2)];
  for (const [name, newline] of [["LF", "\n"], ["CRLF", "\r\n"]]) {
    await t.test(name, () => {
      checkFixture(indexText(rows, metadata, newline), Buffer.concat(units), {
        frames: 3,
        runId: "test_2",
        epoch: 7,
      });
    });
  }
});

test("test_exact_timestamp_conversion_at_bounds", async (t) => {
  const { checkFixture } = fixtureCheck(t);
  for (const [frequency, delta, pts] of [
    [3, 2n, 6_666_666],
    [1_000_000_000_000, 999_999_999_999n, 9_999_999],
    [10_000_000, 200_000_000n, 200_000_000],
  ]) {
    await t.test("frequency=" + frequency + " delta=" + delta, () => {
      const update = MAX_I64;
      const origin = update - delta;
      const rows = [[MAX_U64, 0, INIT.length, update - 1n, update, update, pts]];
      checkFixture(indexText(rows, ["example-run", 0, frequency, origin]), INIT);
    });
  }
});

test("test_bad_index_encoding_and_shape", async (t) => {
  const { checkFixture } = fixtureCheck(t);
  const index = indexText(frameRows([INIT]));
  for (const [name, malformed, error] of [
    ["empty", "", "index size"],
    ["bom", "\xef\xbb\xbf" + index, "index line 1"],
    ["version", index.replace(VERSION, "stream-io-fixture-index,2"), "index line 1"],
    ["metadata header", index.replace(METADATA_HEADER, "metadata"), "index line 2"],
    ["frame header", index.replace(FRAME_HEADER, "fields"), "index line 4"],
    ["blank row", index + "\n", "index line 6"],
    ["missing field", index.replace(",1000,0\n", ",1000\n"), "7 comma-separated"],
    ["extra field", index.replace(",1000,0\n", ",1000,0,9\n"), "7 comma-separated"],
    ["spaces", index.replace(",1000,0\n", ", 1000,0\n"), "canonical uint64"],
    ["sign", index.replace(",1000,0\n", ",1000,-0\n"), "canonical uint64"],
    ["leading zero", index.replace(",1000,0\n", ",1000,00\n"), "canonical uint64"],
    ["nonnumeric", index.replace(",1000,0\n", ",1000,1e2\n"), "canonical uint64"],
    ["NUL", index.replace(",1000,0\n", ",1000,0\x00\n"), "canonical uint64"],
    ["overflow", index.replace(",1000,0\n", ",1000,18446744073709551616\n"), "canonical uint64"],
    ["unterminated", index.slice(0, -1), "expected a line ending"],
  ]) {
    await t.test(name, () => checkFixture(malformed, INIT, { error }));
  }
});

test("test_invalid_metadata", async (t) => {
  const { checkFixture } = fixtureCheck(t);
  for (const [metadata, error] of [
    [["", ...METADATA.slice(1)], "run_id"],
    [["x".repeat(65), ...METADATA.slice(1)], "run_id"],
    [['"example-run"', ...METADATA.slice(1)], "run_id"],
    [["example-run", -1, ...METADATA.slice(2)], "stream_epoch"],
    [["example-run", 0, 0, 1000], "invalid QPC"],
    [["example-run", 0, 1_000_000_000_001, 1000], "invalid QPC"],
    [["example-run", 0, 10_000_000, MAX_I64 + 1n], "invalid QPC"],
  ]) {
    await t.test(metadata.join(","), () => {
      checkFixture(indexText(frameRows([INIT]), metadata), INIT, { error });
    });
  }
});

test("test_invalid_ids_acquisitions_and_timestamps", async (t) => {
  const { checkFixture } = fixtureCheck(t);
  const units = [INIT, SLICE];
  const [first, second] = frameRows(units);
  for (const [name, frameId, start, finish, update, pts, error] of [
    ["zero ID", 0, ...second.slice(3), "frame_id"],
    ["duplicate ID", first[0], ...second.slice(3), "strictly increase"],
    ["reversed call", 3, 1200, 1100, 1100, 100, "invalid acquisition"],
    ["overlap", 3, 1002, 1100, 1100, 100, "cannot overlap"],
    ["update after return", 3, 1101, 1102, 1103, 103, "invalid acquisition"],
    ["source before origin", 3, 1101, 1102, 999, 0, "invalid acquisition"],
    ["pointer only", 3, 1101, 1102, 0, 0, "invalid acquisition"],
    ["signed QPC overflow", 3, 1101, MAX_I64 + 1n, 1100, 100, "invalid acquisition"],
    ["duplicate source and PTS", 3, 1101, 1102, 1000, 0, "strictly increase"],
    ["wrong PTS", 3, 1101, 1102, 1102, 101, "must equal the QPC-derived"],
    ["source beyond window", 3, 200_001_002, 200_001_004, 200_001_001, 200_000_001, "beyond the 20-second"],
  ]) {
    await t.test(name, () => {
      const row = [frameId, second[1], second[2], start, finish, update, pts];
      checkFixture(indexText([first, row]), Buffer.concat(units), { error });
    });
  }
});

test("test_pts_must_be_unique_even_when_source_updates_differ", (t) => {
  const { checkFixture } = fixtureCheck(t);
  const units = [INIT, SLICE];
  const rows = [
    [1, 0, INIT.length, 998, 1000, 1000, 0],
    [2, INIT.length, SLICE.length, 1000, 1001, 1001, 0],
  ];
  const metadata = ["example-run", 0, 1_000_000_000_000, 1000];
  checkFixture(indexText(rows, metadata), Buffer.concat(units), { error: "strictly increase" });
});

test("test_index_must_cover_the_fixture_without_holes_or_overlaps", async (t) => {
  const { checkFixture } = fixtureCheck(t);
  const units = [INIT, SLICE];
  const [first, second] = frameRows(units);
  for (const [name, rows, error] of [
    ["no rows", [], "cover the entire fixture"],
    ["partial coverage", [first], "cover the entire fixture"],
    ["starts late", [[first[0], 1, ...first.slice(2)], second], "byte_offset"],
    ["gap", [first, [second[0], second[1] + 1, ...second.slice(2)]], "byte_offset"],
    ["overlap", [first, [second[0], second[1] - 1, ...second.slice(2)]], "byte_offset"],
    ["zero length", [[...first.slice(0, 2), 0, ...first.slice(3)], second], "byte_length"],
    ["past end", [first, [...second.slice(0, 2), second[2] + 1, ...second.slice(3)]], "byte_length"],
    ["overflowing sum", [first, [...second.slice(0, 2), MAX_U64, ...second.slice(3)]], "byte_length"],
    ["split payload", [
      [...first.slice(0, 2), first[2] - 1, ...first.slice(3)],
      [second[0], second[1] - 1, second[2] + 1, ...second.slice(3)],
    ], "no payload bytes"],
    ["split start code", [
      [...first.slice(0, 2), first[2] + 1, ...first.slice(3)],
      [second[0], second[1] + 1, second[2] - 1, ...second.slice(3)],
    ], "begin with an Annex B start code"],
  ]) {
    await t.test(name, () => checkFixture(indexText(rows), Buffer.concat(units), { error }));
  }
});

test("test_initialization_and_nal_envelopes", async (t) => {
  const { checkFixture } = fixtureCheck(t);
  for (const [name, units, error] of [
    ["prefix", [Buffer.concat([Buffer.from([0xff]), INIT])], "begin with an Annex B start code"],
    ["initial non-IDR", [SLICE], "first access unit must contain an IDR"],
    ["no picture", [INIT, Buffer.concat([SPS, PPS])], "must contain a picture slice"],
    ["missing PPS", [Buffer.concat([SPS, IDR])], "requires SPS then PPS"],
    ["missing SPS", [Buffer.concat([PPS, IDR])], "requires SPS then PPS"],
    ["order", [Buffer.concat([PPS, SPS, IDR])], "requires SPS then PPS"],
    ["late PPS", [Buffer.concat([SPS, IDR, PPS])], "requires SPS then PPS"],
    ["no init at later IDR", [INIT, IDR], "requires SPS then PPS"],
    ["mixed slices", [INIT, Buffer.concat([INIT, SLICE])], "mixes IDR and non-IDR"],
    ["start with no header", [Buffer.concat([INIT, Buffer.from([0x00, 0x00, 0x01])])], "has no NAL header"],
    ["empty SPS", [Buffer.concat([SPS.subarray(0, -1), PPS, IDR])], "has no payload bytes"],
    ["empty PPS", [Buffer.concat([SPS, PPS.subarray(0, -1), IDR])], "has no payload bytes"],
    ["empty IDR", [INIT.subarray(0, -1)], "has no payload bytes"],
    ["zero IDR tail", [Buffer.concat([INIT.subarray(0, -1), Buffer.from([0x00, 0x00])])], "has no payload bytes"],
    ["forbidden bit", [Buffer.concat([INIT.subarray(0, -2), Buffer.from([0xe5, 0x80])])],
      "unsupported Annex B NAL header"],
    ["reserved type", [INIT, Buffer.from([0x00, 0x00, 0x01, 0x1f, 0x80])], "unsupported Annex B NAL header"],
  ]) {
    await t.test(name, () => {
      checkFixture(indexText(frameRows(units)), Buffer.concat(units), { error });
    });
  }
});

test("test_fixture_size_limits", (t) => {
  const { checkFixture } = fixtureCheck(t);
  const index = indexText(frameRows([INIT]));
  checkFixture(index, Buffer.alloc(0), { error: "fixture size" });
  const maximum = Buffer.alloc(MAX_FIXTURE_BYTES, 0x80);
  INIT.copy(maximum);
  checkFixture(indexText(frameRows([maximum])), maximum);
  checkFixture(index, Buffer.concat([maximum, Buffer.from([0x80])]), { error: "fixture size" });
  checkFixture("a".repeat(256 * 1024 + 1), INIT, { error: "index size" });
});

test("test_frame_count_limit", (t) => {
  const { checkFixture } = fixtureCheck(t);
  const units = [INIT, ...Array(1199).fill(SLICE)];
  checkFixture(indexText(frameRows(units)), Buffer.concat(units), { frames: 1200 });
  units.push(SLICE);
  checkFixture(indexText(frameRows(units)), Buffer.concat(units), { error: "more than 1200" });
});

test("test_cli_usage_and_file_errors", (t) => {
  const { directory, index, media } = fixtureCheck(t);
  const result = runCli();
  assert.equal(result.status, 2, result.stderr.toString());
  assert.equal(result.stdout.length, 0);
  assert.ok(result.stderr.includes("usage: fixture-check "), result.stderr.toString());
  assertRejection(runCli(index, media), "index path");
  writeFileSync(index, indexText(frameRows([INIT])), "latin1");
  assertRejection(runCli(index, media), "fixture path");
  assertRejection(runCli(directory, media), "index path");
});
