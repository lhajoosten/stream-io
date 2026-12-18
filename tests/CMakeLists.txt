cmake_minimum_required(VERSION 3.20)
project(stream_io_portable_checks LANGUAGES CXX)

enable_testing()
add_subdirectory("${CMAKE_CURRENT_LIST_DIR}/../native/windows-video" windows-video)

add_executable(host-routing-test ../prototypes/windows-dxgi-capture/test_host_routing.cpp)
add_executable(smoke-phases-test ../apps/laptop/tests/windows-shell/smoke-phases-test.cpp)
foreach(target IN ITEMS host-routing-test smoke-phases-test)
    target_compile_features(${target} PRIVATE cxx_std_17)
    # The shell test runs scenarios inside assertions, including in Release.
    target_compile_options(${target} PRIVATE -O2 -Wall -Wextra -Wpedantic -Werror -UNDEBUG)
    add_test(NAME ${target} COMMAND ${target})
endforeach()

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
