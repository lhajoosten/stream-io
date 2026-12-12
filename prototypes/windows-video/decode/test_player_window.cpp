// Windows-only presentation smoke. Substitute decoded pixels and DXGI, never
// enumerate adapters, open a capture source or send input outside this HWND.
#define WIN32_LEAN_AND_MEAN
#define NOMINMAX
#include "../conversion/probe.hpp"
#include "live_playback.hpp"

#include <cstring>
#include <string_view>

namespace windows_video::decode_fixture {

// Exercise the real HWND, timers, controls, report pipe and cleanup with
// deterministic accepted, busy and lost-device responses. No GPU is opened.
struct MockPresenter {
    // Use real HWND and player lease checks, but a simulated slot clock
    // so the test never depends on scheduling precision on the CI runner.
    std::chrono::steady_clock::time_point slot_now{};
    auto slot_time() const noexcept { return slot_now; }
    GpuStatistics statistics;
    std::uint32_t serial = 0;
    HWND owner = nullptr;
    unsigned video_draws = 0;
    unsigned blanks = 0;
    enum class Pace { ready, jitter, timeout, restore, cancel, flood };
    Pace pace = Pace::ready;
    unsigned polls = 0;
    unsigned waits = 0;
    PresentOutcome outcome = PresentOutcome::accepted;
    bool skip_blank_once = false;
    bool resize_once = false;
    bool lose_device = false;
    bool lost = false;
    bool closed = false;
    bool closed_before_hwnd = false;

    bool failed() const noexcept { return lost; }
    const GpuError loss{"mock-device-loss", DXGI_ERROR_DEVICE_RESET};
    const GpuError& failure() const noexcept { return loss; }
    void close() noexcept {
        if (closed) return;
        closed_before_hwnd = owner && IsWindow(owner);
        closed = true;
    }

    GpuSlot wait_for_slot(std::chrono::milliseconds timeout) {
        using namespace std::chrono_literals;
        if (timeout == 0ms) {
            ++polls;
            return pace == Pace::ready ? GpuSlot::ready : GpuSlot::timeout;
        }
        if (timeout < 0ms || timeout > 16ms) throw Failure{"unbounded-wait", Exit::error};
        ++waits;
        if (pace == Pace::flood) return GpuSlot::messages;
        if (pace == Pace::restore) {
            ShowWindow(owner, SW_HIDE);
            ShowWindow(owner, SW_SHOWNOACTIVATE);
            return GpuSlot::ready;
        }
        if (pace == Pace::cancel) {
            if (!PostMessageW(owner, WM_CLOSE, 0, 0)) throw Failure{"post-wait-close", Exit::error};
            return GpuSlot::messages;
        }
        if (pace == Pace::jitter) {
            slot_now += std::min(timeout, 8ms);
            return GpuSlot::ready;
        }
        slot_now += timeout;
        return GpuSlot::timeout;
    }

    template<class Overlay, class Current>
    PresentOutcome draw(HWND hwnd, RECT client, player::Bounds fit, bool video,
                        Overlay overlay, bool needs_overlay, Current current,
                        std::uint32_t* video_id) noexcept {
        if (closed || lost || !current() || !fit.valid() ||
            fit.width() > client.right || fit.height() > client.bottom) return PresentOutcome::other;
        owner = hwnd;
        if (video) {
            ++video_draws;
            if (resize_once && video_id) {
                resize_once = false;
                // Simulate reentrant layout invalidation before submission,
                // even if the new client ends up at the original size.
                SendMessageW(hwnd, WM_SIZE, SIZE_RESTORED, MAKELPARAM(client.right, client.bottom));
                if (!current()) return PresentOutcome::other;
            }
            if (lose_device) {
                lost = true;
                return PresentOutcome::other;
            }
            if (outcome != PresentOutcome::accepted) return outcome;
        } else {
            ++blanks;
            if (skip_blank_once) {
                skip_blank_once = false;
                return PresentOutcome::readiness;
            }
        }
        if (needs_overlay) {
            const auto dc = GetDC(hwnd);
            if (!dc) return PresentOutcome::other;
            const bool ok = overlay(dc);
            if (!ReleaseDC(hwnd, dc) || !ok) return PresentOutcome::other;
        }
        const auto id = statistics.submitted(++serial);
        if (video_id && video) *video_id = id;
        else statistics.discontinuity();
        return PresentOutcome::accepted;
    }
};

using TestWindow = PlayerWindowFor<MockPresenter>;
struct PlayerWindowProbe {
    TestWindow& player;
    void reset_schedule() const { player.slots_ = {}; }
    HWND handle() const { return player.window_.handle; }
    bool diagnostics() const { return player.overlay_.diagnostics; }
    bool one_to_one() const { return player.state_.one_to_one; }
    player::Bounds sizing_button(int width) const {
        return button_bounds(player::Button::sizing, width, true, player.font_.scale);
    }
    bool visible() const { return player.picture_.visible; }
    live::Picture picture() const { return player.picture_; }
    bool blitted() const { return player.frame_.blitted; }
    bool layout_pending() const { return player.state_.display_changed; }
    bool borders(HDC dc, RECT client, player::Bounds fit) const {
        return TestWindow::draw_borders(dc, client, fit);
    }
    bool draw(HDC dc, RECT client, bool controls) const {
        player.overlay_.visible = controls;
        player.draw_video(dc, client);
        return blitted();
    }
    bool stall_timer(const MSG& msg) const {
        return msg.hwnd == handle() && msg.message == WM_TIMER && msg.wParam == player.stall_timer;
    }
};

} // namespace windows_video::decode_fixture

