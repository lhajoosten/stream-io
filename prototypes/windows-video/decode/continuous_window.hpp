#pragma once

#include "../conversion/synthetic_nv12.hpp"
#include "../present/owned_window.hpp"

namespace windows_video::decode_fixture {

// Single-threaded. The bridge owns a full BGRA vector before construction
// and outlives this HWND. Conversion never dispatches window messages.
class ContinuousWindow {
public:
    explicit ContinuousWindow(const std::vector<std::uint8_t>& pixels)
        : frame_{pixels}, window_{nullptr, frame_} {
        if (pixels.size() != present_reference::bgra_size ||
            GetSystemMetrics(SM_CXSCREEN) < present_reference::width ||
            GetSystemMetrics(SM_CYSCREEN) < present_reference::visible_height) {
            throw Failure{"continuous-1080p-window-required", Exit::unsupported};
        }
        WNDCLASSW cls{};
        cls.hInstance = klass_.instance;
        cls.lpszClassName = present_reference::window_class;
        cls.lpfnWndProc = present_reference::paint_frame;
        cls.hCursor = LoadCursorW(nullptr, IDC_ARROW);
        if (!klass_.instance || !RegisterClassW(&cls)) {
            throw Failure{"continuous-window-class", Exit::error};
        }
        klass_.registered = true;
        window_.handle = CreateWindowExW(
            0, cls.lpszClassName, L"Stream I/O synthetic playback (Esc to stop)",
            WS_POPUP, 0, 0, present_reference::width, present_reference::visible_height,
            nullptr, nullptr, klass_.instance, &frame_);
        if (!window_.handle) {
            throw Failure{"continuous-create-window", Exit::error};
        }
        ShowWindow(window_.handle, SW_SHOWNORMAL);
    }

    ContinuousWindow(const ContinuousWindow&) = delete;
    ContinuousWindow& operator=(const ContinuousWindow&) = delete;

    void pump() const {
        MSG message{};
        // A busy message queue must not starve the decoder deadline checks.
        for (int i = 0; i < 32 && !frame_.closed &&
             PeekMessageW(&message, window_.handle, 0, 0, PM_REMOVE); ++i) {
            if (message.message == WM_QUIT) {
                PostQuitMessage(static_cast<int>(message.wParam));
                throw Failure{"continuous-quit", Exit::error};
            }
            if (message.hwnd == window_.handle) {
                TranslateMessage(&message);
                DispatchMessageW(&message);
            }
        }
        RECT client{};
        if (frame_.closed || frame_.failed || !IsWindowVisible(window_.handle) ||
            IsIconic(window_.handle) || !GetClientRect(window_.handle, &client) ||
            client.right != present_reference::width ||
            client.bottom != present_reference::visible_height) {
            throw Failure{"continuous-window-interrupted", Exit::error};
        }
    }

    void present() {
        pump();
        frame_.blitted = false;
        if (!InvalidateRect(window_.handle, nullptr, FALSE) || !UpdateWindow(window_.handle) ||
            !frame_.blitted || frame_.failed || frame_.closed || !GdiFlush()) {
            throw Failure{"continuous-blit", Exit::error};
        }
    }

    void finish() {
        if (!window_.close() || !klass_.unregister()) {
            throw Failure{"continuous-window-cleanup", Exit::error};
        }
    }

private:
    present_reference::WindowClass klass_{GetModuleHandleW(nullptr), false};
    present_reference::WindowFrame frame_;
    present_reference::OwnedWindow window_;
};

} // namespace windows_video::decode_fixture
