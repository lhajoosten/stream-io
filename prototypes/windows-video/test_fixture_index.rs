use std::env;
use std::fmt::Write as _;
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::process::{self, Child, Command, ExitStatus, Output, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::thread;
use std::time::{Duration, Instant};

const VERSION: &str = "stream-io-fixture-index,1";
const METADATA_HEADER: &str = "run_id,stream_epoch,qpc_frequency,pattern_start_qpc";
const FRAME_HEADER: &str = concat!(
    "frame_id,byte_offset,byte_length,acquire_start_qpc,acquire_return_qpc,",
    "source_update_qpc,pts_100ns",
);
const METADATA: &str = "example-run,0,10000000,1000";
const PATTERN_START_QPC: u64 = 1000;
const MAX_FIXTURE_BYTES: usize = 32 * 1024 * 1024;
const MAX_QPC: u64 = i64::MAX as u64;
const CLI_DEADLINE: Duration = Duration::from_secs(10);
const CLI_POLL_INTERVAL: Duration = Duration::from_millis(5);
const MAX_CAPTURE_BYTES: u64 = 1024 * 1024;

// These are authored NAL envelope markers and dummy payload bytes.
const SPS: &[u8] = b"\x00\x00\x00\x01\x67\x80";
const PPS: &[u8] = b"\x00\x00\x01\x68\x80";
const IDR: &[u8] = b"\x00\x00\x01\x65\x80";
const SLICE: &[u8] = b"\x00\x00\x01\x41\x80";
const INIT: &[u8] = b"\x00\x00\x00\x01\x67\x80\x00\x00\x01\x68\x80\x00\x00\x01\x65\x80";

type FrameRow = [u64; 7];

fn index_bytes(rows: &[FrameRow], metadata: &str, newline: &str) -> Vec<u8> {
    let mut index = [VERSION, METADATA_HEADER, metadata, FRAME_HEADER, ""].join(newline);
    for [id, offset, length, start, finish, update, pts] in rows {
        write!(
            index,
            "{id},{offset},{length},{start},{finish},{update},{pts}{newline}"
        )
        .unwrap();
    }
    index.into_bytes()
}

fn default_index(rows: &[FrameRow]) -> Vec<u8> {
    index_bytes(rows, METADATA, "\n")
}

fn frame_rows(units: &[&[u8]]) -> Vec<FrameRow> {
    let mut offset = 0;
    units
        .iter()
        .enumerate()
        .map(|(number, unit)| {
            let frame_id = 1 + 2 * number as u64;
            let pts = 166_667 * number as u64;
            let update = PATTERN_START_QPC + pts;
            // A buffered update may precede the acquisition call.
            let start = if number % 2 == 0 {
                update - 2
            } else {
                update + 2
            };
            let length = unit.len() as u64;
            let row = [frame_id, offset, length, start, update + 3, update, pts];
            offset += length;
            row
        })
        .collect()
}

struct ScratchDirectory(PathBuf);

impl ScratchDirectory {
    fn new() -> io::Result<Self> {
        static NEXT_ID: AtomicU64 = AtomicU64::new(0);
        let parent = env::temp_dir();
        loop {
            let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
            let path = parent.join(format!("stream-io-fixture-index-{}-{id}", process::id()));
            match fs::create_dir(&path) {
                Ok(()) => return Ok(Self(path)),
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
                Err(error) => return Err(error),
            }
        }
    }
}

impl Drop for ScratchDirectory {
    fn drop(&mut self) {
        if let Err(error) = fs::remove_dir_all(&self.0) {
            let message = format!("remove scratch directory {}: {error}", self.0.display());
            if thread::panicking() {
                eprintln!("{message}");
            } else {
                panic!("{message}");
            }
        }
    }
}

fn wait_until_deadline(child: &mut Child) -> io::Result<ExitStatus> {
    let deadline = Instant::now() + CLI_DEADLINE;
    loop {
        if let Some(status) = child.try_wait()? {
            return Ok(status);
        }
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return Err(io::Error::new(
                io::ErrorKind::TimedOut,
                "fixture-check exceeded its 10-second deadline",
            ));
        }
        thread::sleep(remaining.min(CLI_POLL_INTERVAL));
    }
}

fn read_capture(path: &Path) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    File::open(path)?
        .take(MAX_CAPTURE_BYTES + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_CAPTURE_BYTES {
        return Err(io::Error::other("fixture-check output exceeded 1 MiB"));
    }
    Ok(bytes)
}