namespace {

using namespace windows_video;
using namespace windows_video::decode_fixture;
using Playback = live::PlaybackFor<MockPresenter>;
using Clock = Playback::Clock;

void require(bool ok, const char* stage) {
    if (!ok) {
        throw Failure{stage, Exit::error};
    }
}

void sample(Playback& playback, Clock::time_point decoded = Clock::now()) {
    auto& stream = playback.stream;
    stream.tick = static_cast<std::uint32_t>(stream.count++);
    playback.progress.submit(stream.tick);
    if (playback.gpu) {
        playback.gpu->slot_now = decoded;
        if (playback.window) playback.window->replacing();
    }
    playback.present(stream.tick, live::qpc_us(), decoded);
    if (playback.gpu && playback.gpu->statistics.pending()) {
        auto& gpu = *playback.gpu;
        gpu.statistics.observe(gpu.serial, 2 * gpu.serial);
    }
}

// Never sample the desktop. Use the same border, blit and overlay routines
// on a private bitmap so the intermediate state is deterministic.
struct Canvas {
    HDC dc = CreateCompatibleDC(nullptr);
    HBITMAP bitmap = nullptr;

    Canvas() = default;
    Canvas(const Canvas&) = delete;
    Canvas& operator=(const Canvas&) = delete;
    ~Canvas() {
        if (dc) DeleteDC(dc); // releases the selected bitmap and font
        if (bitmap) DeleteObject(bitmap);
    }

    void create(RECT client) {
        BITMAPINFO info{};
        info.bmiHeader.biSize = sizeof(BITMAPINFOHEADER);
        info.bmiHeader.biWidth = client.right;
        info.bmiHeader.biHeight = -client.bottom;
        info.bmiHeader.biPlanes = 1;
        info.bmiHeader.biBitCount = 32;
        void* bits = nullptr;
        require(dc != nullptr, "bars-dc");
        bitmap = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &bits, nullptr, 0);
        require(bitmap && bits && SelectObject(dc, bitmap) &&
                PatBlt(dc, 0, 0, client.right, client.bottom, WHITENESS), "bars-bitmap");
    }
};

