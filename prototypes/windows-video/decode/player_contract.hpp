#pragma once

#include <algorithm>
#include <cstdint>
#include <limits>

namespace windows_video::decode_fixture::player {

// Exclusive right/bottom edges, as in RECT. A monitor can have a negative
// origin. Reject invalid or unrepresentable extents before passing them to GDI.
struct Bounds {
    int left = 0;
    int top = 0;
    int right = 0;
    int bottom = 0;

    static constexpr int extent(int start, int end) {
        const auto delta = static_cast<std::int64_t>(end) - start;
        return delta > 0 && delta <= (std::numeric_limits<int>::max)() ? static_cast<int>(delta) : 0;
    }
    constexpr int width() const { return extent(left, right); }
    constexpr int height() const { return extent(top, bottom); }
    constexpr bool valid() const { return width() && height(); }
};

constexpr Bounds fit_picture(int width, int height) {
    if (width <= 0 || height <= 0) {
        return {};
    }
    // Fill the limiting dimension, round the other to the nearest pixel.
    const auto w = std::min<std::int64_t>(width, (height * 16LL + 4) / 9);
    const auto h = std::min<std::int64_t>(height, (width * 9LL + 8) / 16);
    const int x = (width - static_cast<int>(w)) / 2;
    const int y = (height - static_cast<int>(h)) / 2;
    return {x, y, x + static_cast<int>(w), y + static_cast<int>(h)};
}

constexpr int minimum_width = 400;
constexpr int minimum_height = 240;

constexpr Bounds restore(Bounds saved, Bounds work) {
    if (work.width() < minimum_width || work.height() < minimum_height) {
        return {};
    }
    const int w = std::clamp(saved.width(), minimum_width, work.width());
    const int h = std::clamp(saved.height(), minimum_height, work.height());
    const int x = std::clamp(saved.left, work.left, work.right - w);
    const int y = std::clamp(saved.top, work.top, work.bottom - h);
    return {x, y, x + w, y + h};
}

// Defer native repositioning until outside the callback. A display change
// in fullscreen must not overwrite the user's windowed restore rectangle.
struct WindowState {
    Bounds saved{};
    bool fullscreen = false;
    bool toggle = false;
    bool display_changed = false;
    const char* interruption = nullptr;

    void request_toggle(bool key_repeat = false) noexcept {
        if (!key_repeat && !interruption) {
            toggle = !toggle;
        }
    }

    void stop(bool minimized = false) noexcept {
        if (!interruption) {
            interruption = minimized ? "player-minimized" : "player-cancelled";
        }
    }

    Bounds update(Bounds current, Bounds monitor, Bounds work) {
        display_changed = false;
        if (!fullscreen) {
            saved = current;
        }
        if (toggle) {
            fullscreen = !fullscreen;
            toggle = false;
        }
        return fullscreen ? monitor : restore(saved, work);
    }
};

// Only a simple clip covering the entire client can count as a new paint.
// Resize, expose and other incidental paints can have a smaller clip.
constexpr bool complete_blit(Bounds client, Bounds clip, bool simple, int rows) {
    return client.valid() && simple && rows > 0 &&
           clip.left == client.left && clip.top == client.top &&
           clip.right == client.right && clip.bottom == client.bottom;
}

} // namespace windows_video::decode_fixture::player
