#pragma once

#include <algorithm>
#include <chrono>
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

enum class Button { none, windowed, diagnostics, exit };

// Same client coordinates for drawing and hit testing. No child windows,
// reserved strip or change to the picture's fit when the controls appear.
constexpr Bounds button_bounds(Button button, int width, bool live = false) {
    if (live) {
        const int unit = std::min(width / 3, 160);
        const int x = (width - 3 * unit) / 2;
        const int offset = button == Button::windowed ? 0 : button == Button::diagnostics ? 1 : 2;
        return button == Button::none ? Bounds{} :
               Bounds{x + unit * offset + 2, 8, x + unit * (offset + 1) - 2, 44};
    }
    const int center = width / 2;
    if (button == Button::windowed) {
        return {center - 136, 12, center + 12, 56};
    }
    if (button == Button::exit) {
        return {center + 20, 12, center + 136, 56};
    }
    return {};
}

constexpr Button hit_test(int width, int x, int y, bool live = false) {
    for (auto button : {Button::windowed, Button::diagnostics, Button::exit}) {
        const auto rect = button_bounds(button, width, live);
        if (x >= rect.left && x < rect.right && y >= rect.top && y < rect.bottom) {
            return button;
        }
    }
    return Button::none;
}

// Only the owning player pump advances this clock. No timers outlive the
// window. A queued reveal is not permission to activate an unseen control.
struct Overlay {
    using Time = std::chrono::steady_clock::time_point;
    bool visible = false;
    bool painted = false;
    bool diagnostics = false;
    Button hover = Button::none;
    Button pressed = Button::none;
    Button focus = Button::none;
    Button painted_focus = Button::none;
    Time hide_at{};

    void reveal(Time now) noexcept {
        visible = true;
        hide_at = now + std::chrono::seconds(2);
    }

    bool expire(Time now) noexcept {
        if (visible && !diagnostics && now >= hide_at && hover == Button::none &&
            pressed == Button::none && focus == Button::none) {
            *this = {};
            return true;
        }
        return false;
    }

    void on_paint(bool full_picture) noexcept {
        if (visible && full_picture) {
            painted = true;
            painted_focus = focus;
        }
    }

    void leave() noexcept {
        hover = pressed = Button::none;
    }

    // Keep keyboard navigation across a display change. The old coordinates
    // and painted selection are invalid until the new layout is drawn.
    void layout_changed() noexcept {
        leave();
        painted = false;
        painted_focus = Button::none;
    }

    bool move(Button target, Time now) noexcept {
        const bool redraw = !visible || hover != target;
        reveal(now);
        hover = target;
        return redraw;
    }

    void set_focus(Button next) noexcept {
        // A partial paint may already show a different selection. Even a
        // return to the same button needs fresh full-paint confirmation.
        painted_focus = Button::none;
        focus = next;
    }

    void down(Button target, Time now) noexcept {
        move(target, now);
        set_focus(Button::none);
        pressed = painted ? target : Button::none;
    }

    Button up(Button target, Time now) noexcept {
        move(target, now);
        const auto action = painted && pressed == target ? target : Button::none;
        pressed = Button::none;
        return action;
    }

    void tab(bool reverse, Time now, bool live = false) noexcept {
        reveal(now);
        pressed = Button::none;
        const auto first = reverse ? Button::exit : Button::windowed;
        const auto last = reverse ? Button::windowed : Button::exit;
        if (live && focus == first) {
            set_focus(Button::diagnostics);
        } else {
            set_focus(focus == Button::none ? first : focus == last ? Button::none : last);
        }
    }

    Button activate(Time now) noexcept {
        if (focus == Button::none) {
            tab(false, now);
            return Button::none;
        }
        return painted && painted_focus == focus ? focus : Button::none;
    }
};

// Defer native repositioning until outside the callback. A display change
// in fullscreen must not overwrite the user's windowed restore rectangle.
struct WindowState {
    Bounds saved{};
    bool fullscreen = false;
    bool toggle = false;
    bool display_changed = false;
    bool minimized = false;
    const char* interruption = nullptr;

    void request_toggle(bool key_repeat = false) noexcept {
        if (!key_repeat && !interruption) {
            toggle = !toggle;
        }
    }

    void stop(bool due_to_minimize = false) noexcept {
        if (!interruption) {
            interruption = due_to_minimize ? "player-minimized" : "player-cancelled";
        }
    }

    void resize(bool iconic, bool live) noexcept {
        if (iconic && !live) {
            stop(true);
        }
        if (live && minimized && !iconic) {
            display_changed = true;
        }
        minimized = iconic;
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
