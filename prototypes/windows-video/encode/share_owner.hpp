#pragma once

#include "display_owner.hpp"
#include "share_policy.hpp"

#include <dwmapi.h>
#include <thread>

namespace windows_video::display::share {

// One local host supervisor holds the only writer open. Its exit or
// unexpected traffic invalidates the grant even while there are no pictures.
// Check for available bytes before bounded reads. No other thread reads stdin.
class Supervisor {
public:
    explicit Supervisor(ShareDuration duration = ShareDuration::trial) : duration_(duration) {
        DWORD flags = 0;
        if (!input_ || input_ == INVALID_HANDLE_VALUE || GetFileType(input_) != FILE_TYPE_PIPE ||
            !GetNamedPipeInfo(input_, &flags, nullptr, nullptr, nullptr) ||
            (flags & PIPE_TYPE_MESSAGE)) {
            throw Failure{"share-control-pipe", Exit::usage};
        }
        const auto start = GetTickCount64();
        DWORD used = 0;
        while (used < greeting_size) {
            if (GetTickCount64() - start >= 5'000) {
                throw Failure{"share-control-timeout", Exit::error};
            }
            const auto count = available();
            if (!count) {
                Sleep(1);
                continue;
            }
            DWORD received = 0;
            if (count > greeting_size - used ||
                !ReadFile(input_, greeting_ + used, count, &received, nullptr) || !received) {
                throw Failure{"share-control-read", Exit::error};
            }
            used += received;
        }
        if (hint().empty()) throw Failure{"share-control-format", Exit::usage};
        verify();
    }

    ShareDuration duration() const { return duration_; }
    bool test_series() const { return std::string_view(greeting_, 6) == "T1415 "; }
    std::string_view hint() const { return peer_hint({greeting_, greeting_size}, duration_); }
    void verify() const {
        if (available()) throw Failure{"share-control-extra", Exit::error};
    }

private:
    DWORD available() const {
        DWORD count = 0;
        if (!PeekNamedPipe(input_, nullptr, 0, nullptr, &count, nullptr)) {
            throw Failure{"share-control-ended", Exit::error};
        }
        return count;
    }

    const ShareDuration duration_;
    HANDLE input_ = GetStdHandle(STD_INPUT_HANDLE); // borrowed for this process only
    char greeting_[greeting_size]{};
};

inline void require_interactive_desktop() {
    require_local_session();
    BOOL interactive = FALSE;
    if (!GetUserObjectInformationW(GetThreadDesktop(GetCurrentThreadId()), UOI_IO, &interactive,
                                   sizeof(interactive), nullptr) || !interactive) {
        throw Failure{"share-interactive-desktop", Exit::unsupported};
    }
}

// Created, pumped and destroyed on one dedicated UI thread. Keep this
// topmost control fixed on the selected monitor so the owner can identify
// it even among identical displays. No dragging or modal system menu.
class Window {
public:
    Window(Consent& consent, HMONITOR monitor, bool automatic) : consent_(consent), monitor_(monitor) { requested_ = automatic; }
    Window(const Window&) = delete;
    Window& operator=(const Window&) = delete;
    ~Window() {
        if (window_) DestroyWindow(window_);
        if (font_) DeleteObject(font_);
        if (registered_) UnregisterClassW(class_name, instance_);
    }

