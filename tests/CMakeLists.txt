cmake_minimum_required(VERSION 3.20)
project(stream_io_portable_checks LANGUAGES CXX)

enable_testing()
add_subdirectory("${CMAKE_CURRENT_LIST_DIR}/../native/windows-video" windows-video)

find_program(CARGO_EXECUTABLE NAMES cargo REQUIRED)
add_test(NAME latency-score-test
    COMMAND "${CMAKE_COMMAND}" -E env
        "CARGO_TARGET_DIR=${CMAKE_CURRENT_BINARY_DIR}/cargo"
        "${CARGO_EXECUTABLE}" test --frozen
        --manifest-path "${CMAKE_CURRENT_LIST_DIR}/../tools/latency-score/Cargo.toml")