struct FixtureCheck {
    binary: PathBuf,
    index: PathBuf,
    media: PathBuf,
    scratch: ScratchDirectory,
}

impl FixtureCheck {
    fn new() -> Self {
        let binary = env::var_os("STREAM_IO_FIXTURE_CHECK")
            .expect("set STREAM_IO_FIXTURE_CHECK to the fixture-check executable path");
        let binary =
            std::path::absolute(binary).expect("resolve the fixture-check executable path");
        let scratch = ScratchDirectory::new().expect("create fixture scratch directory");
        let index = scratch.0.join("fixture index.csv");
        let media = scratch.0.join("fixture data.h264");
        Self {
            binary,
            index,
            media,
            scratch,
        }
    }

    fn run_cli(&self, args: &[&Path]) -> io::Result<Output> {
        // File captures let the child write output during polling without blocking on pipes.
        let stdout = self.scratch.0.join("stdout");
        let stderr = self.scratch.0.join("stderr");
        let mut child = Command::new(&self.binary)
            .args(args)
            .stdin(Stdio::null())
            .stdout(File::create(&stdout)?)
            .stderr(File::create(&stderr)?)
            .spawn()?;
        let status = match wait_until_deadline(&mut child) {
            Ok(status) => status,
            Err(error) => {
                if let Err(kill_error) = child.kill() {
                    // The child can exit between polling and killing, especially on Windows.
                    if child.try_wait()?.is_none() {
                        return Err(io::Error::other(format!(
                            "{error}; terminate child: {kill_error}"
                        )));
                    }
                }
                child.wait()?;
                return Err(error);
            }
        };
        Ok(Output {
            status,
            stdout: read_capture(&stdout)?,
            stderr: read_capture(&stderr)?,
        })
    }

    fn invoke(&self, case: &str, args: &[&Path]) -> Output {
        self.run_cli(args).unwrap_or_else(|error| {
            panic!("{case}: run {}: {error}", self.binary.display());
        })
    }

    fn check_fixture(&self, case: &str, index: &[u8], media: &[u8], expected: Expected<'_>) {
        fs::write(&self.index, index).expect("write fixture index");
        fs::write(&self.media, media).expect("write fixture data");
        let result = self.invoke(case, &[&self.index, &self.media]);
        match expected {
            Expected::Success {
                run_id,
                epoch,
                frames,
            } => {
                assert_status(case, &result, 0);
                assert!(result.stderr.is_empty(), "{case}: expected empty stderr");
                let expected = format!(
                    "ok run_id={run_id} stream_epoch={epoch} frames={frames} bytes={}",
                    media.len()
                );
                assert_eq!(
                    result.stdout.trim_ascii(),
                    expected.as_bytes(),
                    "{case}: stdout: {}",
                    String::from_utf8_lossy(&result.stdout)
                );
            }
            Expected::Rejection(error) => assert_rejection(case, &result, error),
        }
    }
}

enum Expected<'a> {
    Success {
        run_id: &'a str,
        epoch: u64,
        frames: usize,
    },
    Rejection(&'a str),
}

const SUCCESS: Expected<'_> = Expected::Success {
    run_id: "example-run",
    epoch: 0,
    frames: 1,
};

fn assert_status(case: &str, result: &Output, code: i32) {
    assert_eq!(
        result.status.code(),
        Some(code),
        "{case}: stdout={:?}, stderr={:?}",
        String::from_utf8_lossy(&result.stdout),
        String::from_utf8_lossy(&result.stderr),
    );
}

fn assert_rejection(case: &str, result: &Output, error: &str) {
    assert_status(case, result, 1);
    assert!(result.stdout.is_empty(), "{case}: expected empty stdout");
    let stderr = String::from_utf8_lossy(&result.stderr);
    assert!(result.stderr.starts_with(b"error: "), "{case}: {stderr}");
    assert!(
        stderr.contains(error),
        "{case}: expected {error:?}, got {stderr:?}"
    );
}

#[test]
fn test_ordered_frames_with_omitted_ids_and_pacing_gaps() {
    let fixture = FixtureCheck::new();
    let later_idr = [INIT, IDR].concat();
    let units = [INIT, SLICE, later_idr.as_slice()];
    let mut rows = frame_rows(&units);
    rows[2] = [
        9, rows[2][1], rows[2][2], 501_001, 501_003, 501_000, 500_000,
    ];
    for (name, newline) in [("LF", "\n"), ("CRLF", "\r\n")] {
        fixture.check_fixture(
            name,
            &index_bytes(&rows, "test_2,7,10000000,1000", newline),
            &units.concat(),
            Expected::Success {
                run_id: "test_2",
                epoch: 7,
                frames: 3,
            },
        );
    }
}

