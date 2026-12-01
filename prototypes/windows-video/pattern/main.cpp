#include "display.hpp"
#include "pattern.hpp"

#include <iostream>
#include <stdexcept>
#include <string_view>

namespace {

using windows_video::PatternCounts;
using windows_video::PatternFrame;
using windows_video::PatternSchedule;

constexpr wchar_t window_class_name[] = L"StreamIOFeasibilityPattern";
constexpr int smoke_width = 320;
constexpr int smoke_height = 180;

std::runtime_error windows_error(const char* operation) {
    const DWORD code = GetLastError();
    return std::runtime_error(std::string(operation) + " win32=" + std::to_string(code));
}

std::uint64_t qpc_frequency() {
    LARGE_INTEGER value{};
    if (!QueryPerformanceFrequency(&value) || value.QuadPart <= 0) {
        throw std::runtime_error("QueryPerformanceFrequency failed");
    }
    return static_cast<std::uint64_t>(value.QuadPart);
}

std::uint64_t qpc_now() {
    LARGE_INTEGER value{};
    if (!QueryPerformanceCounter(&value) || value.QuadPart < 0) {
        throw std::runtime_error("QueryPerformanceCounter failed");
    }
    return static_cast<std::uint64_t>(value.QuadPart);
}

class DeadlineTimer {
public:
    DeadlineTimer()
        : timer_(CreateWaitableTimerExW(nullptr, nullptr, CREATE_WAITABLE_TIMER_HIGH_RESOLUTION,
                                        SYNCHRONIZE | TIMER_MODIFY_STATE)) {
        if (!timer_) {
            throw windows_error("CreateWaitableTimerExW");
        }
    }

    ~DeadlineTimer() { CloseHandle(timer_); }
    DeadlineTimer(const DeadlineTimer&) = delete;
    DeadlineTimer& operator=(const DeadlineTimer&) = delete;

    void wait(std::uint64_t until_deadline, std::uint64_t frequency) const {
        // The schedule waits at most one tick. Round up to relative 100 ns units.
        constexpr std::uint64_t units_per_second = 10'000'000;
        const auto units = (until_deadline * units_per_second + frequency - 1) / frequency;
        LARGE_INTEGER delay{};
        delay.QuadPart = -static_cast<LONGLONG>(units);
        if (!SetWaitableTimer(timer_, &delay, 0, nullptr, nullptr, FALSE)) {
            throw windows_error("SetWaitableTimer");
        }
        const DWORD result =
            MsgWaitForMultipleObjectsEx(1, &timer_, 250, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
        if (result == WAIT_FAILED) {
            throw windows_error("MsgWaitForMultipleObjectsEx");
        }
        if (result != WAIT_OBJECT_0 && result != WAIT_OBJECT_0 + 1) {
            throw std::runtime_error("deadline timer or window wait did not signal");
        }
    }

private:
    HANDLE timer_;
};

enum class Stop { running, cancelled, display_changed, paint_failed };

struct WindowState {
    PatternFrame frame;
    BITMAPINFO bitmap{};
    Stop stop = Stop::running;
    bool active = false;

    WindowState(int width, int height) : frame(width, height) {
        auto& header = bitmap.bmiHeader;
        header.biSize = sizeof(header);
        header.biWidth = width;
        header.biHeight = -height;
        header.biPlanes = 1;
        header.biBitCount = 32;
        header.biCompression = BI_RGB;
    }

    bool blit(HDC dc) const noexcept {
        const int width = frame.width();
        const int height = frame.height();
        const int copied = StretchDIBits(dc, 0, 0, width, height, 0, 0, width, height,
                                         frame.pixels(), &bitmap, DIB_RGB_COLORS, SRCCOPY);
        const BOOL flushed = GdiFlush();
        return copied > 0 && flushed != FALSE;
    }
};

LRESULT CALLBACK pattern_window_proc(HWND window, UINT message, WPARAM wparam,
                                     LPARAM lparam) noexcept {
    // CreateWindowExW passes a live WindowState. Its owning window is destroyed
    // on this same thread before the state, and callbacks never throw.
    if (message == WM_NCCREATE) {
        const auto* create = reinterpret_cast<const CREATESTRUCTW*>(lparam);
        SetLastError(ERROR_SUCCESS);
        if (SetWindowLongPtrW(window, GWLP_USERDATA,
                              reinterpret_cast<LONG_PTR>(create->lpCreateParams)) == 0 &&
            GetLastError() != ERROR_SUCCESS) {
            return FALSE;
        }
    }
    auto* state = reinterpret_cast<WindowState*>(GetWindowLongPtrW(window, GWLP_USERDATA));
    if (state) {
        switch (message) {
        case WM_CLOSE:
        case WM_KEYDOWN:
            if (message == WM_CLOSE || wparam == VK_ESCAPE) {
                if (state->stop == Stop::running) {
                    state->stop = Stop::cancelled;
                }
                return 0;
            }
            break;
        case WM_DISPLAYCHANGE:
        case WM_DPICHANGED:
            if (state->active && state->stop == Stop::running) {
                state->stop = Stop::display_changed;
            }
            return 0;
        case WM_ERASEBKGND:
            return 1; // The frame covers the client area.
        case WM_PAINT: {
            PAINTSTRUCT paint{};
            const HDC dc = BeginPaint(window, &paint);
            const bool ok = dc && (IsRectEmpty(&paint.rcPaint) || state->blit(dc));
            EndPaint(window, &paint);
            if (!ok && state->stop == Stop::running) {
                state->stop = Stop::paint_failed;
            }
            return 0;
        }
        }
    }
    return DefWindowProcW(window, message, wparam, lparam);
}

class WindowClass {
public:
    WindowClass() {
        WNDCLASSW description{};
        description.lpfnWndProc = pattern_window_proc;
        description.hInstance = instance_;
        description.hCursor = LoadCursorW(nullptr, IDC_ARROW);
        description.lpszClassName = window_class_name;
        if (!RegisterClassW(&description)) {
            throw windows_error("RegisterClassW");
        }
    }

