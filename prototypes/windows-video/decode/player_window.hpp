#pragma once

#include "../conversion/synthetic_nv12.hpp"
#include "../present/owned_window.hpp"
#include "player_contract.hpp"

#include <chrono>
#include <cstdio>

namespace windows_video::decode_fixture {

// Native menu commands occupy non-client space, leaving the full client for
// the picture. One thread owns the HWND and the bridge outlives every paint.
class PlayerWindow {
public:
    using Clock = std::chrono::steady_clock;

    PlayerWindow(const std::vector<std::uint8_t>& pixels, Clock::time_point deadline)
        : frame_{pixels}, deadline_(deadline), window_{nullptr, frame_} {
        if (pixels.size() != present_reference::bgra_size) {
            throw Failure{"player-frame-size", Exit::mismatch};
        }
        WNDCLASSW cls{};
        cls.hInstance = klass_.instance;
        cls.lpszClassName = present_reference::window_class;
        cls.lpfnWndProc = dispatch;
        cls.hCursor = LoadCursorW(nullptr, IDC_ARROW);
        if (!klass_.instance || !RegisterClassW(&cls)) {
            throw Failure{"player-window-class", Exit::error};
        }
        klass_.registered = true;
        window_.handle = CreateWindowExW(
            0, cls.lpszClassName, L"Stream I/O synthetic player", window_style,
            CW_USEDEFAULT, CW_USEDEFAULT, 1120, 700, nullptr, nullptr, klass_.instance, this);
        if (!window_.handle) {
            throw Failure{"player-create-window", Exit::error};
        }
        const auto menu = CreateMenu();
        if (!menu || !AppendMenuW(menu, MF_STRING, toggle_id, fullscreen_label) ||
            !AppendMenuW(menu, MF_STRING, exit_id, L"E&xit (Esc)") ||
            !SetMenu(window_.handle, menu)) {
            if (menu) {
                DestroyMenu(menu);
            }
            throw Failure{"player-menu", Exit::error};
        }
        // SetMenu transferred the attached menu's lifetime to the HWND.
        reposition();
        check();
        ShowWindow(window_.handle, SW_SHOWNORMAL);
        check_menu();
    }

    PlayerWindow(const PlayerWindow&) = delete;
    PlayerWindow& operator=(const PlayerWindow&) = delete;

    void pump() {
        check();
        MSG message{};
        for (int i = 0; i < 32 && PeekMessageW(&message, window_.handle, 0, 0, PM_REMOVE); ++i) {
            if (message.message == WM_QUIT) {
                PostQuitMessage(static_cast<int>(message.wParam));
                throw Failure{"player-quit", Exit::error};
            }
            TranslateMessage(&message);
            DispatchMessageW(&message);
            // Dispatch can enter a native modal move, resize or menu loop.
            check();
        }
        // PeekMessage can also dispatch sent messages and return no queued work.
        check();
        if (state_.toggle || state_.display_changed) {
            reposition();
            check_menu();
            check();
        }
        if (!IsWindowVisible(window_.handle) || IsIconic(window_.handle)) {
            throw Failure{"player-window-interrupted", Exit::error};
        }
    }

    void present() {
        pump();
        // Ignore incidental/partial repaints, even if they drew the same
        // bridge pixels during the pump. Require our own full synchronous paint.
        frame_.blitted = false;
        if (!InvalidateRect(window_.handle, nullptr, FALSE) || !UpdateWindow(window_.handle) ||
            !frame_.blitted || !GdiFlush()) {
            throw Failure{"player-incomplete-paint", Exit::error};
        }
        check();
    }

    void finish() {
        pump();
        if (!window_.close() || !klass_.unregister()) {
            throw Failure{"player-window-cleanup", Exit::error};
        }
    }

private:
    static constexpr DWORD window_style = WS_OVERLAPPEDWINDOW & ~static_cast<DWORD>(WS_MAXIMIZEBOX);
    static constexpr UINT toggle_id = 1;
    static constexpr UINT exit_id = 2;
    static constexpr auto fullscreen_label = L"&Fullscreen (F11)";

    void check() const {
        if (state_.interruption) {
            throw Failure{state_.interruption, Exit::error};
        }
        if (frame_.closed || frame_.failed) {
            throw Failure{"player-window-interrupted", Exit::error};
        }
        if (Clock::now() >= deadline_) {
            throw Failure{"player-timeout", Exit::error, HRESULT_FROM_WIN32(WAIT_TIMEOUT)};
        }
    }

    static player::Bounds bounds(RECT rect) noexcept {
        return {rect.left, rect.top, rect.right, rect.bottom};
    }

    void check_menu() const {
        const auto hwnd = window_.handle;
        const auto menu = GetMenu(hwnd);
        RECT item{};
        for (UINT i = 0; i < 2; ++i) {
            if (!menu || !GetMenuItemRect(hwnd, menu, i, &item) || IsRectEmpty(&item)) {
                throw Failure{"player-menu-unavailable", Exit::error};
            }
        }
    }

