# Offline Windows video fixture

`fixture-check` validates a local Annex B byte stream and its frame index before a
future laptop replay opens the decoder. It uses C++17 and the standard library
so the Windows harness can reuse `windows_video::load_fixture` with the same
checks. The function returns the validated byte buffer alongside its rows so a
later decoder can submit the checked ranges without reopening the fixture.

The fixture follows the [Windows video feasibility plan](../../docs/research/001-windows-video-feasibility.md).
The acquisition and frame identifiers follow the [measurement plan](../../docs/measurement/001-capture-to-presentation.md).

## Build and run

From the repository root in Bash on Linux or WSL, with a C++17 compiler and
Rust 1.100.1 for tests.

```sh
src=prototypes/windows-video
build=$(mktemp -d)
c++ -std=c++17 -O2 -Wall -Wextra -Wpedantic -Werror \
  "$src/main.cpp" "$src/fixture_index.cpp" -o "$build/fixture-check"
rustc --edition=2024 --test "$src/test_fixture_index.rs" -o "$build/fixture-index-harness"
STREAM_IO_FIXTURE_CHECK="$build/fixture-check" "$build/fixture-index-harness"
```

Use the same executable for a standalone check. This example authors a
single indexed picture with dummy payloads.

```sh
printf '\000\000\000\001\147\200\000\000\001\150\200\000\000\001\145\200' > "$build/example.h264"
printf '%s\n' \
  'stream-io-fixture-index,1' \
  'run_id,stream_epoch,qpc_frequency,pattern_start_qpc' \
  'example-run,0,10000000,1000' \
  'frame_id,byte_offset,byte_length,acquire_start_qpc,acquire_return_qpc,source_update_qpc,pts_100ns' \
  '1,0,16,998,1003,1000,0' > "$build/example.csv"
"$build/fixture-check" "$build/example.csv" "$build/example.h264"
```

The example prints `ok run_id=example-run stream_epoch=0 frames=1 bytes=16`.
A successful check exits 0 and prints one summary line to stdout. Invalid files
exit 1 and print an error to stderr, with the index line number for row errors.
An incorrect number of arguments exits 2 and prints usage to stderr. Pass paths
to completed regular files and keep both files stable while they are read.

Record the base revision, candidate source bytes, compiler version, the commands
above and the SHA-256 of both handoff files. The source manifest identifies an
uncommitted candidate even when its Git base matches another candidate. Repeat
the build and tests from the same source bytes.

```sh
git rev-parse HEAD
c++ --version
rustc --version
sha256sum -- "$src/README.md" "$src/fixture_index.cpp" "$src/fixture_index.hpp" \
  "$src/main.cpp" "$src/test_fixture_index.rs"
sha256sum -- "$build/example.csv" "$build/example.h264"
```

The implementation was exercised on WSL with GCC 13.3.0 and Rust 1.100.1.
On Windows, run the equivalent commands from an MSVC Developer Command Prompt
at the repository root, with Rust 1.100.1 on `PATH`.

```bat
set "src=%CD%\prototypes\windows-video"
set "build=%TEMP%\stream-io-fixture-check"
mkdir "%build%"
pushd "%build%"
set "STREAM_IO_FIXTURE_CHECK=%build%\fixture-check.exe"
cl /nologo /std:c++17 /EHsc /O2 /W4 /Fe:fixture-check.exe "%src%\main.cpp" "%src%\fixture_index.cpp" && rustc --edition=2024 --test "%src%\test_fixture_index.rs" -o fixture-index-harness.exe && fixture-index-harness.exe
set "STREAM_IO_FIXTURE_CHECK="
popd
```

## Index v1

The first four lines are the version, exact metadata header, one metadata row
and exact frame header shown in the example. There are 1–1,200 frame rows after
the headers. Use ASCII, single commas between fields, and LF or CRLF after each
line including the last. Fields are unquoted and contain no spaces. The index
fits in 256 KiB and the fixture in 32 MiB. All numeric fields use base-10
unsigned 64-bit integers without signs or leading zeroes, except for the
single digit `0`.

