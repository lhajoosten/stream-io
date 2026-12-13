# Offline 60-picture synthetic H.264 fixture

This fixture is for the opt-in [pre-EOS Media Foundation experiment](../decode/README.md#opt-in-pre-eos-60-picture-experiment).
Only the exact independently pinned output bytes are accepted by that mode.
This generator makes no native decode, GPU, presentation, or real-time
delivery claim. There is no transport and no desktop or camera capture.

The emitter pipes the existing 1920×1080 C++ PatternFrame color bars and
moving counter (ticks 0 through 59) directly into FFmpeg. It never writes
raw pixels to disk. A fixed, single-thread libx264 command produces exactly
60 complete Annex B access units at 60 Hz: H.264 Main Level 4.2, limited
range BT.709, 8-bit 4:2:0, no B frames, one initial IDR with SPS/PPS, and
all other pictures P. The compressed output is capped at 32 MiB. The
existing [v1 fixture reader](../README.md) is authoritative for byte
coverage and NAL envelopes. The CSV's nominal QPC ticks are **synthetic**
(frequency 60, origin 1, timestamps equal to the nominal tick); PTS is
`floor(tick * 10_000_000 / 60)`, not a measurement.

## Build, generate, and verify

Use Bash, little-endian x86-64 or ARM64, a C++17 compiler, Rust 1.100.1, and a
locally installed FFmpeg/FFprobe pair with libx264 and the trace_headers bitstream filter. Run from repository root:

```sh
src=prototypes/windows-video
build=$(mktemp -d)
c++ -std=c++17 -O2 -Wall -Wextra -Wpedantic -Werror \
  "$src/fixture-gen/pattern_bgrx.cpp" "$src/pattern/pattern.cpp" -o "$build/pattern-bgrx"
c++ -std=c++17 -O2 -Wall -Wextra -Wpedantic -Werror \
  "$src/main.cpp" "$src/fixture_index.cpp" -o "$build/fixture-check"
cargo +1.100.1 test --locked --manifest-path "$src/fixture-gen/Cargo.toml" --target-dir "$build/target"
cargo +1.100.1 build --locked --manifest-path "$src/fixture-gen/Cargo.toml" --target-dir "$build/target"
fixture="$build/target/debug/stream-io-fixture"
"$fixture" generate "$build/first" \
  --pattern-emitter "$build/pattern-bgrx" --fixture-check "$build/fixture-check"
"$fixture" verify "$build/first" \
  --fixture-check "$build/fixture-check"
"$fixture" generate "$build/second" \
  --pattern-emitter "$build/pattern-bgrx" --fixture-check "$build/fixture-check"
for file in synthetic-60.h264 synthetic-60.csv manifest.json; do
  cmp "$build/first/$file" "$build/second/$file" || exit 1
done
```

The optional `--ffmpeg` and `--ffprobe` arguments select specific executable
paths. Compare byte identity only on the same toolchain, versions, linked
libraries, CPU architecture and pattern build. There is no promise that
two FFmpeg/libx264 builds produce identical bitstreams. The manifest records
generator executable fingerprints and version outputs alongside the pair's
SHA-256 and sizes; verify checks the data and the stated fixture contract,
not authenticity of a manifest from someone else.

Generation stages the three output files and publishes the manifest last as
the completion marker. The destination must be new; nothing is overwritten.
Verification checks pair fingerprints, regenerates the canonical CSV from
bounded FFprobe packet metadata, checks the exact stream properties, counts
and picture types of decoded frames, checks the progressive 60 Hz SPS VUI rather
than an inferred raw stream frame rate, runs the software H.264 decoder with
FFmpeg `-xerror` to a null sink, and invokes `fixture-check`. Codec output is
not written. Keep the fixture outside the source tree; no generated media or
tool binaries are checked in.

## Optional 1440p60 software profile

Use the same compiled emitter and v1 checker from the recipe above. This
profile scales the **synthetic** 1920×1080 input to 2560×1440, so it tests
coded geometry, not the detail of a native 1440p capture. Use new output
directories and opt in on **every** generation and verification command:

```sh
"$fixture" generate "$build/qhd-first" \
  --profile 1440p60 --pattern-emitter "$build/pattern-bgrx" --fixture-check "$build/fixture-check"
"$fixture" verify "$build/qhd-first" \
  --profile 1440p60 --fixture-check "$build/fixture-check"
"$fixture" generate "$build/qhd-second" \
  --profile 1440p60 --pattern-emitter "$build/pattern-bgrx" --fixture-check "$build/fixture-check"
for file in synthetic-1440p60.h264 synthetic-1440p60.csv manifest.json; do
  cmp "$build/qhd-first/$file" "$build/qhd-second/$file" || exit 1
done
```

The profile requires H.264 Main Level 5.1, 2560×1440 coded and visible
without SPS cropping, and 60 progressive pictures at 60 Hz. It retains
limited BT.709, 8-bit 4:2:0 and the same one-IDR/no-B-frame contract. It
runs the strict full software decode to a null sink and v1 index checker.
It uses a distinct manifest schema, file names and v1 run ID; neither
profile verifies the other profile's bundle. The default CLI and the
native 1080p pins are unchanged. Do not feed this fixture into the native
decoder. No device, hardware decode, presentation, or LAN claim follows.
