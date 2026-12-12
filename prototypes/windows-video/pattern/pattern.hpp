#pragma once

#include <algorithm>
#include <cstdint>
#include <vector>

namespace windows_video {

// Set consistently across every translation unit of the two dedicated
// desktop helpers for a profile. No runtime resize or capability fallback.
#if defined(STREAM_IO_DESKTOP_120)
#if defined(STREAM_IO_DESKTOP_1440) || (STREAM_IO_DESKTOP_120 != 1440 && \
    STREAM_IO_DESKTOP_120 != 1600 && STREAM_IO_DESKTOP_120 != 1800)
#error Select exactly one dedicated 120 fps desktop profile by height
#endif
// Inherit all restrictions on the dedicated 1440p source helpers.
#define STREAM_IO_DESKTOP_1440 1
#endif
#if defined(STREAM_IO_DESKTOP_1440)
#if STREAM_IO_DESKTOP_1440 != 1 || defined(STREAM_IO_SYNTHETIC_KIT)
#error The experimental 1440p profile is for dedicated desktop helpers only
#endif
#if defined(STREAM_IO_DESKTOP_120)
inline constexpr int pattern_height = STREAM_IO_DESKTOP_120;
inline constexpr int pattern_width = pattern_height == 1440 ? 2560 : 2880;
#else
inline constexpr int pattern_width = 2560;
inline constexpr int pattern_height = 1440;
#endif
#else
inline constexpr int pattern_width = 1920;
inline constexpr int pattern_height = 1080;
#endif
#ifdef STREAM_IO_DESKTOP_120
inline constexpr std::uint32_t pattern_rate = 120;
inline constexpr std::uint32_t pattern_bitrate = 60'000'000;
#else
inline constexpr std::uint32_t pattern_rate = 60;
inline constexpr std::uint32_t pattern_bitrate = 8'000'000;
#endif
inline constexpr std::uint64_t max_qpc_frequency = 1'000'000'000'000;

struct PatternCounts {
    std::uint32_t drawn = 0;
    std::uint32_t skipped = 0;
};

class PatternSchedule {
public:
    PatternSchedule(std::uint64_t frequency, unsigned warmup_seconds, unsigned measured_seconds);

    // Elapsed values and deadlines are QPC ticks relative to the same epoch.
    // Draw only the latest due tick. A failed draw may throw before it is counted.
    template <typename Draw>
    void advance(std::uint64_t elapsed, Draw draw) {
        if (elapsed >= duration()) {
            skip_before(end_tick_);
            return;
        }
        const auto due = static_cast<std::uint32_t>(elapsed * pattern_rate / frequency_);
        if (due < next_tick_) {
            return;
        }
        skip_before(due);
        draw(due);
        auto& counts = due < warmup_ticks_ ? warmup_ : measured_;
        ++counts.drawn;
        next_tick_ = due + 1;
    }

    std::uint64_t next_deadline() const noexcept {
        return (next_tick_ * frequency_ + pattern_rate - 1) / pattern_rate;
    }
    std::uint64_t duration() const noexcept { return end_tick_ * frequency_ / pattern_rate; }
    PatternCounts warmup() const noexcept { return warmup_; }
    PatternCounts measured() const noexcept { return measured_; }

private:
    void skip_before(std::uint32_t tick) noexcept;

    std::uint64_t frequency_;
    std::uint32_t warmup_ticks_ = 0;
    std::uint32_t end_tick_ = 0;
    std::uint32_t next_tick_ = 0;
    PatternCounts warmup_;
    PatternCounts measured_;
};

// Owns tightly packed, top-down BGRX32 pixels (0x00RRGGBB on little-endian Windows).
// Drawing changes the buffer in place. Consume pixels() before the next draw.
class PatternFrame {
public:
    PatternFrame(int width, int height);

    void draw(std::uint32_t tick) noexcept;
    int width() const noexcept { return width_; }
    int height() const noexcept { return height_; }
    const std::uint32_t* pixels() const noexcept { return pixels_.data(); }

private:
    void fill(int x, int y, int width, int height, std::uint32_t color) noexcept;
    void draw_counter(std::uint32_t tick) noexcept;
    void draw_rectangle(int x) noexcept;
    void restore_rectangle(int x) noexcept;

    int width_;
    int height_;
    int previous_x_ = 0;
    std::vector<std::uint32_t> bars_;
    std::vector<std::uint32_t> pixels_;
};

} // namespace windows_video
