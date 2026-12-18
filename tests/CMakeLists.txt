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

add_executable(stream-replay replay/replay.cpp
    ../prototypes/windows-video/pattern/pattern.cpp)
target_compile_features(stream-replay PRIVATE cxx_std_17)
target_compile_options(stream-replay PRIVATE -O2 -Wall -Wextra -Wpedantic -Werror)
target_include_directories(stream-replay PRIVATE ../prototypes/windows-video)
target_compile_definitions(stream-replay PRIVATE STREAM_IO_DESKTOP_120=1440)
add_test(NAME stream-replay
    COMMAND "${CARGO_EXECUTABLE}" run --quiet --frozen
        --manifest-path "${CMAKE_CURRENT_LIST_DIR}/replay/Cargo.toml"
        -- verify "$<TARGET_FILE:stream-replay>")