void check_scaled_bars(Playback& playback, PlayerWindowProbe probe, PatternFrame& frame) {
    constexpr RECT client{0, 0, 1440, 900};
    constexpr auto fit = player::fit_picture(client.right, client.bottom);
    static_assert(fit.width() == 1440 && fit.height() == 810 && fit.top == 45);
    Canvas canvas;
    canvas.create(client);
    const auto dc = canvas.dc;
    for (const auto tick : {779u, 780u, 781u, 899u}) {
        frame.draw(tick);
        std::memcpy(playback.pixels.data(), frame.pixels(), playback.pixels.size());
        // Simulate small decode variations in a stationary strip. Adjacent
        // values 3/4 (or 252/251) differ by one but AND to 0 (or 248).
        // Alternate pairs so a stale frame also fails the next check.
        const auto low = static_cast<std::uint8_t>(tick == 780 || tick == 899 ? 3 : 7);
        const auto high = static_cast<std::uint8_t>(low + 1);
        for (int y = 1000; y < 1016; ++y) {
            auto* row = playback.pixels.data() + y * pattern_width * 4;
            for (int x = 0; x < pattern_width; ++x) {
                const auto delta = (x + y) % 2 ? low : high;
                for (int c = 0; c < 3; ++c) {
                    row[x * 4 + c] ^= delta;
                }
            }
        }
        require(SetStretchBltMode(dc, BLACKONWHITE) != 0, "bars-seed-mode");
        require(probe.draw(dc, client, tick == 899) && GetStretchBltMode(dc) == COLORONCOLOR,
                "bars-shrink");
        const auto y = fit.top + 1008 * fit.height() / pattern_height;
        for (const auto& bar : bar_samples) {
            const auto center = fit.left + bar.x * fit.width() / pattern_width;
            const auto color = RGB(bar.bgrx >> 16, bar.bgrx >> 8, bar.bgrx);
            for (int x = center - 8; x < center + 8; ++x) {
                const auto pixel = GetPixel(dc, x, y);
                require(pixel == (color ^ RGB(low, low, low)) || pixel == (color ^ RGB(high, high, high)),
                        "bars-mixed-color");
            }
        }
        require(GetPixel(dc, 0, fit.top - 1) == 0 && GetPixel(dc, 0, fit.bottom) == 0,
                "bars-scaled-letterbox");
    }
}

void check_pixel_size(Playback& playback, PlayerWindowProbe probe) {
    constexpr RECT client{0, 0, 2880, 1800};
    Canvas canvas;
    canvas.create(client);
    const auto dc = canvas.dc;
    std::fill(playback.pixels.begin(), playback.pixels.end(), std::uint8_t{0xff});
    playback.pixels[4] = 0; // blue channel of the second pixel
    constexpr auto white = RGB(255, 255, 255);
    require(!probe.one_to_one() && probe.draw(dc, client, false) &&
            GetPixel(dc, 0, 89) == 0 && GetPixel(dc, 0, 90) == white &&
            GetPixel(dc, 2879, 1709) == white && GetPixel(dc, 2879, 1710) == 0, "fit-2880");
    SendMessageW(probe.handle(), WM_KEYDOWN, VK_F8, 1);
    constexpr int left = (client.right - pattern_width) / 2;
    constexpr int top = (client.bottom - pattern_height) / 2;
    constexpr int last_x = left + pattern_width - 1;
    constexpr int last_y = top + pattern_height - 1;
    require(probe.one_to_one() && probe.draw(dc, client, false) &&
            GetPixel(dc, left, top) == white && GetPixel(dc, left + 1, top) == RGB(255, 255, 0) &&
            GetPixel(dc, left + 2, top) == white && GetPixel(dc, last_x, last_y) == white,
            "physical-pixels");
    require(GetPixel(dc, left - 1, top) == 0 && GetPixel(dc, left, top - 1) == 0 &&
            GetPixel(dc, last_x + 1, last_y) == 0 && GetPixel(dc, last_x, last_y + 1) == 0,
            "four-borders");
    SendMessageW(probe.handle(), WM_KEYDOWN, VK_F8, 1);
    require(!probe.one_to_one() && probe.draw(dc, client, false) &&
            GetPixel(dc, left - 1, top) == white && GetPixel(dc, left, top - 1) == white &&
            GetPixel(dc, last_x + 1, last_y) == white && GetPixel(dc, last_x, last_y + 1) == white,
            "fit-restored");
}