#[test]
fn test_exact_timestamp_conversion_at_bounds() {
    let fixture = FixtureCheck::new();
    for (frequency, delta, pts) in [
        (3_u64, 2, 6_666_666),
        (1_000_000_000_000, 999_999_999_999, 9_999_999),
        (10_000_000, 200_000_000, 200_000_000),
    ] {
        let origin = MAX_QPC - delta;
        let metadata = format!("example-run,0,{frequency},{origin}");
        let rows = [[
            u64::MAX,
            0,
            INIT.len() as u64,
            MAX_QPC - 1,
            MAX_QPC,
            MAX_QPC,
            pts,
        ]];
        fixture.check_fixture(
            &format!("frequency={frequency} delta={delta}"),
            &index_bytes(&rows, &metadata, "\n"),
            INIT,
            SUCCESS,
        );
    }
}

#[test]
fn test_bad_index_encoding_and_shape() {
    let fixture = FixtureCheck::new();
    let ascii = default_index(&frame_rows(&[INIT]));
    let index = std::str::from_utf8(&ascii).unwrap();
    let bom = [b"\xef\xbb\xbf", &ascii[..]].concat();
    let blank_row = format!("{index}\n");
    for (case, malformed, error) in [
        ("empty", b"".as_slice(), "index size"),
        ("bom", bom.as_slice(), "index line 1"),
        ("blank row", blank_row.as_bytes(), "index line 6"),
        (
            "unterminated",
            &ascii[..ascii.len() - 1],
            "expected a line ending",
        ),
    ] {
        fixture.check_fixture(case, malformed, INIT, Expected::Rejection(error));
    }

    let last_fields = ",1000,0\n";
    for (case, original, replacement, error) in [
        (
            "version",
            VERSION,
            "stream-io-fixture-index,2",
            "index line 1",
        ),
        (
            "metadata header",
            METADATA_HEADER,
            "metadata",
            "index line 2",
        ),
        ("frame header", FRAME_HEADER, "fields", "index line 4"),
        ("missing field", last_fields, ",1000\n", "7 comma-separated"),
        (
            "extra field",
            last_fields,
            ",1000,0,9\n",
            "7 comma-separated",
        ),
        ("spaces", last_fields, ", 1000,0\n", "canonical uint64"),
        ("sign", last_fields, ",1000,-0\n", "canonical uint64"),
        (
            "leading zero",
            last_fields,
            ",1000,00\n",
            "canonical uint64",
        ),
        ("nonnumeric", last_fields, ",1000,1e2\n", "canonical uint64"),
        ("NUL", last_fields, ",1000,0\0\n", "canonical uint64"),
        (
            "overflow",
            last_fields,
            ",1000,18446744073709551616\n",
            "canonical uint64",
        ),
    ] {
        let malformed = index.replace(original, replacement);
        fixture.check_fixture(case, malformed.as_bytes(), INIT, Expected::Rejection(error));
    }
}

#[test]
fn test_invalid_metadata() {
    let fixture = FixtureCheck::new();
    let long_id = format!("{},0,10000000,1000", "x".repeat(65));
    let signed_qpc_overflow = format!("example-run,0,10000000,{}", MAX_QPC + 1);
    let rows = frame_rows(&[INIT]);
    for (metadata, error) in [
        (",0,10000000,1000", "run_id"),
        (&long_id, "run_id"),
        ("\"example-run\",0,10000000,1000", "run_id"),
        ("example-run,-1,10000000,1000", "stream_epoch"),
        ("example-run,0,0,1000", "invalid QPC"),
        ("example-run,0,1000000000001,1000", "invalid QPC"),
        (&signed_qpc_overflow, "invalid QPC"),
    ] {
        fixture.check_fixture(
            metadata,
            &index_bytes(&rows, metadata, "\n"),
            INIT,
            Expected::Rejection(error),
        );
    }
}

