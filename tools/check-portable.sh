#!/usr/bin/env bash
# Run only portable checks; this does not prove Windows API or GPU behavior.
set -euo pipefail

root="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)"
build="$(mktemp -d)"
trap 'rm -rf -- "$build"' EXIT
cxx="${CXX:-c++}"
if [[ "$cxx" == */* && "$cxx" != /* ]]; then
  cxx="$PWD/$cxx"
fi

printf '\n== Portable video checks ==\n'
cmake -S "$root/native/windows-video" -B "$build" -DCMAKE_CXX_COMPILER="$cxx"
cmake --build "$build" --config Release
ctest --test-dir "$build" --build-config Release --output-on-failure

printf '\n== Latency scoring CLI ==\n'
python3 -B "$root/tools/latency-score/test_score.py"

printf '\n== Delivery scoring CLI ==\n'
python3 -B "$root/tools/latency-score/test_delivery.py"

printf '\n== Endurance evidence CLI ==\n'
python3 -B "$root/tools/latency-score/test_endurance.py"

printf '\n== Offline clock calibration CLI ==\n'
python3 -B "$root/tools/latency-score/test_calibrate.py"