    ~WindowClass() { UnregisterClassW(window_class_name, instance_); }
    WindowClass(const WindowClass&) = delete;
    WindowClass& operator=(const WindowClass&) = delete;

    HINSTANCE instance() const noexcept { return instance_; }

private:
    HINSTANCE instance_ = GetModuleHandleW(nullptr);
};

MONITORINFOEXW monitor_info(HMONITOR monitor) {
    MONITORINFOEXW info{};
    info.cbSize = sizeof(info);
    // GetMonitorInfoW uses cbSize to recognize the extended structure.
    if (!monitor || !GetMonitorInfoW(monitor, reinterpret_cast<MONITORINFO*>(&info))) {
        throw std::runtime_error("GetMonitorInfoW could not identify the window monitor");
    }
    return info;
}

RECT smoke_bounds() {
    const auto primary = monitor_info(MonitorFromPoint({0, 0}, MONITOR_DEFAULTTOPRIMARY));
    const auto& work = primary.rcWork;
    if (work.right - work.left <= smoke_width || work.bottom - work.top <= smoke_height) {
        throw std::runtime_error("primary monitor work area is too small for a windowed smoke");
    }
    const LONG x = work.left + (work.right - work.left - smoke_width) / 2;
    const LONG y = work.top + (work.bottom - work.top - smoke_height) / 2;
    return {x, y, x + smoke_width, y + smoke_height};
}

class PatternWindow {
public:
    PatternWindow(RECT bounds, bool fullscreen)
        : bounds_(bounds), state_(bounds.right - bounds.left, bounds.bottom - bounds.top) {
        window_ = CreateWindowExW(fullscreen ? WS_EX_TOPMOST : 0, window_class_name,
                                  L"Stream I/O synthetic video pattern", WS_POPUP, bounds.left,
                                  bounds.top, state_.frame.width(), state_.frame.height(), nullptr,
                                  nullptr, window_class_.instance(), &state_);
        if (!window_) {
            throw windows_error("CreateWindowExW");
        }
    }

    ~PatternWindow() { DestroyWindow(window_); }
    PatternWindow(const PatternWindow&) = delete;
    PatternWindow& operator=(const PatternWindow&) = delete;

    void validate_monitor(std::wstring_view selected_device) const {
        const auto info = monitor_info(MonitorFromWindow(window_, MONITOR_DEFAULTTONULL));
        if (info.szDevice != selected_device || !EqualRect(&info.rcMonitor, &bounds_)) {
            throw std::runtime_error("fullscreen placement does not match the selected output");
        }
        validate_bounds();
    }

    void show(bool fullscreen) {
        state_.active = true;
        ShowWindow(window_, fullscreen ? SW_SHOW : SW_SHOWNOACTIVATE);
        if (!IsWindowVisible(window_)) {
            throw std::runtime_error("pattern window did not become visible");
        }
    }

    Stop dispatch() {
        MSG message{};
        // Keep checking the schedule even when the thread has many queued messages.
        for (unsigned count = 0; count < 64 && state_.stop == Stop::running &&
                                 PeekMessageW(&message, nullptr, 0, 0, PM_REMOVE);
             ++count) {
            if (message.message == WM_QUIT) {
                state_.stop = Stop::cancelled;
                break;
            }
            TranslateMessage(&message);
            DispatchMessageW(&message);
        }
        return state_.stop;
    }

    void draw(std::uint32_t tick) {
        validate_bounds();
        state_.frame.draw(tick);
        const HDC dc = GetDC(window_);
        if (!dc) {
            throw std::runtime_error("GetDC failed for the pattern window");
        }
        const bool ok = state_.blit(dc);
        const int released = ReleaseDC(window_, dc);
        if (!ok || released != 1) {
            throw std::runtime_error("pattern window drawing failed");
        }
    }

private:
    void validate_bounds() const {
        RECT outer{};
        RECT client{};
        if (!GetWindowRect(window_, &outer) || !GetClientRect(window_, &client)) {
            throw windows_error("read pattern window bounds");
        }
        if (!EqualRect(&outer, &bounds_) || client.right != state_.frame.width() ||
            client.bottom != state_.frame.height()) {
            throw std::runtime_error("pattern window physical bounds changed");
        }
    }

