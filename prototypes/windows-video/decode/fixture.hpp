#pragma once

#include "../conversion/synthetic_nv12.hpp"

#include <bcrypt.h>

#include <array>
#include <cstddef>
#include <cstdio>
#include <limits>

namespace windows_video::decode_fixture {

struct Sample {
    std::size_t offset;
    DWORD length;
    LONGLONG pts;
};

inline constexpr std::array<Sample, 6> samples = {{
    {0, 3509, 0}, {3509, 271, 166666}, {3780, 320, 333333},
    {4100, 266, 500000}, {4366, 477, 666666}, {4843, 527, 833333}
}};
inline constexpr std::size_t index_size = 413;
inline constexpr std::size_t stream_size = 5370;
inline constexpr LONGLONG end_pts = 1000000;

inline constexpr char index_sha[] =
    "ea7f0d9f9b29b91513cb598a28c99d4c5d9e1fb3153b974b1ad3696507071fb7";
inline constexpr char stream_sha[] =
    "5d648b6075b94f19717057837872aec4463b6956118fb851603d80ca50d11122";

using Stream = std::array<BYTE, stream_size>;

constexpr bool valid_sample_ranges() {
    std::size_t offset = 0;
    for (std::size_t i = 0; i < samples.size(); ++i) {
        const auto& sample = samples[i];
        if (sample.offset != offset || sample.length == 0 ||
            sample.length > stream_size - offset ||
            sample.pts != static_cast<LONGLONG>(i) * end_pts /
                          static_cast<LONGLONG>(samples.size())) {
            return false;
        }
        offset += sample.length;
    }
    return offset == stream_size;
}
static_assert(valid_sample_ranges());

// BCryptHash and ReadFile both take 32-bit Windows byte counts.
template <std::size_t Size>
constexpr ULONG windows_byte_count() noexcept {
    static_assert(Size <= (std::numeric_limits<ULONG>::max)(),
                  "fixture array does not fit in a Windows byte count");
    return static_cast<ULONG>(Size);
}

class Sha256 {
public:
    Sha256() {
        const auto status = BCryptOpenAlgorithmProvider(&algorithm_, BCRYPT_SHA256_ALGORITHM,
                                                        nullptr, 0);
        check(HRESULT_FROM_NT(status), "fixture-sha256-provider");
    }
    Sha256(const Sha256&) = delete;
    Sha256& operator=(const Sha256&) = delete;
    ~Sha256() { BCryptCloseAlgorithmProvider(algorithm_, 0); }

    template <std::size_t Size>
    bool matches(std::array<BYTE, Size>& data, const char (&expected)[65]) const {
        constexpr std::size_t digest_size = 32;
        std::array<BYTE, digest_size> digest{};
        const auto status = BCryptHash(algorithm_, nullptr, 0, data.data(),
                                       windows_byte_count<Size>(),
                                       digest.data(), windows_byte_count<digest_size>());
        check(HRESULT_FROM_NT(status), "fixture-sha256");
        constexpr char hex[] = "0123456789abcdef";
        for (std::size_t i = 0; i < digest.size(); ++i) {
            if (hex[digest[i] >> 4] != expected[2 * i] ||
                hex[digest[i] & 15] != expected[2 * i + 1]) {
                return false;
            }
        }
        return true;
    }

private:
    BCRYPT_ALG_HANDLE algorithm_ = nullptr;
};

inline DWORD read_input(HANDLE input, BYTE* bytes, DWORD size) {
    DWORD count = 0;
    if (!ReadFile(input, bytes, size, &count, nullptr)) {
        const auto error = GetLastError();
        if (error == ERROR_BROKEN_PIPE || error == ERROR_HANDLE_EOF) {
            return 0;
        }
        check(HRESULT_FROM_WIN32(error), "fixture-read");
    }
    return count;
}

template <std::size_t Size>
void read_exact(HANDLE input, std::array<BYTE, Size>& bytes) {
    constexpr DWORD size = windows_byte_count<Size>();
    DWORD offset = 0;
    while (offset != size) {
        const auto count = read_input(input, bytes.data() + offset, size - offset);
        if (!count) {
            throw Failure{"fixture-length", Exit::mismatch};
        }
        offset += count;
    }
}

inline Stream read() {
    // Borrow stdin. A pipe or redirected file must contain the pinned index bytes and
    // stream bytes, then EOF. No names are accepted and the harness opens no fixture files.
    const auto input = GetStdHandle(STD_INPUT_HANDLE);
    if (!input || input == INVALID_HANDLE_VALUE) {
        throw Failure{"fixture-stdin", Exit::usage};
    }
    const auto input_type = GetFileType(input);
    if (input_type != FILE_TYPE_PIPE && input_type != FILE_TYPE_DISK) {
        throw Failure{"fixture-stdin", Exit::usage};
    }

    std::array<BYTE, index_size> index{};
    Stream stream{};
    read_exact(input, index);
    read_exact(input, stream);
    BYTE extra = 0;
    if (read_input(input, &extra, 1)) {
        throw Failure{"fixture-length", Exit::mismatch};
    }
    const Sha256 hash;
    if (!hash.matches(index, index_sha)) {
        throw Failure{"fixture-index-sha256", Exit::mismatch};
    }
    if (!hash.matches(stream, stream_sha)) {
        throw Failure{"fixture-stream-sha256", Exit::mismatch};
    }
    std::printf("fixture=index_sha256:%s stream_sha256:%s bytes=%zu samples=%zu\n",
                index_sha, stream_sha, stream.size(), samples.size());
    return stream;
}

} // namespace windows_video::decode_fixture