    void run(const Request& request, FrameSize size, std::string_view hint,
             const std::atomic<bool>& closing, const std::atomic<bool>& duplicating) {
        const auto& selection = request.selection;
        require_interactive_desktop();
        MONITORINFOEXW info{};
        info.cbSize = sizeof(info);
        if (!GetMonitorInfoW(monitor_, &info) ||
            !host_routing::exact_display(local_name(info.szDevice), selection.display)) {
            throw Failure{"share-monitor", Exit::unsupported};
        }
        work_ = info.rcWork;
        const std::wstring name(selection.display.begin(), selection.display.end());
        const std::wstring peer(hint.begin(), hint.end());
        wchar_t prompt[512]{};
        const auto count = std::swprintf(prompt, ARRAYSIZE(prompt),
            L"Share this entire screen (%ls) for %ls?\r\n"
#ifdef STREAM_IO_DESKTOP_120
            L"Experimental sharing\r\n"
#elif defined(STREAM_IO_DESKTOP_1440)
            L"Experimental 1440p sharing\r\n"
#endif
            L"%u x %u SDR desktop to %u x %u video\r\n"
            L"Target %u fps, %u Mbps\r\n"
            L"Paired laptop certificate starts with %ls\r\n"
            L"NVIDIA adapter %u, output %u, PCI 0x%04X, LUID %08X:%08X\r\n"
            L"No audio or remote input. Close private windows first.\r\n"
            L"Check the laptop. This request expires in 30 seconds.",
            name.c_str(), duration_label(consent_.duration()), size.width, size.height,
            encoded_size.width, encoded_size.height, pattern_rate, request.preset.bitrate_bps / 1'000'000,
            peer.c_str(), selection.adapter, selection.output,
            selection.expected.device, selection.expected.luid.high, selection.expected.luid.low);
        if (count <= 0 || static_cast<std::size_t>(count) >= ARRAYSIZE(prompt)) {
            throw Failure{"share-prompt", Exit::error};
        }
        create(prompt);
        bool announced = false;
        while (!closing.load()) {
            MSG message{};
            for (unsigned i = 0; i < 64 && PeekMessageW(&message, nullptr, 0, 0, PM_REMOVE); ++i) {
                if (message.message == WM_QUIT) {
                    consent_.fail();
                } else if (message.message == WM_KEYDOWN && message.wParam == VK_ESCAPE) {
                    consent_.cancel();
                } else if (message.message == WM_KEYDOWN && message.wParam == VK_TAB) {
                    SetFocus(share_ && GetFocus() == stop_ ? share_ : stop_);
                } else {
                    TranslateMessage(&message);
                    DispatchMessageW(&message);
                }
            }
            const auto now = GetTickCount64();
            const auto state = consent_.status(now);
            if (state == State::cancelled || state == State::failed) return;
            require_interactive_desktop();
            DWORD cloaked = 0;
            if (FAILED(DwmGetWindowAttribute(window_, DWMWA_CLOAKED, &cloaked, sizeof(cloaked))) ||
                cloaked || !IsWindowVisible(window_) || IsIconic(window_) ||
                MonitorFromWindow(window_, MONITOR_DEFAULTTONULL) != monitor_ ||
                !IsWindowVisible(stop_) || !IsWindowEnabled(stop_)) {
                throw Failure{"share-window-hidden", Exit::error};
            }
            if (requested_ && state == State::waiting) {
                const auto active = L"Sharing " + name + L" for " + duration_label(consent_.duration()) +
                                    L"\r\nStarting video to laptop " + peer;
                if (!DestroyWindow(share_) || !SetWindowTextW(label_, active.c_str()) ||
                    !SetWindowTextW(stop_, L"Stop sharing (Esc)")) {
                    throw Failure{"share-stop", Exit::error};
                }
                share_ = nullptr;
                layout(active.c_str());
                SetFocus(stop_);
                consent_.approve(GetTickCount64()); // only after Stop is visible
            }
            // Change the visible status once after DuplicateOutput so even a
            // still desktop gets a post-approval presentation. Keep focus
            // and layout unchanged. Only the UI thread touches the label.
            if (state == State::sharing && !announced && duplicating.load()) {
                const auto active = L"Sharing " + name + L" for " + duration_label(consent_.duration()) +
                                    L"\r\nVideo to laptop " + peer;
                if (!SetWindowTextW(label_, active.c_str()) ||
                    !RedrawWindow(label_, nullptr, nullptr, RDW_INVALIDATE | RDW_UPDATENOW)) {
                    throw Failure{"share-status", Exit::error};
                }
                announced = true;
            }
            if (MsgWaitForMultipleObjectsEx(0, nullptr, 10, QS_ALLINPUT, MWMO_INPUTAVAILABLE)
                == WAIT_FAILED) {
                throw Failure{"share-window-wait", Exit::error};
            }
        }
    }

private:
    void create(const wchar_t* prompt) {
        WNDCLASSW cls{};
        cls.lpfnWndProc = procedure;
        cls.hInstance = instance_;
        cls.hCursor = LoadCursorW(nullptr, IDC_ARROW);
        cls.hbrBackground = GetSysColorBrush(COLOR_BTNFACE);
        cls.lpszClassName = class_name;
        registered_ = RegisterClassW(&cls) != 0;
        if (!registered_) throw Failure{"share-window-class", Exit::error};
        window_ = CreateWindowExW(WS_EX_TOPMOST, class_name, L"Stream I/O display sharing",
                                  WS_POPUP, work_.left, work_.top, 1, 1,
                                  nullptr, nullptr, instance_, this);
        if (!window_) throw Failure{"share-window", Exit::error};
        NONCLIENTMETRICSW metrics{};
        metrics.cbSize = sizeof(metrics);
        if (!SystemParametersInfoForDpi(SPI_GETNONCLIENTMETRICS, sizeof(metrics), &metrics, 0,
                                        GetDpiForWindow(window_)) ||
            !(font_ = CreateFontIndirectW(&metrics.lfMessageFont))) {
            throw Failure{"share-window-font", Exit::error};
        }
        label_ = child(L"STATIC", prompt, SS_CENTER | SS_NOPREFIX);
        stop_ = child(L"BUTTON", L"Cancel (Esc)", BS_PUSHBUTTON);
        const auto action = consent_.duration() == ShareDuration::trial
            ? std::wstring(L"Share display once") : std::wstring(L"Share ") + duration_label(consent_.duration());
        share_ = child(L"BUTTON", action.c_str(), BS_PUSHBUTTON);
        layout(prompt);
        SetForegroundWindow(window_);
        SetFocus(stop_); // no default affirmative action
    }

    HWND child(const wchar_t* type, const wchar_t* text, DWORD style) const {
        const auto handle = CreateWindowExW(0, type, text, WS_CHILD | WS_VISIBLE | style,
                                             0, 0, 1, 1, window_, nullptr, instance_, nullptr);
        if (!handle) throw Failure{"share-control", Exit::error};
        SendMessageW(handle, WM_SETFONT, reinterpret_cast<WPARAM>(font_), FALSE);
        return handle;
    }