void check_bars(Playback& playback, PlayerWindowProbe probe) {
    constexpr RECT client{0, 0, 1920, 1200};
    constexpr auto fit = player::fit_picture(client.right, client.bottom);
    Canvas canvas;
    canvas.create(client);
    const auto dc = canvas.dc;

    const auto stable = [&] {
        // Below the counter, controls and moving rectangle. Use the fitted
        // picture's origin, not the client origin or the black letterbox.
        for (const auto& bar : bar_samples) {
            const auto expected = RGB(bar.bgrx >> 16, bar.bgrx >> 8, bar.bgrx);
            require(GetPixel(dc, fit.left + bar.x, fit.top + 1008) == expected, "fixed-bar");
        }
        require(GetPixel(dc, 0, 0) == 0 && GetPixel(dc, 0, client.bottom - 1) == 0, "letterbox");
    };
    PatternFrame frame(pattern_width, pattern_height);
    for (std::uint32_t tick = 1; tick <= 3; ++tick) {
        frame.draw(tick);
        std::memcpy(playback.pixels.data(), frame.pixels(), playback.pixels.size());
        sample(playback);
        require(probe.visible() && probe.blitted(), "bars-hwnd");
        if (tick > 1) {
            require(probe.borders(dc, client, fit), "bars-refresh");
            stable(); // catch an erase even if the following blit restores the bars
        }
        require(probe.draw(dc, client, tick == 3), "bars-draw");
        stable();
        if (tick < 3) {
            // Rectangle border reaches x=34 and the units digit gains its
            // top segment at tick 2. A frozen picture must fail here.
            constexpr auto white = RGB(255, 255, 255);
            require(GetPixel(dc, 34, fit.top + 832) == (tick == 1 ? white : 0) &&
                    GetPixel(dc, 1454, fit.top + 376) == (tick == 1 ? 0 : white), "bars-motion");
        }
    }
    check_scaled_bars(playback, probe, frame);
    check_pixel_size(playback, probe);
    std::fputs("fixed and scaled bars, border refresh, controls and motion passed\n", stderr);
}

void key(Playback& playback, WPARAM vk) {
    const auto hwnd = PlayerWindowProbe{*playback.window}.handle();
    require(PostMessageW(hwnd, WM_KEYDOWN, vk, 1) != 0, "post-key");
    playback.pump();
    // Navigation requires a painted selection before Enter or Space.
    require(UpdateWindow(hwnd) != 0, "update-controls");
}

RECT rectangle(HWND hwnd) {
    RECT rect{};
    require(GetWindowRect(hwnd, &rect) != 0, "get-bounds");
    return rect;
}

void check_layout(Playback& playback, PlayerWindowProbe probe) {
    const auto hwnd = probe.handle();
    MONITORINFO info{};
    info.cbSize = sizeof(info);
    require(GetMonitorInfoW(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONULL), &info) != 0, "monitor");
    const auto dpi = GetDpiForWindow(hwnd);
    const auto& monitor = info.rcMonitor;
    const auto& work = info.rcWork;
    const auto width = monitor.right - monitor.left;
    const auto height = monitor.bottom - monitor.top;
    std::fprintf(stderr, "monitor=%ldx%ld dpi=%u\n", width, height, dpi);
    require(dpi && AreDpiAwarenessContextsEqual(GetWindowDpiAwarenessContext(hwnd),
                                               DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2), "dpi");
    require(!probe.one_to_one(), "initial-fit");
    key(playback, VK_TAB);
    key(playback, VK_TAB);
    key(playback, VK_TAB);
    key(playback, VK_RETURN);
    require(probe.one_to_one(), "keyboard-sizing");
    key(playback, VK_SPACE);
    require(!probe.one_to_one(), "keyboard-fit");
    key(playback, VK_F8);
    SendMessageW(hwnd, WM_KEYDOWN, VK_F8, 1 | (1L << 30));
    require(probe.one_to_one(), "sizing-shortcut-repeat");

    RECT client{};
    require(GetClientRect(hwnd, &client) != 0, "sizing-client");
    const auto button = probe.sizing_button(client.right);
    const auto point = MAKELPARAM(button.left + button.width() / 2, button.top + button.height() / 2);
    SendMessageW(hwnd, WM_LBUTTONDOWN, MK_LBUTTON, point);
    SendMessageW(hwnd, WM_LBUTTONUP, 0, point);
    require(!probe.one_to_one() && playback.progress.accepted == 1, "pointer-fit");
    key(playback, VK_F8);
    require(SetWindowPos(hwnd, nullptr, work.left, work.top, work.right - work.left,
                         work.bottom - work.top, SWP_NOZORDER | SWP_NOACTIVATE) != 0, "resize");
    playback.pump();
    auto resized = rectangle(hwnd);
    require(EqualRect(&resized, &work) != 0, "resize-bounds");

    // Synchronous delivery keeps the RECT alive. Exercise the suggested
    // rectangle without changing the runner's display settings or actual DPI.
    RECT suggested = work;
    suggested.right -= (work.right - work.left) / 4;
    suggested.bottom -= (work.bottom - work.top) / 5;
    SendMessageW(hwnd, WM_DPICHANGED, MAKEWPARAM(144, 144), reinterpret_cast<LPARAM>(&suggested));
    resized = rectangle(hwnd);
    require(probe.layout_pending() && EqualRect(&resized, &suggested), "dpi-suggestion");
    playback.pump();
    const auto restored = rectangle(hwnd);
    require(!probe.layout_pending() && EqualRect(&restored, &suggested), "dpi-reconcile");

    key(playback, VK_F11);
    SendMessageW(hwnd, WM_DPICHANGED, MAKEWPARAM(96, 96), reinterpret_cast<LPARAM>(&suggested));
    const auto unchanged = rectangle(hwnd);
    require(probe.layout_pending() && EqualRect(&unchanged, &monitor), "fullscreen-dpi");
    playback.pump();
    SendMessageW(hwnd, WM_DISPLAYCHANGE, 32, MAKELPARAM(width, height));
    require(probe.layout_pending(), "display-change");
    playback.pump();
    const auto fullscreen = rectangle(hwnd);
    require(probe.one_to_one() && EqualRect(&fullscreen, &monitor) &&
            (GetWindowLongPtrW(hwnd, GWL_STYLE) & WS_POPUP),
            "fullscreen-bounds");
    key(playback, VK_F11);
    const auto windowed = rectangle(hwnd);
    require(EqualRect(&windowed, &restored) && !(GetWindowLongPtrW(hwnd, GWL_STYLE) & WS_POPUP),
            "windowed-bounds");

    ShowWindow(hwnd, SW_SHOWMINNOACTIVE);
    sample(playback);
    require(IsIconic(hwnd) && !probe.visible() && playback.progress.hidden == 1, "minimize");
    const auto delayed = Clock::now();
    ShowWindow(hwnd, SW_RESTORE);
    playback.pump();
    sample(playback, delayed);
    require(!IsIconic(hwnd) && !probe.visible() && playback.progress.hidden == 2, "late-restore");
    sample(playback);
    require(probe.one_to_one() && probe.visible() && probe.blitted(), "fresh-restore");
    std::fputs("resize, DPI hints, fullscreen, minimize and fresh restore passed\n", stderr);
}

