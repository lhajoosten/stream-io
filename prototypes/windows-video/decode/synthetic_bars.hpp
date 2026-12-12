#pragma once

#include "../conversion/probe.hpp"

#include <algorithm>

namespace windows_video::decode_fixture {

inline constexpr int pixel_tolerance = 12;

inline int code_error(int actual, int expected) {
    return actual > expected ? actual - expected : expected - actual;
}

// The caller validates the NV12 map and 1920x1080 visible area. The UV
// plane follows the full texture height, including any coded padding.
inline int bar_error(const std::uint8_t* pixels, std::size_t pitch, std::size_t height, bool live) {
    int worst = 0;
    for (const auto& bar : bar_samples) {
        const auto sample = [&](int x, int y) {
            const auto* uv = pixels + pitch * (height + y / 2) + (x & ~1);
            worst = std::max({worst, code_error(pixels[pitch * y + x], bar.codes.y),
                              code_error(uv[0], bar.codes.u), code_error(uv[1], bar.codes.v)});
        };
        sample(bar.x, bar.y);
        if (live) {
            // Stay inside each 240-pixel bar and outside the counter
            // (rows 327–623) and moving rectangle (rows 810–917).
            for (const int y : {160, 704, 1008}) {
                for (const int offset : {-64, 0, 64}) {
                    sample(bar.x + offset, y);
                }
            }
        }
    }
    return worst;
}

} // namespace windows_video::decode_fixture
