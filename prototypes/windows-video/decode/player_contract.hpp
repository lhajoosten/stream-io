#pragma once

#include "../present/nv12_reference.hpp"

#include <algorithm>
#include <array>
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
    // Preserve the whole encoded canvas, including any source padding.
    constexpr std::int64_t columns = present_reference::width;
    constexpr std::int64_t rows = present_reference::visible_height;
    const auto w = std::min<std::int64_t>(width, (height * columns + rows / 2) / rows);
    const auto h = std::min<std::int64_t>(height, (width * rows + columns / 2) / columns);
    const int x = (width - static_cast<int>(w)) / 2;
    const int y = (height - static_cast<int>(h)) / 2;
    return {x, y, x + static_cast<int>(w), y + static_cast<int>(h)};
}

enum class Sizing { fit, one_to_one, fit_down };

struct Layout {
    Bounds picture;
    Sizing sizing;
};

// In 1:1 all four edges may need clearing. Assign the corners to the
// horizontal strips so every pixel outside the picture is cleared once.
constexpr std::array<Bounds, 4> picture_borders(int width, int height, Bounds fit) {
    return {{{0, 0, width, fit.top}, {0, fit.bottom, width, height},
             {0, fit.top, fit.left, fit.bottom}, {fit.right, fit.top, width, fit.bottom}}};
}

constexpr int minimum_width = 400;
constexpr int minimum_height = 240;
constexpr unsigned base_dpi = 96;

constexpr bool usable_window(Bounds current, Bounds work) {
    return current.width() >= minimum_width && current.height() >= minimum_height &&
           current.left >= work.left && current.top >= work.top &&
           current.right <= work.right && current.bottom <= work.bottom;
}

// Scaling an extent never scales a monitor's origin. Work and window
// coordinates are already physical screen pixels in per-monitor v2 mode.
constexpr int scaled(int pixels, unsigned dpi, unsigned from = base_dpi) {
    if (pixels <= 0 || !from || !dpi) {
        return 0;
    }
    const auto value = (static_cast<std::int64_t>(pixels) * dpi + from / 2) / from;
    return static_cast<int>(std::min<std::int64_t>(value, (std::numeric_limits<int>::max)()));
}

constexpr Bounds restore(Bounds saved, Bounds work, unsigned from = base_dpi,
                         unsigned dpi = base_dpi, unsigned control_dpi = base_dpi) {
    if (work.width() < minimum_width || work.height() < minimum_height) {
        return {};
    }
    const int min_w = std::clamp(scaled(minimum_width, control_dpi), minimum_width, work.width());
    const int min_h = std::clamp(scaled(minimum_height, control_dpi), minimum_height, work.height());
    const int w = std::clamp(scaled(saved.width(), dpi, from), min_w, work.width());
    const int h = std::clamp(scaled(saved.height(), dpi, from), min_h, work.height());
    const int x = std::clamp(saved.left, work.left, work.right - w);
    const int y = std::clamp(saved.top, work.top, work.bottom - h);
    return {x, y, x + w, y + h};
}

enum class Button { none, windowed, diagnostics, sizing, exit };
constexpr std::array buttons{Button::windowed, Button::diagnostics, Button::sizing, Button::exit};

// Same client coordinates for drawing and hit testing. No child windows,
// reserved strip or change to the picture's fit when the controls appear.
constexpr Bounds button_bounds(Button button, int width, bool live = false,
                               unsigned dpi = base_dpi) {
    if (live) {
        constexpr int count = static_cast<int>(buttons.size());
        const int unit = std::min(width / count, scaled(160, dpi));
        const int inset = scaled(2, dpi);
        if (unit <= 2 * inset || button == Button::none) {
            return {};
        }
        int x = (width - count * unit) / 2;
        for (auto action : buttons) {
            if (button == action) {
                return {x + inset, scaled(8, dpi), x + unit - inset, scaled(44, dpi)};
            }
            x += unit;
        }
        return {};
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

constexpr Button hit_test(int width, int x, int y, bool live = false, unsigned dpi = base_dpi) {
    for (auto button : buttons) {
        const auto rect = button_bounds(button, width, live, dpi);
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

    void on_paint(bool full_client) noexcept {
        if (visible && full_client) {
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
        bool next = focus == Button::none;
        for (std::size_t i = 0; i < buttons.size(); ++i) {
            const auto action = buttons[reverse ? buttons.size() - 1 - i : i];
            if (!live && action != Button::windowed && action != Button::exit) continue;
            if (next) {
                set_focus(action);
                return;
            }
            next = focus == action;
        }
        set_focus(Button::none);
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
    unsigned saved_dpi = base_dpi;
    bool fullscreen = false;
    bool one_to_one = false;
    bool toggle = false;
    bool display_changed = false;
    bool minimized = false;
    const char* interruption = nullptr;

    // Per-monitor v2 supplies physical client pixels. Scale only the UI.
    // Keep the user's choice across a smaller window, minimize or DPI move.
    constexpr Layout layout(int width, int height) const {
        constexpr int w = present_reference::width;
        constexpr int h = present_reference::visible_height;
        if (one_to_one && width >= w && height >= h) {
            const int x = (width - w) / 2;
            const int y = (height - h) / 2;
            return {{x, y, x + w, y + h}, Sizing::one_to_one};
        }
        return {fit_picture(width, height), one_to_one ? Sizing::fit_down : Sizing::fit};
    }

    void request_toggle(bool key_repeat = false) noexcept {
        if (!key_repeat && !interruption) {
            toggle = !toggle;
        }
    }

    void stop(bool due_to_minimize = false) noexcept {
        if (!interruption) {
            interruption = due_to_minimize ? "player-minimized" : "player-cancelled";
            toggle = false;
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

    Bounds update(Bounds current, Bounds monitor, Bounds work,
                  unsigned dpi = base_dpi, unsigned control_dpi = base_dpi) {
        display_changed = false;
        if (!fullscreen) {
            saved = current;
            saved_dpi = dpi;
        }
        if (toggle) {
            fullscreen = !fullscreen;
            toggle = false;
        }
        return fullscreen ? monitor : restore(saved, work, saved_dpi, dpi, control_dpi);
    }
};

// Only a simple clip covering the entire client can count as a new paint.
// Resize, expose and other incidental paints can have a smaller clip.
constexpr bool complete_paint(Bounds client, Bounds clip, bool simple) {
    return client.valid() && simple &&
           clip.left == client.left && clip.top == client.top &&
           clip.right == client.right && clip.bottom == client.bottom;
}

constexpr bool complete_blit(Bounds client, Bounds clip, bool simple, int rows) {
    return rows > 0 && complete_paint(client, clip, simple);
}

} // namespace windows_video::decode_fixture::player