void check_stall(Playback& playback, PlayerWindowProbe probe) {
    key(playback, VK_TAB);
    key(playback, VK_TAB);
    key(playback, VK_RETURN);
    require(probe.diagnostics(), "open-diagnostics");
    const auto decoded = Clock::now();
    sample(playback, decoded);
    require(probe.visible() && probe.blitted() && probe.diagnostics(), "before-stall");

    // Only dispatch real HWND timer messages. Calling playback.pump() or
    // forcing a paint here would mask a missing timer or missing repaint.
    const auto blanks = playback.gpu ? playback.gpu->blanks : 0u;
    if (playback.gpu) playback.gpu->skip_blank_once = true;
    const auto deadline = decoded + std::chrono::seconds(4);
    for (;;) {
        require(Clock::now() < deadline, "stall-timeout");
        MSG msg{};
        if (PeekMessageW(&msg, probe.handle(), WM_TIMER, WM_TIMER, PM_REMOVE)) {
            require(probe.stall_timer(msg), "stall-message");
            DispatchMessageW(&msg);
            // The first stale clear hits simulated backpressure. The next
            // real timer must retry it even with no incoming motion.
            if (!probe.visible() && (!playback.gpu || playback.gpu->blanks >= blanks + 2)) {
                break;
            }
        } else {
            Sleep(5);
        }
    }
    require(Clock::now() >= decoded + live::Picture::lifetime && !probe.blitted() &&
            !probe.diagnostics() && !GetUpdateRect(probe.handle(), nullptr, FALSE), "stall-clear");
    // Focus survived the layout change. The empty repaint must have
    // rearmed the local control without earning a video paint.
    key(playback, VK_SPACE);
    require(probe.diagnostics() && !probe.visible() && !probe.blitted(), "waiting-controls");
    sample(playback);
    require(probe.visible() && probe.blitted() && playback.progress.accepted == 4, "stall-recovery");
    std::fputs("timer expiry, blank repaint, waiting controls and fresh picture passed\n", stderr);
}

