#pragma once

#include "nv12_reference.hpp"
#include "preview_policy.hpp"

#include <windows.h>

namespace present_reference {

inline constexpr wchar_t window_class[] = L"StreamIOSyntheticPresenter";

struct WindowFrame {
    const std::vector<std::uint8_t>& pixels;
    bool blitted = false;
    bool failed = false;
    bool closed = false;
};

inline LRESULT CALLBACK paint_frame(HWND window, UINT message, WPARAM wparam, LPARAM lparam) {
    if (message == WM_NCCREATE) {
        const auto* params = reinterpret_cast<const CREATESTRUCTW*>(lparam);
        SetWindowLongPtrW(window, GWLP_USERDATA, reinterpret_cast<LONG_PTR>(params->lpCreateParams));
    } else if (message == WM_PAINT) {
        auto* frame = reinterpret_cast<WindowFrame*>(GetWindowLongPtrW(window, GWLP_USERDATA));
        PAINTSTRUCT paint{};
        const auto dc = BeginPaint(window, &paint);
        RECT client{};
        if (frame && dc && GetClientRect(window, &client) &&
            client.right > client.left && client.bottom > client.top) {
            BITMAPINFO dib{};
            dib.bmiHeader.biSize = sizeof(BITMAPINFOHEADER);
            dib.bmiHeader.biWidth = width;
            dib.bmiHeader.biHeight = -visible_height;  // top-down DIB
            dib.bmiHeader.biPlanes = 1;
            dib.bmiHeader.biBitCount = 32;
            dib.bmiHeader.biCompression = BI_RGB;
            const auto rows = StretchDIBits(dc, 0, 0, client.right, client.bottom, 0, 0,
                                            width, visible_height, frame->pixels.data(), &dib,
                                            DIB_RGB_COLORS, SRCCOPY);
            frame->blitted = frame->blitted || rows > 0;
            frame->failed = frame->failed || rows <= 0;
        } else if (frame && !dc) {
            frame->failed = true;
        }
        EndPaint(window, &paint);
        return 0;
    } else if (message == WM_KEYDOWN && wparam == VK_ESCAPE) {
        DestroyWindow(window);
        return 0;
    } else if (message == WM_NCDESTROY) {
        auto* frame = reinterpret_cast<WindowFrame*>(GetWindowLongPtrW(window, GWLP_USERDATA));
        if (frame) {
            frame->closed = true;
            SetWindowLongPtrW(window, GWLP_USERDATA, 0);
        }
    }
    return DefWindowProcW(window, message, wparam, lparam);
}

struct WindowClass {
    HINSTANCE instance;
    bool registered;
    ~WindowClass() { if (registered) unregister(); }
    bool unregister() {
        if (!registered) {
            return true;
        }
        if (!UnregisterClassW(window_class, instance)) {
            return false;
        }
        registered = false;
        return true;
    }
};

struct OwnedWindow {
    HWND handle;
    WindowFrame& frame;
    ~OwnedWindow() { close(); }
    bool close() {
        if (!handle || frame.closed) {
            return true;
        }
        if (DestroyWindow(handle)) {
            handle = nullptr;
            return true;
        }
        // Never leave an HWND referring to the stack frame if cleanup fails.
        SetWindowLongPtrW(handle, GWLP_USERDATA, 0);
        ShowWindow(handle, SW_HIDE);
        return false;
    }
};

inline bool show_owned_frame(const std::vector<std::uint8_t>& pixels, std::uint32_t duration,
                             PreviewClock::time_point prepare_by = PreviewClock::time_point::max()) {
    if (pixels.size() != bgra_size || !valid_duration(duration) ||
        !preparation_open(PreviewClock::now(), prepare_by)) {
        return false;
    }
    const auto instance = GetModuleHandleW(nullptr);
    WNDCLASSW cls{};
    cls.hInstance = instance;
    cls.lpszClassName = window_class;
    cls.lpfnWndProc = paint_frame;
    cls.hCursor = LoadCursorW(nullptr, IDC_ARROW);
    WindowClass klass{instance, instance && RegisterClassW(&cls) != 0};
    if (!klass.registered) {
        return false;
    }
    constexpr DWORD style = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX;
    RECT bounds{0, 0, width / 2, visible_height / 2};
    if (!AdjustWindowRect(&bounds, style, FALSE)) {
        return false;
    }
    WindowFrame frame{pixels};
    OwnedWindow window{CreateWindowExW(0, window_class, L"Stream I/O synthetic playback reference",
                                       style, CW_USEDEFAULT, CW_USEDEFAULT,
                                       bounds.right - bounds.left, bounds.bottom - bounds.top,
                                       nullptr, nullptr, instance, &frame), frame};
    const auto now = PreviewClock::now();
    if (!window.handle || !preparation_open(now, prepare_by)) {
        return false; // Any created HWND is still hidden and owned by the guard.
    }
    const auto deadline = now + std::chrono::milliseconds(duration);
    ShowWindow(window.handle, SW_SHOWNORMAL);
    bool interrupted = false;
    while (!frame.closed && !frame.failed && PreviewClock::now() < deadline) {
        MSG message{};
        if (!PeekMessageW(&message, window.handle, 0, 0, PM_REMOVE)) {
            Sleep(1);
            continue;
        }
        // Win32 can return WM_QUIT regardless of the HWND filter. Preserve it.
        if (message.message == WM_QUIT) {
            PostQuitMessage(static_cast<int>(message.wParam));
            interrupted = true;
            break;
        }
        if (message.hwnd == window.handle) {
            TranslateMessage(&message);
            DispatchMessageW(&message);
        }
    }
    const bool closed = window.close();
    const bool unregistered = closed && klass.unregister();
    return frame.blitted && !frame.failed && !interrupted && closed && unregistered;
}

} // namespace present_reference