    RECT bounds_;
    WindowState state_;
    WindowClass window_class_;
    HWND window_ = nullptr;
};

void print_phase(const wchar_t* name, PatternCounts counts, std::uint64_t elapsed) {
    std::wcout << L"phase=" << name << L" ticks_drawn=" << counts.drawn
               << L" ticks_skipped=" << counts.skipped << L" elapsed_qpc=" << elapsed << L'\n';
}

void print_summary(const wchar_t* status, const PatternSchedule& schedule,
                   std::uint64_t elapsed, std::uint64_t frequency, unsigned warmup_seconds) {
    const auto warmup = std::min(elapsed, warmup_seconds * frequency);
    print_phase(L"warmup", schedule.warmup(), warmup);
    print_phase(L"measured", schedule.measured(), std::min(elapsed, schedule.duration()) - warmup);
    std::wcout << L"status=" << status << L" elapsed_qpc=" << elapsed
               << L" elapsed_ms=" << elapsed / frequency * 1000 +
                                         (elapsed % frequency) * 1000 / frequency
               << L'\n';
}

int run_pattern(RECT bounds, std::wstring_view selected_device) {
    const bool fullscreen = !selected_device.empty();
    const unsigned warmup = fullscreen ? 5 : 0;
    const unsigned measured = fullscreen ? 10 : 1;
    const auto frequency = qpc_frequency();
    PatternSchedule schedule(frequency, warmup, measured);
    const DeadlineTimer timer;
    PatternWindow window(bounds, fullscreen);
    if (fullscreen) {
        window.validate_monitor(selected_device);
    }
    std::wcout << L"mode=" << (fullscreen ? L"fullscreen" : L"smoke")
               << L" width=" << bounds.right - bounds.left << L" height=" << bounds.bottom - bounds.top
               << L" rate_hz=" << windows_video::pattern_rate << L" warmup_s=" << warmup
               << L" measured_s=" << measured << L'\n';
    const auto start = qpc_now();
    std::wcout << L"start qpc_frequency=" << frequency << L" pattern_start_qpc=" << start << std::endl;

    const wchar_t* status = L"completed";
    int result = 0;
    std::uint64_t elapsed = 0;
    const auto sample_elapsed = [&] {
        const auto now = qpc_now();
        if (now < start || now - start < elapsed) {
            throw std::runtime_error("QPC moved backwards");
        }
        elapsed = now - start;
    };

    try {
        window.show(fullscreen);
        while (true) {
            const Stop stop = window.dispatch();
            sample_elapsed();
            if (stop == Stop::cancelled) {
                status = L"cancelled";
                result = 3;
                break;
            }
            if (stop == Stop::display_changed) {
                throw std::runtime_error("display settings or window DPI changed while rendering");
            }
            if (stop == Stop::paint_failed) {
                throw std::runtime_error("pattern window WM_PAINT failed");
            }
            schedule.advance(elapsed, [&](std::uint32_t tick) { window.draw(tick); });
            if (elapsed >= schedule.duration()) {
                break;
            }
            sample_elapsed();
            const auto deadline = schedule.next_deadline();
            if (elapsed < deadline) {
                timer.wait(deadline - elapsed, frequency);
            }
        }
    } catch (const std::exception&) {
        print_summary(L"error", schedule, elapsed, frequency, warmup);
        throw;
    }
    print_summary(status, schedule, elapsed, frequency, warmup);
    return result;
}

} // namespace

int wmain(int argc, wchar_t** argv) {
    const std::wstring_view command = argc > 1 ? argv[1] : L"";
    const bool smoke = argc == 2 && command == L"--smoke";
    const bool list = argc == 2 && command == L"--list-outputs";
    const bool fullscreen = argc == 3 && command == L"--fullscreen" && argv[2][0] != L'\0';
    if (!smoke && !list && !fullscreen) {
        std::cerr << "usage: video-pattern --list-outputs | --smoke | --fullscreen <output>\n";
        return 2;
    }

    try {
        // All window and monitor calls use physical pixels on this UI thread.
        if (!SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2)) {
            throw windows_error("SetThreadDpiAwarenessContext");
        }
        if (smoke) {
            return run_pattern(smoke_bounds(), {});
        }
        const auto outputs = windows_video::active_outputs();
        if (list) {
            if (outputs.empty()) {
                throw std::runtime_error("no active display outputs");
            }
            for (const auto& output : outputs) {
                windows_video::print_output(output);
            }
            return 0;
        }
        const windows_video::PatternOutput* selected = nullptr;
        for (const auto& output : outputs) {
            if (output.device == argv[2]) {
                if (selected) {
                    throw std::runtime_error("selected output is mirrored or ambiguous");
                }
                selected = &output;
            }
        }
        if (!selected) {
            throw std::runtime_error("selected output is unavailable; use --list-outputs");
        }
        windows_video::print_output(*selected);
        return run_pattern(windows_video::pattern_output_bounds(*selected), selected->device);
    } catch (const std::exception& error) {
        std::cerr << "error: " << error.what() << '\n';
        return 1;
    }
}