#[test]
fn test_invalid_ids_acquisitions_and_timestamps() {
    let fixture = FixtureCheck::new();
    let units = [INIT, SLICE];
    let [first, second]: [FrameRow; 2] = frame_rows(&units).try_into().unwrap();
    let [_, offset, length, start, finish, update, pts] = second;
    let times = [start, finish, update, pts];
    let media = units.concat();
    let invalid = "invalid acquisition";
    for (case, frame_id, [start, finish, update, pts], error) in [
        ("zero ID", 0, times, "frame_id"),
        ("duplicate ID", first[0], times, "strictly increase"),
        ("reversed call", 3, [1200, 1100, 1100, 100], invalid),
        ("overlap", 3, [1002, 1100, 1100, 100], "cannot overlap"),
        ("update after return", 3, [1101, 1102, 1103, 103], invalid),
        ("source before origin", 3, [1101, 1102, 999, 0], invalid),
        ("pointer only", 3, [1101, 1102, 0, 0], invalid),
        (
            "signed QPC overflow",
            3,
            [1101, MAX_QPC + 1, 1100, 100],
            invalid,
        ),
        (
            "duplicate source and PTS",
            3,
            [1101, 1102, 1000, 0],
            "strictly increase",
        ),
        (
            "wrong PTS",
            3,
            [1101, 1102, 1102, 101],
            "must equal the QPC-derived",
        ),
        (
            "source beyond window",
            3,
            [200_001_002, 200_001_004, 200_001_001, 200_000_001],
            "beyond the 20-second",
        ),
    ] {
        let row = [frame_id, offset, length, start, finish, update, pts];
        fixture.check_fixture(
            case,
            &default_index(&[first, row]),
            &media,
            Expected::Rejection(error),
        );
    }
}

#[test]
fn test_pts_must_be_unique_even_when_source_updates_differ() {
    let fixture = FixtureCheck::new();
    let units = [INIT, SLICE];
    let rows = [
        [1, 0, INIT.len() as u64, 998, 1000, 1000, 0],
        [
            2,
            INIT.len() as u64,
            SLICE.len() as u64,
            1000,
            1001,
            1001,
            0,
        ],
    ];
    fixture.check_fixture(
        "duplicate PTS",
        &index_bytes(&rows, "example-run,0,1000000000000,1000", "\n"),
        &units.concat(),
        Expected::Rejection("strictly increase"),
    );
}

#[test]
fn test_index_must_cover_the_fixture_without_holes_or_overlaps() {
    let fixture = FixtureCheck::new();
    let units = [INIT, SLICE];
    let [first, second]: [FrameRow; 2] = frame_rows(&units).try_into().unwrap();
    let offset = second[1];
    let first_length = first[2];
    let second_length = second[2];
    let media = units.concat();

    let with_range = |mut row: FrameRow, offset, length| {
        row[1] = offset;
        row[2] = length;
        row
    };
    let cases: [(&str, &[FrameRow], &str); 10] = [
        ("no rows", &[], "cover the entire fixture"),
        ("partial coverage", &[first], "cover the entire fixture"),
        (
            "starts late",
            &[with_range(first, 1, first_length), second],
            "byte_offset",
        ),
        (
            "gap",
            &[first, with_range(second, offset + 1, second_length)],
            "byte_offset",
        ),
        (
            "overlap",
            &[first, with_range(second, offset - 1, second_length)],
            "byte_offset",
        ),
        (
            "zero length",
            &[with_range(first, 0, 0), second],
            "byte_length",
        ),
        (
            "past end",
            &[first, with_range(second, offset, second_length + 1)],
            "byte_length",
        ),
        (
            "overflowing sum",
            &[first, with_range(second, offset, u64::MAX)],
            "byte_length",
        ),
        (
            "split payload",
            &[
                with_range(first, 0, first_length - 1),
                with_range(second, offset - 1, second_length + 1),
            ],
            "no payload bytes",
        ),
        (
            "split start code",
            &[
                with_range(first, 0, first_length + 1),
                with_range(second, offset + 1, second_length - 1),
            ],
            "begin with an Annex B start code",
        ),
    ];
    for (case, rows, error) in cases {
        fixture.check_fixture(
            case,
            &default_index(rows),
            &media,
            Expected::Rejection(error),
        );
    }
}

