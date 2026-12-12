// Windows-only presentation smoke. Substitute decoded BGRA pixels, never
// enumerate adapters, open a capture source or send input outside this HWND.
#define WIN32_LEAN_AND_MEAN
#define NOMINMAX
#include "live_playback.hpp"

#include <string_view>

namespace windows_video::decode_fixture {

struct PlayerWindowProbe {
    const PlayerWindow& player;
    HWND handle() const { return player.window_.handle; }
    bool diagnostics() const { return player.overlay_.diagnostics; }
    bool visible() const { return player.picture_.visible; }
    bool blitted() const { return player.frame_.blitted; }
    bool layout_pending() const { return player.state_.display_changed; }
    bool stall_timer(const MSG& msg) const {
        return msg.hwnd == handle() && msg.message == WM_TIMER && msg.wParam == player.stall_timer;
    }
};

} // namespace windows_video::decode_fixture

namespace {

using namespace windows_video;
using namespace windows_video::decode_fixture;
using live::Playback;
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
    playback.present(stream.tick, live::qpc_us(), decoded);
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
    require(EqualRect(&fullscreen, &monitor) && (GetWindowLongPtrW(hwnd, GWL_STYLE) & WS_POPUP),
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
    require(probe.visible() && probe.blitted(), "fresh-restore");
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
    const auto deadline = decoded + std::chrono::seconds(4);
    for (;;) {
        require(Clock::now() < deadline, "stall-timeout");
        MSG msg{};
        if (PeekMessageW(&msg, probe.handle(), WM_TIMER, WM_TIMER, PM_REMOVE)) {
            require(probe.visible() && probe.stall_timer(msg), "stall-message");
            DispatchMessageW(&msg);
            if (!probe.visible()) {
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
    require(probe.visible() && probe.blitted() && playback.progress.paints == 4, "stall-recovery");
    std::fputs("timer expiry, blank repaint, waiting controls and fresh picture passed\n", stderr);
}

void check_interrupt(Playback& playback, HWND hwnd, std::string_view mode) {
    try {
        if (mode == "eof") {
            playback.next();
        } else if (mode == "close") {
            require(PostMessageW(hwnd, WM_CLOSE, 0, 0) != 0, "post-close");
            playback.pump();
        } else if (mode == "disconnect") {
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
        playback.interrupt();
        return;
    } catch (const ReceivedMismatch& error) {
        require(mode == "eof" && std::string_view(error.stage) == "received-truncated", error.stage);
        playback.interrupt();
        return;
    }
    throw Failure{"missing-interruption", Exit::error};
}

void run(std::string_view mode) {
    const bool session = mode == "display-session";
    const bool display = session || mode == "display";
    Playback playback(session ? live::Source::display_session :
                      display ? live::Source::display : live::Source::synthetic);
    Playback::configure_dpi();
    playback.stream.bitrate = 8'000'000;
    playback.pixels.assign(present_reference::bgra_size, 0x80);
    sample(playback);
    require(playback.window.has_value(), "initial-window");
    const PlayerWindowProbe probe{*playback.window};
    const auto hwnd = probe.handle();
    require(IsWindowVisible(hwnd) && probe.visible() && probe.blitted(), "initial-paint");
    wchar_t title[128]{};
    const auto expected = session ? L"Stream I/O shared display (up to 65 minutes)"
        : display ? L"Stream I/O shared display" : L"Stream I/O synthetic player";
    require(GetWindowTextW(hwnd, title, ARRAYSIZE(title)) > 0 &&
            std::wstring_view(title) == expected, "window-title");
    if (mode == "recover" || display) {
        check_layout(playback, probe);
        check_stall(playback, probe);
        require(!playback.next(), "expected-end");
        playback.finish();
    } else {
        check_interrupt(playback, hwnd, mode);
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
    } catch (const windows_video::Failure& error) {
        std::fprintf(stderr, "window smoke failed at %s\n", error.stage);
    } catch (const windows_video::decode_fixture::ReceivedMismatch& error) {
        std::fprintf(stderr, "window smoke pipe failed at %s\n", error.stage);
    }
    return 1;
}