    void layout(const wchar_t* text) const {
        RECT measured{};
        const auto dc = GetDC(window_);
        if (!dc) throw Failure{"share-dc", Exit::error};
        const auto old = SelectObject(dc, font_);
        const auto lines = DrawTextW(dc, text, -1, &measured, DT_CALCRECT | DT_NOPREFIX);
        if (old) SelectObject(dc, old);
        ReleaseDC(window_, dc);
        const auto margin = MulDiv(12, static_cast<int>(GetDpiForWindow(window_)), 96);
        const auto width = measured.right + 4 * margin;
        const auto top = lines + 2 * margin;
        const auto button = 3 * margin;
        const auto height = top + button + margin;
        if (!old || !lines || margin < 1 || width > work_.right - work_.left ||
            height > work_.bottom - work_.top ||
            !MoveWindow(label_, margin, margin, width - 2 * margin, lines, TRUE) ||
            !MoveWindow(stop_, margin, top, (share_ ? width / 2 : width) - 2 * margin,
                        button, TRUE) ||
            (share_ && !MoveWindow(share_, width / 2, top, width / 2 - margin, button, TRUE)) ||
            !SetWindowPos(window_, HWND_TOPMOST, work_.left, work_.top, width, height, SWP_SHOWWINDOW) ||
            !RedrawWindow(window_, nullptr, nullptr, RDW_INVALIDATE | RDW_ALLCHILDREN | RDW_UPDATENOW)) {
            throw Failure{"share-layout", Exit::error};
        }
    }

    // CreateWindowExW receives the stable UI-thread stack object. Dispatch
    // stores only flags and never lets C++ exceptions escape into Windows.
    static LRESULT CALLBACK procedure(HWND hwnd, UINT message, WPARAM w, LPARAM l) noexcept {
        if (message == WM_NCCREATE) {
            const auto* params = reinterpret_cast<const CREATESTRUCTW*>(l);
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, reinterpret_cast<LONG_PTR>(params->lpCreateParams));
        }
        auto* self = reinterpret_cast<Window*>(GetWindowLongPtrW(hwnd, GWLP_USERDATA));
        if (!self) return message == WM_NCCREATE ? FALSE : DefWindowProcW(hwnd, message, w, l);
        switch (message) {
            case WM_COMMAND:
                if (l && HIWORD(w) == BN_CLICKED) {
                    const auto control = reinterpret_cast<HWND>(l);
                    if (control == self->stop_) self->consent_.cancel();
                    if (control == self->share_ && GetForegroundWindow() == hwnd) {
                        self->requested_ = true;
                    }
                }
                return 0;
            case WM_CLOSE:
                self->consent_.cancel();
                return 0;
            case WM_DEVICECHANGE:
            case WM_DISPLAYCHANGE:
            case WM_DPICHANGED:
            case WM_SETTINGCHANGE:
            case WM_ENDSESSION:
            case WM_POWERBROADCAST:
            case WM_DESTROY:
                self->consent_.fail();
                return 0;
            case WM_NCDESTROY:
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                break;
        }
        return DefWindowProcW(hwnd, message, w, l);
    }

    static constexpr auto class_name = L"StreamIoShareDisplay";
    Consent& consent_;
    const HMONITOR monitor_;
    RECT work_{};
    HINSTANCE instance_ = GetModuleHandleW(nullptr);
    HWND window_{}, label_{}, share_{}, stop_{};
    HFONT font_{};
    bool registered_ = false;
    bool requested_ = false;
};

struct Cancelled {};

// No COM or D3D object crosses threads. The caller retains the request and
// supervisor through join. Only the encoder reads the control pipe.
class Owner {
public:
    Owner(const Request& request, HMONITOR monitor, FrameSize size, const Supervisor& supervisor)
        : supervisor_(supervisor), consent_(GetTickCount64(), supervisor.duration()),
          ui_([this, &request, monitor, size, hint = supervisor.hint()] {
              try {
                  Window(consent_, monitor, supervisor_.test_series()).run(request, size, hint, closing_, duplicating_);
              } catch (...) {
                  consent_.fail();
              }
          }) {}
    Owner(const Owner&) = delete;
    Owner& operator=(const Owner&) = delete;
    ~Owner() {
        closing_ = true;
        ui_.join();
    }

    void duplication_ready() const { duplicating_ = true; }

    void wait() const {
        while (status() == State::waiting) Sleep(5);
        verify();
    }

    void verify() const {
        if (status() != State::sharing) throw Failure{"share-permission", Exit::error};
    }

private:
    State status() const {
        supervisor_.verify();
        require_interactive_desktop();
        const auto state = consent_.status(GetTickCount64());
        if (state == State::cancelled) throw Cancelled{};
        return state;
    }

    const Supervisor& supervisor_;
    Consent consent_;
    std::atomic<bool> closing_{false};
    mutable std::atomic<bool> duplicating_{false};
    std::thread ui_;
};

} // namespace windows_video::display::share