void check_interrupt(Playback& playback, HWND hwnd, std::string_view mode) {
    try {
        if (mode == "eof") {
            playback.next();
        } else if (mode == "pace-close" && playback.gpu) {
            PlayerWindowProbe{*playback.window}.reset_schedule();
            playback.gpu->pace = MockPresenter::Pace::cancel;
            sample(playback);
        } else if (mode == "close") {
            require(PostMessageW(hwnd, WM_CLOSE, 0, 0) != 0, "post-close");
            playback.pump();
        } else if (mode == "disconnect") {
            key(playback, VK_TAB);
            key(playback, VK_TAB);
            key(playback, VK_TAB);
            key(playback, VK_TAB);
            key(playback, VK_SPACE);
        } else {
            require(mode == "escape", "unknown-mode");
            key(playback, VK_ESCAPE);
        }
    } catch (const Failure& error) {
        require(mode != "eof" && std::string_view(error.stage) == "player-cancelled", error.stage);
        if (mode == "pace-close") {
            require(playback.gpu->waits == 1 && playback.gpu->video_draws == 1 &&
                    playback.progress.decoded == 1, "cancel-during-wait");
        }
        playback.interrupt();
        return;
    } catch (const ReceivedMismatch& error) {
        require(mode == "eof" && std::string_view(error.stage) == "received-truncated", error.stage);
        playback.interrupt();
        return;
    }
    throw Failure{"missing-interruption", Exit::error};
}

void check_gpu_drop(Playback& playback, PlayerWindowProbe probe) {
    auto& gpu = *playback.gpu;
    const auto previous = probe.picture();
    gpu.outcome = PresentOutcome::busy;
    sample(playback);
    const auto dropped = gpu.video_draws;
    require(RedrawWindow(probe.handle(), nullptr, nullptr, RDW_INVALIDATE | RDW_UPDATENOW) &&
            previous.visible && probe.visible() && probe.picture().tick == previous.tick &&
            probe.picture().expires == previous.expires && gpu.video_draws == dropped &&
            !gpu.blanks && playback.progress.skipped == 1 && playback.progress.accepted == 1,
            "busy-redraw");
    gpu.outcome = PresentOutcome::accepted;
    sample(playback);
    require(probe.visible() && probe.picture().tick == 2 && playback.progress.accepted == 2,
            "busy-recovery");
    require(RedrawWindow(probe.handle(), nullptr, nullptr, RDW_INVALIDATE | RDW_UPDATENOW) &&
            gpu.video_draws > dropped + 1 && playback.progress.accepted == 2,
            "incidental-credit");
    sample(playback, Clock::now() - live::Picture::lifetime);
    require(playback.progress.superseded == 1 && playback.progress.accepted == 2 &&
            gpu.polls == 3 && !gpu.waits, "stale-credit");

    // A briefly busy slot recovers once. A persistent delay never submits
    // this tick and cannot leak its staged texture into an incidental paint.
    // Exclude the fixture's unrelated HWND startup time from this sequence.
    probe.reset_schedule();
    gpu.pace = MockPresenter::Pace::jitter;
    sample(playback);
    const auto fresh = probe.picture();
    const auto draws = gpu.video_draws;
    require(fresh.tick == 4 && gpu.waits == 1 && playback.progress.accepted == 3, "pace-jitter");
    probe.reset_schedule();
    gpu.pace = MockPresenter::Pace::timeout;
    sample(playback);
    require(RedrawWindow(probe.handle(), nullptr, nullptr, RDW_INVALIDATE | RDW_UPDATENOW) &&
            probe.picture().expires == fresh.expires && probe.picture().tick == fresh.tick &&
            gpu.video_draws == draws && gpu.waits == 2 && playback.progress.skipped == 2,
            "pace-timeout");
    gpu.pace = MockPresenter::Pace::ready;
    gpu.outcome = PresentOutcome::occluded;
    sample(playback);
    gpu.outcome = PresentOutcome::accepted;
    gpu.resize_once = true;
    sample(playback);
    require(!gpu.resize_once && playback.progress.accepted == 3, "reentrant-layout-credit");
    sample(playback);
    require(probe.picture().tick == 8 && gpu.polls == 8 && gpu.waits == 2 &&
            playback.progress.skipped == 4 && playback.progress.accepted == 4, "pace-recovery");

    // A signal cannot revive a tick decoded before a hide/restore in the wait.
    const auto submitted = gpu.video_draws;
    probe.reset_schedule();
    gpu.pace = MockPresenter::Pace::restore;
    sample(playback, Clock::now() - std::chrono::milliseconds(10));
    require(!probe.visible() && gpu.video_draws == submitted && gpu.waits == 3 &&
            playback.progress.hidden == 1, "pace-restore");

    probe.reset_schedule();
    gpu.pace = MockPresenter::Pace::flood;
    sample(playback);
    require(gpu.video_draws == submitted && gpu.statistics.waits.count == 9 &&
            gpu.statistics.expired == 1 && gpu.statistics.wake_limit == 1 &&
            gpu.statistics.observed == playback.progress.accepted, "pace-receipt");
}

