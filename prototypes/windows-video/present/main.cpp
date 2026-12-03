#define WIN32_LEAN_AND_MEAN
#define NOMINMAX
#include <windows.h>

#include "nv12_reference.hpp"

#include <cstdio>
#include <filesystem>
#include <fstream>
#include <string_view>
#include <system_error>
#include <vector>

namespace {
using namespace present_reference;

constexpr wchar_t window_class[] = L"StreamIOSyntheticPresenter";
constexpr int usage_error = 2;
constexpr int invalid_fixture = 3;
constexpr int window_error = 4;

struct WindowFrame {
    const std::vector<std::uint8_t>& pixels;
    bool blitted = false;
    bool failed = false;
};

LRESULT CALLBACK paint_frame(HWND window, UINT message, WPARAM wparam, LPARAM lparam) {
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
    } else if (message == WM_DESTROY) {
        PostQuitMessage(0);
        return 0;
    }
    return DefWindowProcW(window, message, wparam, lparam);
}

bool show(const std::vector<std::uint8_t>& pixels, DWORD duration) {
    const auto instance = GetModuleHandleW(nullptr);
    WNDCLASSW cls{};
    cls.hInstance = instance;
    cls.lpszClassName = window_class;
    cls.lpfnWndProc = paint_frame;
    cls.hCursor = LoadCursorW(nullptr, IDC_ARROW);
    if (!instance || !RegisterClassW(&cls)) {
        return false;
    }
    constexpr DWORD style = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX;
    RECT bounds{0, 0, width / 2, visible_height / 2};
    WindowFrame frame{pixels};
    HWND window = nullptr;
    if (AdjustWindowRect(&bounds, style, FALSE)) {
        window = CreateWindowExW(0, window_class, L"Stream I/O synthetic playback reference",
                                 style, CW_USEDEFAULT, CW_USEDEFAULT,
                                 bounds.right - bounds.left, bounds.bottom - bounds.top,
                                 nullptr, nullptr, instance, &frame);
    }
    if (!window) {
        UnregisterClassW(window_class, instance);
        return false;
    }
    const auto deadline = GetTickCount64() + duration;
    ShowWindow(window, SW_SHOWNORMAL);
    bool wait_failed = false;
    while (!frame.failed) {
        const auto now = GetTickCount64();
        if (now >= deadline) {
            break;
        }
        MSG message{};
        if (PeekMessageW(&message, nullptr, 0, 0, PM_REMOVE)) {
            if (message.message == WM_QUIT) {
                break;
            }
            TranslateMessage(&message);
            DispatchMessageW(&message);
            continue;
        }
        const auto wait = MsgWaitForMultipleObjectsEx(
            0, nullptr, static_cast<DWORD>(deadline - now), QS_ALLINPUT, MWMO_INPUTAVAILABLE);
        if (wait == WAIT_FAILED) {
            wait_failed = true;
            break;
        }
    }
    if (IsWindow(window) && !DestroyWindow(window)) {
        wait_failed = true;
    }
    const bool unregistered = UnregisterClassW(window_class, instance) != FALSE;
    return frame.blitted && !frame.failed && !wait_failed && unregistered;
}

bool parse_duration(std::wstring_view text, DWORD& value) {
    if (text.empty() || text.size() > 4 || text.front() == L'0') {
        return false;
    }
    DWORD candidate = 0;
    for (const auto digit : text) {
        if (digit < L'0' || digit > L'9') {
            return false;
        }
        candidate = candidate * 10 + static_cast<DWORD>(digit - L'0');
    }
    if (candidate < 100 || candidate > 5000) {
        return false;
    }
    value = candidate;
    return true;
}

bool read_fixture(const std::filesystem::path& path, std::vector<std::uint8_t>& bytes) {
    std::error_code error;
    if (!std::filesystem::is_regular_file(path, error) ||
        std::filesystem::file_size(path, error) != nv12_size || error) {
        return false;
    }
    bytes.resize(nv12_size);
    std::ifstream input(path, std::ios::binary);
    return input.read(reinterpret_cast<char*>(bytes.data()),
                      static_cast<std::streamsize>(bytes.size())) &&
           input.peek() == std::char_traits<char>::eof() && input.eof() && !input.bad() &&
           is_fixture(bytes);
}

}  // namespace

int wmain(int argc, wchar_t** argv) {
    DWORD duration = 0;
    const bool headless = argc == 3 && std::wstring_view(argv[1]) == L"--check-fixture";
    const bool visible = argc == 4 && std::wstring_view(argv[1]) == L"--show-fixture" &&
                         parse_duration(argv[3], duration);
    if (!headless && !visible) {
        std::fputs("usage: video-present --check-fixture FILE or --show-fixture FILE MILLISECONDS\n", stderr);
        return usage_error;
    }
    std::vector<std::uint8_t> input;
    std::vector<std::uint8_t> pixels;
    if (!read_fixture(argv[2], input) || !convert(input, pixels)) {
        std::fputs("stage=invalid-synthetic-fixture\n", stderr);
        return invalid_fixture;
    }
    if (visible && !show(pixels, duration)) {
        std::fputs("stage=owned-window-blit-failed\n", stderr);
        return window_error;
    }
    std::printf("ok scope=%s coded=1920x1088 visible=1920x1080 cpu_bgra_bytes=%zu\n",
                visible ? "synthetic-gdi-blit" : "headless-synthetic-conversion", pixels.size());
    return 0;
}
