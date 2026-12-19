cmake_minimum_required(VERSION 3.20)
project(stream_io_portable_video LANGUAGES CXX)

set(CMAKE_CXX_STANDARD 17)
set(CMAKE_CXX_STANDARD_REQUIRED ON)
set(CMAKE_CXX_EXTENSIONS OFF)
# These tests use assert even when configured with a release build type.
add_compile_options(-O2 -Wall -Wextra -Wpedantic -Werror -UNDEBUG)

enable_testing()
find_program(RUSTC_EXECUTABLE NAMES rustc REQUIRED)

set(video "${CMAKE_CURRENT_SOURCE_DIR}/../../prototypes/windows-video")

function(add_portable_test name source)
    add_executable(${name} "${video}/${source}")
    add_test(NAME ${name} COMMAND ${name})
endfunction()

add_library(pattern OBJECT "${video}/pattern/pattern.cpp")
add_portable_test(pattern-test pattern/pattern_test.cpp)
target_link_libraries(pattern-test PRIVATE pattern)
add_portable_test(conversion-test conversion/probe_test.cpp)
target_link_libraries(conversion-test PRIVATE pattern)

add_portable_test(encode-policy-test encode/test_encode_policy.cpp)
target_link_libraries(encode-policy-test PRIVATE pattern)
add_portable_test(encode-policy-1440-test encode/test_encode_policy.cpp)
target_sources(encode-policy-1440-test PRIVATE "${video}/pattern/pattern.cpp")
target_compile_definitions(encode-policy-1440-test PRIVATE STREAM_IO_DESKTOP_1440=1)

add_library(fixture-index OBJECT "${video}/fixture_index.cpp")
add_executable(fixture-check "${video}/main.cpp")
target_link_libraries(fixture-check PRIVATE fixture-index)
set(fixture_index_harness "${CMAKE_CURRENT_BINARY_DIR}/fixture-index-harness${CMAKE_EXECUTABLE_SUFFIX}")
add_custom_command(
    OUTPUT "${fixture_index_harness}"
    COMMAND "${RUSTC_EXECUTABLE}" --edition=2024 -D warnings --test
        "${video}/test_fixture_index.rs" -o "${fixture_index_harness}"
    DEPENDS "${video}/test_fixture_index.rs"
    VERBATIM)
add_custom_target(fixture-index-harness-build ALL DEPENDS "${fixture_index_harness}")
add_dependencies(fixture-index-harness-build fixture-check)
add_test(NAME fixture-index-test
    COMMAND "${CMAKE_COMMAND}" -E env
        "STREAM_IO_FIXTURE_CHECK=$<TARGET_FILE:fixture-check>" "${fixture_index_harness}")

add_portable_test(fixture-writer-test test_fixture_writer.cpp)
target_link_libraries(fixture-writer-test PRIVATE fixture-index)
add_executable(fixture-accumulator-test
    "${video}/test_fixture_accumulator.cpp"
    "${video}/fixture_accumulator.cpp")
target_link_libraries(fixture-accumulator-test PRIVATE fixture-index)
add_test(NAME fixture-accumulator-test COMMAND fixture-accumulator-test)

add_portable_test(pre-eos-contract-test decode/test_pre_eos_contract.cpp)
target_link_libraries(pre-eos-contract-test PRIVATE fixture-index)

add_portable_test(desktop-profile-test decode/test_desktop_profile.cpp)
add_portable_test(desktop-profile-1440-test decode/test_desktop_profile.cpp)
target_compile_definitions(desktop-profile-1440-test PRIVATE STREAM_IO_DESKTOP_1440=1)

foreach(height IN ITEMS 1440 1600 1800)
    set(encoder encode-policy-${height}-120-test)
    set(decoder desktop-profile-${height}-120-test)
    add_portable_test(${encoder} encode/test_encode_policy.cpp)
    target_sources(${encoder} PRIVATE "${video}/pattern/pattern.cpp")
    add_portable_test(${decoder} decode/test_desktop_profile.cpp)
    foreach(target IN ITEMS ${encoder} ${decoder})
        target_compile_definitions(${target} PRIVATE STREAM_IO_DESKTOP_120=${height})
    endforeach()
endforeach()

add_portable_test(gpu-pacing-test decode/test_gpu_pacing.cpp)
add_portable_test(gpu-statistics-test decode/test_gpu_statistics.cpp)
add_portable_test(nv12-reference-test present/test_nv12_reference.cpp)
add_portable_test(presentation-bridge-test decode/test_presentation_bridge.cpp)

# Both tests consume the same fixed byte examples as the Rust stream reader.
foreach(rate IN ITEMS 60 120)
    set(target live-framing-${rate}-test)
    add_portable_test(${target} encode/test_live_framing.cpp)
    target_compile_definitions(${target} PRIVATE
        LIVE_FRAMING_FIXTURE="${CMAKE_CURRENT_SOURCE_DIR}/../../tests/fixtures/live-framing.hex")
    if(rate EQUAL 120)
        target_compile_definitions(${target} PRIVATE STREAM_IO_DESKTOP_120=1440)
    endif()
endforeach()
