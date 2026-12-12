#include "probe.hpp"

#include <cmath>
#include <cstdio>
#include <stdexcept>
#include <vector>

namespace {

using namespace windows_video;

void check(bool passed, const char* message) {
    if (!passed) {
        throw std::runtime_error(message);
    }
}

bool equal(Nv12Codes actual, Nv12Codes expected) {
    return actual.y == expected.y && actual.u == expected.u && actual.v == expected.v;
}

void check_adapter_index() {
    std::uint32_t index = 99;
    check(parse_adapter_index("0", index) && index == 0, "adapter zero");
    check(parse_adapter_index("4294967295", index) && index == 0xffffffffu, "maximum adapter index");
    for (const auto* invalid : {"", "-1", "+0", " 1", "1 ", "0x1", "1a", "4294967296"}) {
        check(!parse_adapter_index(invalid, index), "invalid adapter index accepted");
    }
}

void check_sample(const PatternFrame& frame, const ConversionSample& sample) {
    check(sample.x % 2 == 0 && sample.y % 2 == 0 &&
          sample.x >= 8 && sample.x + 8 < frame.width() &&
          sample.y >= 8 && sample.y + 8 < frame.height(), "sample must be inside the frame");
    for (int dy = -8; dy <= 8; ++dy) {
        for (int dx = -8; dx <= 8; ++dx) {
            check(frame.pixels()[(sample.y + dy) * frame.width() + sample.x + dx] == sample.bgrx,
                  "sample color or surrounding footprint differs from the pattern");
        }
    }

    // Reference limited-range codes for a uniform BT.709 RGB patch.
    const double r = (sample.bgrx >> 16 & 0xffu) / 255.0;
    const double g = (sample.bgrx >> 8 & 0xffu) / 255.0;
    const double b = (sample.bgrx & 0xffu) / 255.0;
    const double luma = 0.2126 * r + 0.7152 * g + 0.0722 * b;
    const Nv12Codes expected{
        static_cast<int>(std::lround(16 + 219 * luma)),
        static_cast<int>(std::lround(128 + 112 * (b - luma) / (1 - 0.0722))),
        static_cast<int>(std::lround(128 + 112 * (r - luma) / (1 - 0.2126))),
    };
    check(equal(sample.codes, expected), "incorrect expected BT.709 code values");
}

void check_pattern_samples() {
    PatternFrame frame(pattern_width, pattern_height);
    for (std::size_t i = 0; i < conversion_ticks.size(); ++i) {
        frame.draw(conversion_ticks[i]);
        for (const auto& bar : bar_samples) {
            check_sample(frame, bar);
        }
        check_sample(frame, motion_samples[i]);
    }
    check(!matches(motion_samples[0].codes, motion_samples[1].codes),
          "moving rectangle must detect a stale frame");

    // Entire 15-second source run, including counter changes and rectangle
    // wraps. Sample below the counter, above and below the motion track,
    // well inside each bar and away from any player UI at the top.
    for (std::uint32_t tick = 0; tick < 900; ++tick) {
        frame.draw(tick);
        for (auto bar : bar_samples) {
            for (const int row : {720, 1008}) {
                bar.y = row;
                check_sample(frame, bar);
            }
        }
    }
}

void check_nv12_readback() {
    constexpr std::size_t pitch = 2048;
    std::vector<std::uint8_t> bytes(pitch * (pattern_height + pattern_height / 2));
    constexpr int x = 1320;
    constexpr int y = 832;
    const std::size_t uv = pitch * (pattern_height + y / 2) + x;
    bytes[pitch * y + x] = 63;
    bytes[pitch * (y + 1) + x + 1] = 64;
    bytes[uv] = 102;
    bytes[uv + 1] = 240;
    check(equal(read_nv12(bytes.data(), pitch, x, y), {63, 102, 240}), "wrong NV12 plane offset");
    check(equal(read_nv12(bytes.data(), pitch, x + 1, y + 1), {64, 102, 240}),
          "2x2 luma region must share a U/V pair");
    check(matches({61, 104, 238}, {63, 102, 240}), "sample tolerance boundary rejected");
    check(!matches({60, 102, 240}, {63, 102, 240}), "out-of-range luma accepted");
    check(!matches({63, 105, 240}, {63, 102, 240}), "out-of-range U accepted");
    check(!matches({63, 102, 237}, {63, 102, 240}), "out-of-range V accepted");
}

} // namespace

int main() {
    try {
        check_adapter_index();
        check_pattern_samples();
        check_nv12_readback();
        std::puts("conversion probe checks passed");
        return 0;
    } catch (const std::exception& error) {
        std::fprintf(stderr, "%s\n", error.what());
        return 1;
    }
}
