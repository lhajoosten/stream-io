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
"$cxx" "${flags[@]}" "$video/pattern/pattern_test.cpp" "$video/pattern/pattern.cpp" -o "$build/pattern-test"
"$build/pattern-test"

printf '\n== Portable conversion model ==\n'
"$cxx" "${flags[@]}" "$video/conversion/probe_test.cpp" "$video/pattern/pattern.cpp" -o "$build/conversion-test"
"$build/conversion-test"

printf '\n== Fixture index CLI ==\n'
"$cxx" "${flags[@]}" "$video/main.cpp" "$video/fixture_index.cpp" -o "$build/fixture-check"
python3 -B "$video/test_fixture_index.py" "$build/fixture-check"

printf '\n== Fixture index writer ==\n'
"$cxx" "${flags[@]}" "$video/test_fixture_writer.cpp" "$video/fixture_index.cpp" -o "$build/fixture-writer-test"
"$build/fixture-writer-test"

printf '\n== Fixture capture accumulator ==\n'
"$cxx" "${flags[@]}" "$video/test_fixture_accumulator.cpp" \
  "$video/fixture_accumulator.cpp" "$video/fixture_index.cpp" -o "$build/fixture-accumulator-test"
"$build/fixture-accumulator-test" "$build"

printf '\n== Pre-EOS fixture and phase accounting ==\n'
"$cxx" "${flags[@]}" "$video/decode/test_pre_eos_contract.cpp" \
  "$video/fixture_index.cpp" -o "$build/pre-eos-contract-test"
"$build/pre-eos-contract-test"

printf '\n== Latency scoring CLI ==\n'
python3 -B "$root/tools/latency-score/test_score.py"
