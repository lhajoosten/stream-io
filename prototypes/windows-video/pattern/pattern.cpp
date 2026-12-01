#include "pattern.hpp"

#include <array>
#include <stdexcept>

namespace windows_video {

PatternSchedule::PatternSchedule(std::uint64_t frequency, unsigned warmup_seconds,
                                 unsigned measured_seconds)
    : frequency_(frequency) {
    if (frequency < pattern_rate || frequency > max_qpc_frequency) {
        throw std::invalid_argument("QPC frequency out of range");
    }
    if (measured_seconds == 0 || measured_seconds > 15 ||
        warmup_seconds > 15 - measured_seconds) {
        throw std::invalid_argument("invalid pattern phase lengths");
    }
    warmup_ticks_ = warmup_seconds * pattern_rate;
    end_tick_ = (warmup_seconds + measured_seconds) * pattern_rate;
}

void PatternSchedule::skip_before(std::uint32_t tick) noexcept {
    const auto warmup_skips = std::min(tick, warmup_ticks_) - std::min(next_tick_, warmup_ticks_);
    warmup_.skipped += warmup_skips;
    measured_.skipped += tick - next_tick_ - warmup_skips;
    next_tick_ = tick;
}

namespace {

constexpr std::array<std::uint32_t, 8> colors = {
    0x00ffffff, 0x00ffff00, 0x0000ffff, 0x0000ff00,
    0x00ff00ff, 0x00ff0000, 0x000000ff, 0x00000000,
};
constexpr std::uint32_t white = 0x00ffffff;
constexpr std::uint32_t black = 0x00000000;

// Segments A–G, starting at the top and proceeding clockwise, then the center.
constexpr std::array<unsigned, 10> digit_segments = {
    0x3f, 0x06, 0x5b, 0x4f, 0x66, 0x6d, 0x7d, 0x07, 0x7f, 0x6f,
};

struct Rectangle {
    int x;
    int y;
    int width;
    int height;
};

constexpr std::array<Rectangle, 7> segments = {{
    {1, 0, 3, 1}, {4, 1, 1, 2}, {4, 4, 1, 2}, {1, 6, 3, 1},
    {0, 4, 1, 2}, {0, 1, 1, 2}, {1, 3, 3, 1},
}};

} // namespace

PatternFrame::PatternFrame(int width, int height) : width_(width), height_(height) {
    if (width < 128 || width > pattern_width || height < 72 || height > pattern_height) {
        throw std::invalid_argument("pattern dimensions out of range");
    }
    bars_.resize(static_cast<std::size_t>(width));
    pixels_.resize(static_cast<std::size_t>(width) * static_cast<std::size_t>(height));
    for (int x = 0; x < width; ++x) {
        bars_[static_cast<std::size_t>(x)] =
            colors[static_cast<std::size_t>(x) * colors.size() / bars_.size()];
    }
    for (int y = 0; y < height; ++y) {
        std::copy(bars_.begin(), bars_.end(), pixels_.data() + y * width);
    }
    draw(0);
}

void PatternFrame::fill(int x, int y, int width, int height, std::uint32_t color) noexcept {
    for (int row = y; row < y + height; ++row) {
        std::fill_n(pixels_.data() + row * width_ + x, width, color);
    }
}

void PatternFrame::draw_counter(std::uint32_t tick) noexcept {
    const int unit = std::min(width_ / 42, height_ / 32);
    const int left = (width_ - 35 * unit) / 2;
    const int top = height_ / 3;
    fill(left - unit, top - unit, 37 * unit, 9 * unit, black);
    for (int digit = 5; digit >= 0; --digit) {
        const unsigned mask = digit_segments[tick % 10];
        tick /= 10;
        for (std::size_t i = 0; i < segments.size(); ++i) {
            if ((mask & (1U << i)) != 0) {
                const auto& segment = segments[i];
                fill(left + (digit * 6 + segment.x) * unit, top + segment.y * unit,
                     segment.width * unit, segment.height * unit, white);
            }
        }
    }
}

void PatternFrame::draw_rectangle(int x) noexcept {
    const int y = height_ * 3 / 4;
    const int width = width_ / 10;
    const int height = height_ / 10;
    const int border = std::max(2, height_ / 180);

    const auto wrapped_fill = [&](int left, int top, int span, int rows, std::uint32_t color) {
        left %= width_;
        const int right_span = std::min(span, width_ - left);
        fill(left, top, right_span, rows, color);
        if (span > right_span) {
            fill(0, top, span - right_span, rows, color);
        }
    };
    wrapped_fill(x, y, width, height, black);
    wrapped_fill(x + border, y + border, width - 2 * border, height - 2 * border, white);
}

void PatternFrame::restore_rectangle(int x) noexcept {
    const int width = width_ / 10;
    const int right_span = std::min(width, width_ - x);
    const int top = height_ * 3 / 4;
    for (int y = top; y < top + height_ / 10; ++y) {
        auto* row = pixels_.data() + y * width_;
        std::copy_n(bars_.data() + x, right_span, row + x);
        std::copy_n(bars_.data(), width - right_span, row);
    }
}

void PatternFrame::draw(std::uint32_t tick) noexcept {
    restore_rectangle(previous_x_);
    previous_x_ = static_cast<int>((tick * std::uint64_t{16}) % static_cast<unsigned>(width_));
    draw_rectangle(previous_x_);
    draw_counter(tick);
}

} // namespace windows_video
