#pragma once

#include "../pattern/pattern.hpp"

#include <algorithm>
#include <array>
#include <cstddef>
#include <cstdint>
#include <vector>

#if defined(_M_X64) || (defined(__x86_64__) && defined(__SSE2__))
#include <emmintrin.h>
#endif

namespace present_reference {

// One fixed profile per binary. NV12 maps, CPU output and the player use
// the same visible extent, independent of any size advertised by the peer.
constexpr int width = windows_video::pattern_width;
constexpr int visible_height = windows_video::pattern_height;
constexpr int coded_height = ((visible_height + 15) / 16) * 16;
static_assert(width % 16 == 0);

constexpr bool surface_size(std::uint32_t columns, std::uint32_t rows) {
    return columns == width && (rows == visible_height || rows == coded_height);
}
constexpr auto frame_width = static_cast<std::size_t>(width);
constexpr auto coded_rows = static_cast<std::size_t>(coded_height);
constexpr auto visible_rows = static_cast<std::size_t>(visible_height);
constexpr auto y_size = frame_width * coded_rows;
constexpr std::size_t nv12_size = y_size + y_size / 2;
constexpr std::size_t bgra_size = frame_width * visible_rows * 4;

struct Color {
    std::uint8_t y, u, v;
};
constexpr std::array<Color, 4> bars{{{16, 128, 128}, {235, 128, 128},
                                    {63, 102, 240}, {32, 240, 118}}};

inline std::uint8_t channel(int scaled) {
    return static_cast<std::uint8_t>(std::clamp((scaled + 128) / 256, 0, 255));
}

inline std::array<std::uint8_t, 4> bgra(Color color) {
    // Rounded fixed-point limited-range BT.709 to full-range RGB.
    const int y = 298 * (static_cast<int>(color.y) - 16);
    const int u = static_cast<int>(color.u) - 128;
    const int v = static_cast<int>(color.v) - 128;
    return {channel(y + 541 * u), channel(y - 55 * u - 136 * v),
            channel(y + 459 * v), 255};
}

// Bound size arithmetic and reject unexpected layout before reading or allocating.
constexpr std::size_t max_pitch = 16'384;

inline std::size_t nv12_span(std::size_t pitch, std::size_t source_rows) {
    if (pitch < frame_width || pitch > max_pitch ||
        (source_rows != visible_rows && source_rows != coded_rows)) {
        return 0;
    }
    return pitch * (source_rows + source_rows / 2);
}

#if defined(_M_X64) || (defined(__x86_64__) && defined(__SSE2__))
namespace detail {

inline __m128i coefficients(short a, short b) {
    return _mm_setr_epi16(a, b, a, b, a, b, a, b);
}

inline __m128i centered_bytes(const std::uint8_t* src, short offset) {
    const auto bytes = _mm_loadl_epi64(reinterpret_cast<const __m128i*>(src));
    return _mm_sub_epi16(_mm_unpacklo_epi8(bytes, _mm_setzero_si128()), _mm_set1_epi16(offset));
}

inline __m128i channel8(__m128i y_lo, __m128i y_hi, __m128i chroma) {
    // Duplicate each chroma contribution across two adjacent pixels. Arithmetic
    // shift rounds negative values down, but both paths clip them to zero.
    const auto lo = _mm_add_epi32(y_lo, _mm_unpacklo_epi32(chroma, chroma));
    const auto hi = _mm_add_epi32(y_hi, _mm_unpackhi_epi32(chroma, chroma));
    return _mm_packs_epi32(_mm_srai_epi32(lo, 8), _mm_srai_epi32(hi, 8));
}

inline void convert8(const std::uint8_t* src, std::uint8_t* dst,
                     __m128i blue, __m128i green, __m128i red) {
    // Pair each luma with 1 to include the +128 rounding bias in the dot product.
    const auto y = centered_bytes(src, 16);
    const auto ones = _mm_set1_epi16(1);
    const auto scale = coefficients(298, 128);
    const auto lo = _mm_madd_epi16(_mm_unpacklo_epi16(y, ones), scale);
    const auto hi = _mm_madd_epi16(_mm_unpackhi_epi16(y, ones), scale);
    const auto br = _mm_packus_epi16(channel8(lo, hi, blue), channel8(lo, hi, red));
    const auto ga = _mm_packus_epi16(channel8(lo, hi, green), _mm_set1_epi16(255));
    const auto bg = _mm_unpacklo_epi8(br, ga);
    const auto ra = _mm_unpackhi_epi8(br, ga);
    _mm_storeu_si128(reinterpret_cast<__m128i*>(dst), _mm_unpacklo_epi16(bg, ra));
    _mm_storeu_si128(reinterpret_cast<__m128i*>(dst + 16), _mm_unpackhi_epi16(bg, ra));
}

}  // namespace detail
#endif

// The caller owns a read-only input span disjoint from output.
inline bool convert_rows(const std::uint8_t* input, std::size_t input_size,
                         std::size_t pitch, std::size_t source_rows,
                         std::vector<std::uint8_t>& output) {
    const auto needed = nv12_span(pitch, source_rows);
    if (!input || input == output.data() || !needed || input_size != needed) {
        return false;
    }
    output.resize(bgra_size);
#if defined(_M_X64) || (defined(__x86_64__) && defined(__SSE2__))
    // Each tile reads 8 bytes per source row and writes 32 per output row.
    // The validated pitch covers every load, including the final unaligned one.
    static_assert(frame_width % 8 == 0 && visible_rows % 2 == 0);
    for (std::size_t row = 0; row < visible_rows; row += 2) {
        const auto* y = input + row * pitch;
        const auto* uv = input + (source_rows + row / 2) * pitch;
        auto* dst = output.data() + row * frame_width * 4;
        for (std::size_t x = 0; x < frame_width; x += 8) {
            const auto pairs = detail::centered_bytes(uv + x, 128);
            const auto blue = _mm_madd_epi16(pairs, detail::coefficients(541, 0));
            const auto green = _mm_madd_epi16(pairs, detail::coefficients(-55, -136));
            const auto red = _mm_madd_epi16(pairs, detail::coefficients(0, 459));
            detail::convert8(y + x, dst + 4 * x, blue, green, red);
            detail::convert8(y + pitch + x, dst + 4 * (frame_width + x), blue, green, red);
        }
    }
#else
    for (std::size_t row = 0; row < visible_rows; ++row) {
        const auto y = row * pitch;
        const auto output_row = row * frame_width * 4;
        const auto uv = pitch * (source_rows + row / 2);
        for (std::size_t x = 0; x < frame_width; ++x) {
            const auto pair = uv + (x & ~std::size_t{1});
            const auto pixel = bgra({input[y + x], input[pair], input[pair + 1]});
            const auto dst = output_row + x * pixel.size();
            for (std::size_t i = 0; i < pixel.size(); ++i) {
                output[dst + i] = pixel[i];
            }
        }
    }
#endif
    return true;
}

inline bool convert(const std::vector<std::uint8_t>& input,
                    std::vector<std::uint8_t>& output) {
    return &input != &output && convert_rows(input.data(), input.size(), frame_width,
                                            coded_rows, output);
}

inline Color fixture_color(std::size_t row, std::size_t x) {
    if (row >= visible_rows) {
        return {235, 16, 240};  // Deliberately different coded padding.
    }
    const auto column = x / (frame_width / bars.size());
    return bars[row < visible_rows / 2 ? column : bars.size() - 1 - column];
}

inline bool is_fixture(const std::vector<std::uint8_t>& input) {
    if (input.size() != nv12_size) {
        return false;
    }
    for (std::size_t row = 0; row < coded_rows; row += 2) {
        const auto y = row * frame_width;
        const auto uv = y_size + (row / 2) * frame_width;
        for (std::size_t x = 0; x < frame_width; x += 2) {
            const auto expected = fixture_color(row, x);
            if (input[y + x] != expected.y || input[y + x + 1] != expected.y ||
                input[y + frame_width + x] != expected.y || input[y + frame_width + x + 1] != expected.y ||
                input[uv + x] != expected.u || input[uv + x + 1] != expected.v) {
                return false;
            }
        }
    }
    return true;
}

}  // namespace present_reference