    void reposition() {
        const auto hwnd = window_.handle;
        const auto monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
        MONITORINFO info{};
        info.cbSize = sizeof(info);
        RECT current{};
        if (!monitor || !GetMonitorInfoW(monitor, &info) || !GetWindowRect(hwnd, &current)) {
            throw Failure{"player-monitor", Exit::error};
        }
        const bool toggle = state_.toggle;
        const auto target = state_.update(bounds(current), bounds(info.rcMonitor), bounds(info.rcWork));
        if (!target.valid()) {
            throw Failure{"player-display-too-small", Exit::unsupported};
        }
        if (toggle) {
            const DWORD style = state_.fullscreen ? WS_POPUP : window_style;
            const auto label = state_.fullscreen ? L"&Windowed (F11)" : fullscreen_label;
            SetLastError(ERROR_SUCCESS);
            if ((!SetWindowLongPtrW(hwnd, GWL_STYLE, static_cast<LONG_PTR>(style | WS_VISIBLE)) &&
                 GetLastError() != ERROR_SUCCESS) ||
                !ModifyMenuW(GetMenu(hwnd), toggle_id, MF_BYCOMMAND | MF_STRING, toggle_id, label) ||
                !DrawMenuBar(hwnd)) {
                throw Failure{"player-toggle", Exit::error};
            }
        }
        if (!SetWindowPos(hwnd, nullptr, target.left, target.top, target.width(), target.height(),
                          SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED) ||
            !GetWindowRect(hwnd, &current) || current.left != target.left ||
            current.top != target.top || current.right != target.right ||
            current.bottom != target.bottom || !InvalidateRect(hwnd, nullptr, FALSE)) {
            throw Failure{"player-placement", Exit::error};
        }
        std::printf("player_mode=%s x=%d y=%d width=%d height=%d\n",
                    state_.fullscreen ? "fullscreen" : "windowed",
                    target.left, target.top, target.width(), target.height());
    }

    void paint(HWND hwnd) noexcept {
        PAINTSTRUCT ps{};
        const auto dc = BeginPaint(hwnd, &ps);
        RECT client{};
        if (!dc || !GetClientRect(hwnd, &client)) {
            frame_.failed = true;
        } else if (!IsRectEmpty(&ps.rcPaint)) {
            const auto fit = player::fit_picture(client.right, client.bottom);
            BITMAPINFO dib{};
            dib.bmiHeader.biSize = sizeof(BITMAPINFOHEADER);
            dib.bmiHeader.biWidth = present_reference::width;
            dib.bmiHeader.biHeight = -present_reference::visible_height;
            dib.bmiHeader.biPlanes = 1;
            dib.bmiHeader.biBitCount = 32;
            dib.bmiHeader.biCompression = BI_RGB;
            RECT clip{};
            const bool simple = GetClipBox(dc, &clip) == SIMPLEREGION;
            const RECT picture{fit.left, fit.top, fit.right, fit.bottom};
            const auto black = static_cast<HBRUSH>(GetStockObject(BLACK_BRUSH));
            if (!fit.valid() || !FillRect(dc, &client, black)) {
                frame_.failed = true;
            } else if (RectVisible(dc, &picture)) {
                const auto rows = StretchDIBits(dc, fit.left, fit.top, fit.width(), fit.height(),
                                                0, 0, present_reference::width,
                                                present_reference::visible_height, frame_.pixels.data(),
                                                &dib, DIB_RGB_COLORS, SRCCOPY);
                frame_.blitted = player::complete_blit(bounds(client), bounds(clip), simple, rows);
                frame_.failed = frame_.failed || rows <= 0;
            }
        }
        EndPaint(hwnd, &ps);
    }

    // CreateWindowEx supplies a live, non-moving owner. OwnedWindow destroys
    // the HWND (or clears the pointer on failure) before any borrowed state
    // dies. No exceptions or allocation in the callback.
    static LRESULT CALLBACK dispatch(HWND hwnd, UINT msg, WPARAM wp, LPARAM lp) noexcept {
        if (msg == WM_NCCREATE) {
            const auto* params = reinterpret_cast<const CREATESTRUCTW*>(lp);
            SetLastError(ERROR_SUCCESS);
            if (!SetWindowLongPtrW(hwnd, GWLP_USERDATA, reinterpret_cast<LONG_PTR>(params->lpCreateParams))
                && GetLastError() != ERROR_SUCCESS) {
                return FALSE;
            }
        }
        auto* self = reinterpret_cast<PlayerWindow*>(GetWindowLongPtrW(hwnd, GWLP_USERDATA));
        if (self) {
            switch (msg) {
            case WM_NCDESTROY:
                self->frame_.closed = true;
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                break;
            case WM_GETMINMAXINFO: {
                auto* limits = reinterpret_cast<MINMAXINFO*>(lp);
                limits->ptMinTrackSize = {player::minimum_width, player::minimum_height};
                return 0;
            }
            case WM_CLOSE:
                self->state_.stop();
                return 0;
            case WM_COMMAND:
                if (LOWORD(wp) == exit_id) {
                    self->state_.stop();
                } else if (LOWORD(wp) == toggle_id) {
                    self->state_.request_toggle();
                }
                return 0;
            case WM_KEYDOWN:
                if (wp == VK_ESCAPE) {
                    self->state_.stop();
                } else if (wp == VK_F11) {
                    self->state_.request_toggle((lp & (1L << 30)) != 0);
                }
                return 0;
            case WM_SIZE:
                if (wp == SIZE_MINIMIZED) {
                    self->state_.stop(true);
                } else {
                    InvalidateRect(hwnd, nullptr, FALSE);
                }
                return 0;
            case WM_DISPLAYCHANGE:
            case WM_SETTINGCHANGE:
                self->state_.display_changed = true;
                return 0;
            case WM_ERASEBKGND:
                return 1;
            case WM_PAINT:
                self->paint(hwnd);
                return 0;
            }
        }
        return DefWindowProcW(hwnd, msg, wp, lp);
    }

    present_reference::WindowClass klass_{GetModuleHandleW(nullptr), false};
    present_reference::WindowFrame frame_;
    player::WindowState state_{};
    const Clock::time_point deadline_;
    present_reference::OwnedWindow window_;
};

} // namespace windows_video::decode_fixture