#[test]
fn test_initialization_and_nal_envelopes() {
    let fixture = FixtureCheck::new();
    let sps_pps = "requires SPS then PPS";
    let empty_payload = "has no payload bytes";
    let unsupported_header = "unsupported Annex B NAL header";
    let sps_no_payload = &SPS[..SPS.len() - 1];
    let pps_no_payload = &PPS[..PPS.len() - 1];
    let init_without_idr_payload = &INIT[..INIT.len() - 1];
    let init_without_idr_header_or_payload = &INIT[..INIT.len() - 2];
    let cases: [(&str, &[&[u8]], &str); 16] = [
        (
            "prefix",
            &[&[b"\xff", INIT].concat()],
            "begin with an Annex B start code",
        ),
        (
            "initial non-IDR",
            &[SLICE],
            "first access unit must contain an IDR",
        ),
        (
            "no picture",
            &[INIT, &[SPS, PPS].concat()],
            "must contain a picture slice",
        ),
        ("missing PPS", &[&[SPS, IDR].concat()], sps_pps),
        ("missing SPS", &[&[PPS, IDR].concat()], sps_pps),
        ("order", &[&[PPS, SPS, IDR].concat()], sps_pps),
        ("late PPS", &[&[SPS, IDR, PPS].concat()], sps_pps),
        ("no init at later IDR", &[INIT, IDR], sps_pps),
        (
            "mixed slices",
            &[INIT, &[INIT, SLICE].concat()],
            "mixes IDR and non-IDR",
        ),
        (
            "start with no header",
            &[&[INIT, b"\x00\x00\x01"].concat()],
            "has no NAL header",
        ),
        (
            "empty SPS",
            &[&[sps_no_payload, PPS, IDR].concat()],
            empty_payload,
        ),
        (
            "empty PPS",
            &[&[SPS, pps_no_payload, IDR].concat()],
            empty_payload,
        ),
        ("empty IDR", &[init_without_idr_payload], empty_payload),
        (
            "zero IDR tail",
            &[&[init_without_idr_payload, b"\x00\x00"].concat()],
            empty_payload,
        ),
        (
            "forbidden bit",
            &[&[init_without_idr_header_or_payload, b"\xe5\x80"].concat()],
            unsupported_header,
        ),
        (
            "reserved type",
            &[INIT, b"\x00\x00\x01\x1f\x80"],
            unsupported_header,
        ),
    ];
    for (case, units, error) in cases {
        fixture.check_fixture(
            case,
            &default_index(&frame_rows(units)),
            &units.concat(),
            Expected::Rejection(error),
        );
    }
}

#[test]
fn test_fixture_size_limits() {
    let fixture = FixtureCheck::new();
    let index = default_index(&frame_rows(&[INIT]));
    fixture.check_fixture(
        "empty fixture",
        &index,
        b"",
        Expected::Rejection("fixture size"),
    );

    let mut maximum = vec![0x80; MAX_FIXTURE_BYTES];
    maximum[..INIT.len()].copy_from_slice(INIT);
    fixture.check_fixture(
        "maximum size",
        &default_index(&frame_rows(&[&maximum])),
        &maximum,
        SUCCESS,
    );
    maximum.push(0x80);
    fixture.check_fixture(
        "oversized fixture",
        &index,
        &maximum,
        Expected::Rejection("fixture size"),
    );
    fixture.check_fixture(
        "oversized index",
        &vec![b'a'; 256 * 1024 + 1],
        INIT,
        Expected::Rejection("index size"),
    );
}

#[test]
fn test_frame_count_limit() {
    let fixture = FixtureCheck::new();
    let mut units = vec![SLICE; 1200];
    units[0] = INIT;
    fixture.check_fixture(
        "maximum frame count",
        &default_index(&frame_rows(&units)),
        &units.concat(),
        Expected::Success {
            run_id: "example-run",
            epoch: 0,
            frames: 1200,
        },
    );
    units.push(SLICE);
    fixture.check_fixture(
        "excess frame count",
        &default_index(&frame_rows(&units)),
        &units.concat(),
        Expected::Rejection("more than 1200"),
    );
}

#[test]
fn test_cli_usage_and_file_errors() {
    let fixture = FixtureCheck::new();
    let result = fixture.invoke("usage", &[]);
    assert_status("usage", &result, 2);
    assert!(result.stdout.is_empty(), "usage: expected empty stdout");
    let stderr = String::from_utf8_lossy(&result.stderr);
    assert!(stderr.contains("usage: fixture-check "), "usage: {stderr}");

    let paths = [fixture.index.as_path(), fixture.media.as_path()];
    assert_rejection(
        "missing index",
        &fixture.invoke("missing index", &paths),
        "index path",
    );
    fs::write(&fixture.index, default_index(&frame_rows(&[INIT]))).expect("write fixture index");
    assert_rejection(
        "missing fixture",
        &fixture.invoke("missing fixture", &paths),
        "fixture path",
    );
    assert_rejection(
        "directory index",
        &fixture.invoke("directory index", &[&fixture.scratch.0, &fixture.media]),
        "index path",
    );
}