void check_gpu_loss(Playback& playback) {
    playback.gpu->lose_device = true;
    try {
        sample(playback);
    } catch (const GpuError& error) {
        require(error.device_lost() && playback.progress.accepted == 1 &&
                playback.progress.decoded == 1, "loss-credit");
        playback.interrupt();
        return;
    }
    throw Failure{"missing-device-loss", Exit::error};
}

void run(std::string_view mode) {
    const bool gpu = mode.substr(0, 4) == "gpu-";
    if (gpu) mode.remove_prefix(4);
    const bool session = mode == "display-session";
    const bool display = session || mode == "display";
    Playback playback(gpu ? live::Source::synthetic_d3d11 :
                      session ? live::Source::display_session :
                      display ? live::Source::display : live::Source::synthetic);
    Playback::configure_dpi();
    playback.stream.bitrate = 8'000'000;
    if (!gpu) playback.pixels.assign(present_reference::bgra_size, 0x80);
    sample(playback);
    require(playback.window.has_value(), "initial-window");
    const PlayerWindowProbe probe{*playback.window};
    const auto hwnd = probe.handle();
    require(IsWindowVisible(hwnd) && probe.visible() && probe.blitted(), "initial-paint");
    wchar_t title[128]{};
    const auto expected = gpu ? L"Stream I/O synthetic player (D3D11)"
#ifdef STREAM_IO_DESKTOP_1440
        : session ? L"Stream I/O shared display (experimental 1440p, up to 65 minutes)"
        : display ? L"Stream I/O shared display (experimental 1440p)" : L"Stream I/O synthetic player";
#else
        : session ? L"Stream I/O shared display (up to 65 minutes)"
        : display ? L"Stream I/O shared display" : L"Stream I/O synthetic player";
#endif
    require(GetWindowTextW(hwnd, title, ARRAYSIZE(title)) > 0 &&
            std::wstring_view(title) == expected, "window-title");
    if (mode == "recover" || display || mode == "bars" || mode == "drop") {
        if (mode == "drop") {
            require(gpu, "drop-mode");
            check_gpu_drop(playback, probe);
        } else if (mode == "bars") {
            check_bars(playback, probe);
        } else {
            check_layout(playback, probe);
            check_stall(playback, probe);
            if (display) {
                key(playback, VK_F8); // return from the restored 1:1 view to Fit
                check_pixel_size(playback, probe);
            }
        }
        require(!playback.next(), "expected-end");
        playback.finish();
        playback.report_done();
    } else if (gpu && mode == "loss") {
        check_gpu_loss(playback);
    } else {
        check_interrupt(playback, hwnd, mode);
    }
    if (gpu) {
        require(playback.gpu->closed && playback.gpu->closed_before_hwnd &&
                playback.pixels.empty(), "gpu-teardown");
    }
    WNDCLASSW cls{};
    require(!playback.window && !IsWindow(hwnd) &&
            !GetClassInfoW(GetModuleHandleW(nullptr), present_reference::window_class, &cls),
            "window-teardown");
}

} // namespace

int main(int argc, char** argv) {
    try {
        require(argc == 2, "expected-mode");
        run(argv[1]);
        return 0;
    } catch (const windows_video::decode_fixture::GpuError& error) {
        std::fprintf(stderr, "window smoke GPU failed at %s\n", error.what());
    } catch (const windows_video::Failure& error) {
        std::fprintf(stderr, "window smoke failed at %s\n", error.stage);
    } catch (const windows_video::decode_fixture::ReceivedMismatch& error) {
        std::fprintf(stderr, "window smoke pipe failed at %s\n", error.stage);
    }
    return 1;
}
