#pragma once

#include "../pattern/pattern.hpp"

#include <array>
#include <charconv>
#include <cstddef>
#include <cstdint>
#include <string_view>

namespace windows_video {

inline bool parse_adapter_index(std::string_view text, std::uint32_t& index) {
    if (text.empty()) {
        return false;
    }
    const auto* end = text.data() + text.size();
    const auto result = std::from_chars(text.data(), end, index);
    return result.ec == std::errc{} && result.ptr == end;
}

struct Nv12Codes {
    int y;
    int u;
    int v;
};

struct ConversionSample {
    int x;
    int y;
    std::uint32_t bgrx;
    Nv12Codes codes;
};

inline constexpr std::array<std::uint32_t, 2> conversion_ticks = {0, 80};
inline constexpr int sample_tolerance = 2;

// Interior points avoid chroma filter footprints at color boundaries.
inline constexpr std::array<ConversionSample, 8> bar_samples = {{
    { 120, 32, 0x00ffffff, {235, 128, 128}},
    { 360, 32, 0x00ffff00, {219,  16, 138}},
    { 600, 32, 0x0000ffff, {188, 154,  16}},
    { 840, 32, 0x0000ff00, {173,  42,  26}},
    {1080, 32, 0x00ff00ff, { 78, 214, 230}},
    {1320, 32, 0x00ff0000, { 63, 102, 240}},
    {1560, 32, 0x000000ff, { 32, 240, 118}},
    {1800, 32, 0x00000000, { 16, 128, 128}},
}};

// A red point at tick 0 lies in the white rectangle at tick 80.
inline constexpr std::array<ConversionSample, 2> motion_samples = {{
    {1344, 832, bar_samples[5].bgrx, bar_samples[5].codes},
    {1344, 832, bar_samples[0].bgrx, bar_samples[0].codes},
}};

static_assert(pattern_width % 2 == 0 && pattern_height % 2 == 0);

// The caller provides a mapped 1920x1080 NV12 resource and an in-bounds point.
inline Nv12Codes read_nv12(const std::uint8_t* pixels, std::size_t pitch, int x, int y) {
    const auto* uv_row = pixels + pitch * (pattern_height + y / 2);
    const int uv_column = x & ~1;
    return {pixels[pitch * y + x], uv_row[uv_column], uv_row[uv_column + 1]};
}

inline bool matches(Nv12Codes actual, Nv12Codes expected) {
    const auto near = [](int a, int b) {
        return a >= b - sample_tolerance && a <= b + sample_tolerance;
    };
    return near(actual.y, expected.y) && near(actual.u, expected.u) && near(actual.v, expected.v);
}

} // namespace windows_video
