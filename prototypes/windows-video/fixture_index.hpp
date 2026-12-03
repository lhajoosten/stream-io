#pragma once

#include <cstddef>
#include <cstdint>
#include <filesystem>
#include <string>
#include <vector>

namespace windows_video {

struct Frame {
    std::uint64_t id;
    std::size_t offset;
    std::size_t length;
    std::uint64_t acquire_start_qpc;
    std::uint64_t acquire_return_qpc;
    std::uint64_t source_update_qpc;
    std::uint64_t pts_100ns;
};

struct Fixture {
    std::string run_id;
    std::uint64_t stream_epoch;
    std::uint64_t qpc_frequency;
    std::uint64_t pattern_start_qpc;
    std::vector<Frame> frames;
    std::vector<char> annex_b;
};

// Returns the validated bytes and index together, or throws std::runtime_error.
Fixture load_fixture(const std::filesystem::path& index_path,
                     const std::filesystem::path& annex_b_path);

// Returns a canonical LF-terminated v1 index for this complete in-memory fixture.
// Validates the rows and media together like load_fixture; throws std::runtime_error
// for invalid data. Does not write files or modify the fixture.
std::string format_fixture_index(const Fixture& fixture);

}  // namespace windows_video
