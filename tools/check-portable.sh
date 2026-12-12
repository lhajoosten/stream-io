#!/usr/bin/env bash
# Run only portable checks; this does not prove Windows API or GPU behavior.
set -euo pipefail

root="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)"
build="$(mktemp -d)"
trap 'rm -rf -- "$build"' EXIT
cxx="${CXX:-c++}"
flags=(-std=c++17 -O2 -Wall -Wextra -Wpedantic -Werror)
video="$root/prototypes/windows-video"

printf '\n== Pattern and frame scheduler ==\n'
"$cxx" "${flags[@]}" -c "$video/pattern/pattern.cpp" -o "$build/pattern.o"
"$cxx" "${flags[@]}" "$video/pattern/pattern_test.cpp" "$build/pattern.o" -o "$build/pattern-test"
"$build/pattern-test"

printf '\n== Portable conversion model ==\n'
"$cxx" "${flags[@]}" "$video/conversion/probe_test.cpp" "$build/pattern.o" -o "$build/conversion-test"
"$build/conversion-test"

printf '\n== Synthetic encoder policy ==\n'
"$cxx" "${flags[@]}" "$video/encode/test_encode_policy.cpp" "$build/pattern.o" -o "$build/encode-policy-test"
"$build/encode-policy-test"
"$cxx" "${flags[@]}" -DSTREAM_IO_DESKTOP_1440=1 "$video/encode/test_encode_policy.cpp" \
  "$video/pattern/pattern.cpp" -o "$build/encode-policy-1440-test"
"$build/encode-policy-1440-test"

printf '\n== Fixture index CLI ==\n'
"$cxx" "${flags[@]}" -c "$video/fixture_index.cpp" -o "$build/fixture_index.o"
"$cxx" "${flags[@]}" "$video/main.cpp" "$build/fixture_index.o" -o "$build/fixture-check"
python3 -B "$video/test_fixture_index.py" "$build/fixture-check"

printf '\n== Fixture index writer ==\n'
"$cxx" "${flags[@]}" "$video/test_fixture_writer.cpp" "$build/fixture_index.o" -o "$build/fixture-writer-test"
"$build/fixture-writer-test"

printf '\n== Fixture capture accumulator ==\n'
"$cxx" "${flags[@]}" "$video/test_fixture_accumulator.cpp" \
  "$video/fixture_accumulator.cpp" "$build/fixture_index.o" -o "$build/fixture-accumulator-test"
"$build/fixture-accumulator-test" "$build"

printf '\n== Pre-EOS fixture and phase accounting ==\n'
"$cxx" "${flags[@]}" "$video/decode/test_pre_eos_contract.cpp" \
  "$build/fixture_index.o" -o "$build/pre-eos-contract-test"
"$build/pre-eos-contract-test"

printf '\n== Desktop decode profiles ==\n'
"$cxx" "${flags[@]}" "$video/decode/test_desktop_profile.cpp" -o "$build/desktop-profile-test"
"$build/desktop-profile-test"
"$cxx" "${flags[@]}" -DSTREAM_IO_DESKTOP_1440=1 "$video/decode/test_desktop_profile.cpp" \
  -o "$build/desktop-profile-1440-test"
"$build/desktop-profile-1440-test"

printf '\n== Synthetic GPU presentation pacing ==\n'
"$cxx" "${flags[@]}" "$video/decode/test_gpu_pacing.cpp" -o "$build/gpu-pacing-test"
"$build/gpu-pacing-test"
"$cxx" "${flags[@]}" "$video/decode/test_gpu_statistics.cpp" -o "$build/gpu-statistics-test"
"$build/gpu-statistics-test"

printf '\n== Latency scoring CLI ==\n'
python3 -B "$root/tools/latency-score/test_score.py"

printf '\n== Delivery scoring CLI ==\n'
python3 -B "$root/tools/latency-score/test_delivery.py"

printf '\n== Endurance evidence CLI ==\n'
python3 -B "$root/tools/latency-score/test_endurance.py"

printf '\n== Offline clock calibration CLI ==\n'
python3 -B "$root/tools/latency-score/test_calibrate.py"
