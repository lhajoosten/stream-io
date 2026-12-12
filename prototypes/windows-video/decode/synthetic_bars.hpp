#pragma once

#include "../conversion/probe.hpp"

#include <algorithm>

namespace windows_video::decode_fixture {

inline constexpr int pixel_tolerance = 12;

inline int code_error(int actual, int expected) {
    return actual > expected ? actual - expected : expected - actual;
}

template<class Visit>
void visit_bars(bool live, Visit visit) {
    for (const auto& bar : bar_samples) {
        const auto sample = [&](int x, int y) { visit(x, y, bar.codes); };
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
}

// The caller validates the NV12 map and 1920x1080 visible area. The UV
// plane follows the full texture height, including any coded padding.
inline int bar_error(const std::uint8_t* pixels, std::size_t pitch, std::size_t height, bool live) {
    int worst = 0;
    visit_bars(live, [&](int x, int y, Nv12Codes expected) {
        const auto* uv = pixels + pitch * (height + y / 2) + (x & ~1);
        worst = std::max({worst, code_error(pixels[pitch * y + x], expected.y),
                          code_error(uv[0], expected.u), code_error(uv[1], expected.v)});
    });
    return worst;
}

// Interior points of segments A–G of the final digit, then tens and hundreds.
// The pinned fixtures check only their units digit.
template<class Visit>
void visit_digits(bool live, Visit visit) {
    struct Point { int x; int y; };
    constexpr std::array<Point, 7> digit = {{
        {1454, 376}, {1520, 426}, {1520, 525}, {1454, 574},
        {1388, 525}, {1388, 426}, {1454, 475}
    }};
    for (int place = 0; place < (live ? 3 : 1); ++place) {
        for (std::size_t i = 0; i < digit.size(); ++i) {
            visit(digit[i].x - 198 * place, digit[i].y, i + 7 * place);
        }
    }
}

} // namespace windows_video::decode_fixture