| Field | Contract |
| --- | --- |
| `run_id` | Synthetic run identifier made of 1–64 ASCII letters, digits, underscores or hyphens. |
| `stream_epoch` | Run-local stream generation. Use 0 for the first epoch. One file pair covers one run and epoch. |
| `qpc_frequency` | Host `QueryPerformanceFrequency` value in ticks per second. Valid range is 1–1,000,000,000,000. |
| `pattern_start_qpc` | Host QPC tick at synthetic pattern start. It defines the PTS origin. |
| `frame_id` | Positive ID assigned to an acquired image before downstream drops. The stable identity is `(run_id, stream_epoch, frame_id)`. IDs strictly increase. A gap is valid and leaves the omitted IDs absent from this encoded fixture. |
| `byte_offset`, `byte_length` | Zero-based offset and positive byte length of one complete producer-authored access unit. The first offset is 0. Each following offset equals the end of the preceding unit, and the final unit ends at fixture EOF. |
| `acquire_start_qpc`, `acquire_return_qpc` | Raw host QPC ticks immediately before and after the successful image acquisition call. Return is at or after start. Calls are serial within an epoch and a later start is at or after the previous return. |
| `source_update_qpc` | Nonzero raw host DXGI `LastPresentTime`. It must be at or after pattern start, at or before acquire return, and within 20 seconds of pattern start. A buffered update may precede acquire start. Source updates strictly increase. |
| `pts_100ns` | Replay time relative to pattern start in 100 ns units. Use `floor((source_update_qpc - pattern_start_qpc) * 10000000 / qpc_frequency)` with integer arithmetic. PTS strictly increases and can have gaps. |

Raw tick fields fit in a nonnegative signed 64-bit Windows QPC value. The
converter uses quotient and remainder so it can apply the specified floor
without overflowing the intermediate product. This contract keeps only
encoded images. The future producer's acquisition and stage logs account for
timeouts, pointer-only events, coalescing, and acquired IDs dropped before an
access unit is written.

## Fixture structure

Author the fixture as one complete Annex B access unit per index row in
presentation order for the proposed no-reordering experiment. The checker
requires each row to start with a 3- or 4-byte Annex B start code. Within the
row it scans those start codes, checks the header's forbidden bit, and
accepts NAL types 1 and 5–12. NALs need a payload byte after discounting
trailing zero padding, with header-only types 10 and 11 permitted.
Each row must contain type 1 slices or type 5 slices. The first row must
contain type 5 and every row with type 5 must contain SPS (type 7) then PPS
(type 8) before its first type 5 slice. Rows may contain multiple slices of
the same type.

Range validation proves complete byte coverage of the authored ranges.
The NAL checks cover envelopes, type markers and initialization order.
The producer must establish picture boundaries and valid payloads.
H.264 syntax, parameter-set references and decodability require codec-level
verification. Tests use authored marker bytes and exercise file validation
through the CLI. The package consists of portable C++ source and Python tests.
Native execution, capture, decode, presentation and GPU engine evidence remain
open.

## Authoring a fixture

The capture prototype can populate an in-memory `windows_video::Fixture` with
the actual acquisition timestamps, complete encoded access units, and their
rows. `format_fixture_index(fixture)` returns a canonical ASCII v1 index using
LF terminators, and rejects invalid metadata, timing, media framing or byte
coverage using the same validators as `load_fixture`. It does not derive PTS
or frame IDs, modify the payload, or open any files. A caller must write the
returned index in binary mode and pair it with the unchanged Annex B bytes;
it owns incomplete-output cleanup and publication of the pair. The existing
six-frame decoder smoke still accepts only its pinned input.

Build and run the producer tests from the same directory and with the same
`src` and `build` above:

```sh
c++ -std=c++17 -O2 -Wall -Wextra -Wpedantic -Werror \
  "$src/test_fixture_writer.cpp" "$src/fixture_index.cpp" -o "$build/fixture-writer-test"
"$build/fixture-writer-test"
```

These tests verify canonical index bytes, exact 64-bit IDs, the supported
timestamp and byte layout, and rejection of malformed synthetic inputs.
They do not establish decodability or native capture.

## Next Windows increment

Pin a Windows compiler, SDK and NVENC header/API compatible with the
target driver and applicable component terms. Qualify the native builder,
adapter/output selection and basic media API startup before adding capture.
Then implement the synthetic pattern and same-adapter DXGI/D3D11 to NVENC
fixture writer on the host.
Preserve the raw acquisition and source ticks and validate the resulting
pair through `load_fixture`. Record the actual builder, artifact hashes
and commands. The later laptop increment can feed one checked range and
its indexed PTS per decoder sample.

Before any physical capture, complete the T004 S1-F1 procedure. Use an
owner-confirmed dedicated clean output and start from the local console.
Stop and quarantine the whole run on coverage loss, capture loss or
uncertain content. Verify pattern-only content across the saved fixture
locally before transfer or replay on another device. Record the operator's
release check, then compare both file hashes at handoff.
