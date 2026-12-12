#pragma once

#include "synthetic_bars.hpp"

namespace windows_video::decode_fixture::sparse {

// One even-aligned 2x2 NV12 block per probe. Copy both planes, including
// the odd luma row of a segment point. Use the same probe list for the GPU
// copies and CPU reads so the two cannot silently disagree on ordering.
constexpr unsigned points = 10 * static_cast<unsigned>(bar_samples.size()) + 3 * 7;
constexpr unsigned width = 2 * points;
constexpr unsigned height = 2;
static_assert(width < pattern_width && height < pattern_height);

struct Probe {
    unsigned x, y;
    Nv12Codes codes;
    bool counter;
};

inline std::array<Probe, points> make_probes(const std::uint32_t* pattern) {
    std::array<Probe, points> probes{};
    std::size_t index = 0;
    visit_bars(true, [&](int x, int y, Nv12Codes codes) {
        probes.at(index++) = {static_cast<unsigned>(x), static_cast<unsigned>(y), codes, false};
    });
    visit_digits(true, [&](int x, int y, std::size_t) {
        const bool white = pattern[y * pattern_width + x] == 0x00ffffff;
        probes.at(index++) = {static_cast<unsigned>(x), static_cast<unsigned>(y),
                              {white ? 235 : 16, 0, 0}, true};
    });
    return probes;
}

inline int max_error(const std::array<Probe, points>& probes,
                     const std::uint8_t* pixels, std::size_t pitch) {
    if (!pixels || pitch < width || pitch > SIZE_MAX / 3) {
        return 256;
    }
    int worst = 0;
    for (std::size_t i = 0; i < probes.size(); ++i) {
        const auto& probe = probes[i];
        const auto* block = pixels + 2 * i;
        const auto y = block[(probe.y & 1u) * pitch + (probe.x & 1u)];
        worst = std::max(worst, code_error(y, probe.codes.y));
        if (!probe.counter) {
            const auto* uv = block + height * pitch;
            worst = std::max({worst, code_error(uv[0], probe.codes.u),
                              code_error(uv[1], probe.codes.v)});
        }
    }
    return worst;
}

} // namespace windows_video::decode_fixture::sparse
