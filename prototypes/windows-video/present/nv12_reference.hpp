#pragma once

#include <algorithm>
#include <array>
#include <cstddef>
#include <cstdint>
#include <vector>

namespace present_reference {

constexpr int width = 1920;
constexpr int coded_height = 1088;
constexpr int visible_height = 1080;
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

// The caller owns a read-only input span disjoint from output.
inline bool convert_rows(const std::uint8_t* input, std::size_t input_size,
                         std::size_t pitch, std::size_t source_rows,
                         std::vector<std::uint8_t>& output) {
    const auto needed = nv12_span(pitch, source_rows);
    if (!input || input == output.data() || !needed || input_size != needed) {
        return false;
    }
    output.resize(bgra_size);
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
