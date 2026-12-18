#pragma once

#include <cstdint>

namespace replay {
// Four seconds, repeated. Include cuts close to the observed failure ticks
// but vary them independently of keyframe cadence in subsequent cycles.
inline unsigned scene(unsigned tick) {
    const auto phase = tick % 480;
    if (phase < 120) return 0;                         // still
    if (phase < 300) return 1 + phase % 4;             // continuous changes
    if (phase < 347 + (tick / 480) * 3) return 0;      // hold
    if (phase < 361 + (tick / 480) * 3) return 5;      // abrupt switch
    return 5 + phase % 3;                              // high detail
}

// Deterministic limited-range luma, neutral chroma. No capture or media input.
inline std::uint8_t luma(unsigned image, unsigned x, unsigned y) {
    if (image == 0) return 32;
    if (image < 5) return ((x + 67 * image) / 128 + y / 96) % 2 ? 48 : 214;
    std::uint32_t value = (x / 4) + (y / 4) * 1024 + image * 1'000'003;
    value = (value ^ (value >> 16)) * 0x7feb352du;
    value = (value ^ (value >> 15)) * 0x846ca68bu;
    return static_cast<std::uint8_t>(16 + (value >> 24) % 220);
}
} // namespace replay
