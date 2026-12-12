#pragma once

#include "fixture.hpp"
#include "pre_eos_contract.hpp"

#include <utility>

namespace windows_video::decode_fixture {

// Independently regenerated and verified from the dedicated offline fixture.
inline constexpr std::size_t pre_eos_index_size = 1926;
inline constexpr std::size_t pre_eos_stream_size = 21243;
inline constexpr char pre_eos_index_sha[] =
    "d3438b28895849976e046f82c4798d1d40931562b10a3bc22637061299d40419";
inline constexpr char pre_eos_stream_sha[] =
    "b554078b735527a66890672ec2c45586e2554646051d1698ccd8945099d7864a";

struct PreEosInput {
    std::vector<char> annex_b;
    std::array<Sample, pre_eos_frame_count> entries{};
};

inline PreEosInput verify_pre_eos(std::array<BYTE, pre_eos_index_size>& index,
                                 std::array<BYTE, pre_eos_stream_size>& stream) {
    const Sha256 hash;
    if (!hash.matches(index, pre_eos_index_sha)) {
        throw Failure{"fixture-index-sha256", Exit::mismatch};
    }
    if (!hash.matches(stream, pre_eos_stream_sha)) {
        throw Failure{"fixture-stream-sha256", Exit::mismatch};
    }

    const auto* stream_bytes = reinterpret_cast<const char*>(stream.data());
    auto verified = load_fixture_bytes(
        {reinterpret_cast<const char*>(index.data()), index.size()},
        std::vector<char>(stream_bytes, stream_bytes + stream.size()));
    require_pre_eos_index(verified);
    PreEosInput result{std::move(verified.annex_b), {}};
    // The pinned whole stream fits in DWORD; all parsed ranges fit that stream.
    static_assert(pre_eos_stream_size <= (std::numeric_limits<DWORD>::max)());
    for (std::size_t i = 0; i < verified.frames.size(); ++i) {
        const auto& frame = verified.frames[i];
        result.entries[i] = {frame.offset, static_cast<DWORD>(frame.length),
                             static_cast<LONGLONG>(frame.pts_100ns)};
    }
    std::printf("fixture=index_sha256:%s stream_sha256:%s bytes=%zu samples=%zu\n",
                pre_eos_index_sha, pre_eos_stream_sha, result.annex_b.size(), result.entries.size());
    return result;
}

inline PreEosInput read_pre_eos(bool disk_only = false) {
    // Borrow stdin. The original six-frame command retains its own pinned reader.
    const auto input = GetStdHandle(STD_INPUT_HANDLE);
    if (!input || input == INVALID_HANDLE_VALUE) {
        throw Failure{"fixture-stdin", Exit::usage};
    }
    const auto type = GetFileType(input);
    if (disk_only && type != FILE_TYPE_DISK) {
        throw Failure{"preview-requires-disk-stdin", Exit::usage};
    }
    if (type != FILE_TYPE_PIPE && type != FILE_TYPE_DISK) {
        throw Failure{"fixture-stdin", Exit::usage};
    }

    std::array<BYTE, pre_eos_index_size> index{};
    std::array<BYTE, pre_eos_stream_size> stream{};
    read_exact(input, index);
    read_exact(input, stream);
    BYTE extra = 0;
    if (read_input(input, &extra, 1)) {
        throw Failure{"fixture-length", Exit::mismatch};
    }
    return verify_pre_eos(index, stream);
}

} // namespace windows_video::decode_fixture
