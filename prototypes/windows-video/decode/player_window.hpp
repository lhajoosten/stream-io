#pragma once

#include "../conversion/synthetic_nv12.hpp"
#include "../present/owned_window.hpp"
#include "player_contract.hpp"
#include "live_contract.hpp"

#include <cwchar>

#include <windowsx.h>

#include <chrono>
#include <cstdio>

namespace windows_video::decode_fixture {

// The windowed menu is detached in fullscreen. One thread owns the HWND
// and the bridge outlives every paint, including local control repaints.
class PlayerWindow {
public:
    using Clock = std::chrono::steady_clock;

    PlayerWindow(const std::vector<std::uint8_t>& pixels, Clock::time_point deadline,
                 const live::Stream* stream = nullptr, const live::Progress* progress = nullptr)
        : frame_{pixels}, stream_(stream), progress_(progress), deadline_(deadline),
          window_{nullptr, frame_} {
        if ((stream_ == nullptr) != (progress_ == nullptr)) {
            throw Failure{"player-diagnostics", Exit::error};
        }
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
        if (!stream_) {
            attach_menu(window_.handle);
        }
        reposition();
        check();
        ShowWindow(window_.handle, SW_SHOWNORMAL);
        if (!stream_) {
            check_menu();
        }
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
        if (stream_ && minimized()) {
            return; // Do not save an iconic restore rectangle.
        }
        if (state_.toggle || state_.display_changed) {
            reposition();
            if (!state_.fullscreen && !stream_) {
                check_menu();
            }
            check();
        }
        if (overlay_.expire(Clock::now())) {
            InvalidateRect(window_.handle, nullptr, FALSE);
        }
        if (!IsWindowVisible(window_.handle) || IsIconic(window_.handle)) {
            throw Failure{"player-window-interrupted", Exit::error};
        }
    }

    bool present() {
        pump();
        if (stream_ && minimized()) {
            return false;
        }
        picture_ = true;
        // Ignore incidental/partial repaints, even if they drew the same
        // bridge pixels during the pump. Require our own full synchronous paint.
        frame_.blitted = false;
        const bool drawn = InvalidateRect(window_.handle, nullptr, FALSE) &&
                           UpdateWindow(window_.handle) && frame_.blitted && GdiFlush();
        check();
        if (stream_ && minimized()) {
            return false;
        }
        if (!drawn || !IsWindowVisible(window_.handle)) {
            throw Failure{"player-incomplete-paint", Exit::error};
        }
        return true;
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
    using Button = player::Button;

    bool minimized() const {
        return state_.minimized || IsIconic(window_.handle);
    }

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

    static void attach_menu(HWND hwnd) {
        const auto menu = CreateMenu();
        if (!menu || !AppendMenuW(menu, MF_STRING, toggle_id, L"&Fullscreen (F11)") ||
            !AppendMenuW(menu, MF_STRING, exit_id, L"E&xit (Esc)") || !SetMenu(hwnd, menu)) {
            if (menu) {
                DestroyMenu(menu);
            }
            throw Failure{"player-menu", Exit::error};
        }
        // The HWND owns the attached menu until destruction or detachment.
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
        if (target.width() < player::minimum_width || target.height() < player::minimum_height) {
            throw Failure{"player-display-too-small", Exit::unsupported};
        }
        if (toggle) {
            const DWORD style = state_.fullscreen ? WS_POPUP : window_style;
            if (state_.fullscreen && !stream_) {
                const auto menu = GetMenu(hwnd);
                if (!menu || !SetMenu(hwnd, nullptr) || !DestroyMenu(menu)) {
                    throw Failure{"player-menu-detach", Exit::error};
                }
            }
            SetLastError(ERROR_SUCCESS);
            if (!SetWindowLongPtrW(hwnd, GWL_STYLE, static_cast<LONG_PTR>(style | WS_VISIBLE)) &&
                GetLastError() != ERROR_SUCCESS) {
                throw Failure{"player-toggle", Exit::error};
            }
            if (!state_.fullscreen && !stream_) {
                attach_menu(hwnd);
            }
        }
        if (!SetWindowPos(hwnd, nullptr, target.left, target.top, target.width(), target.height(),
                          SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED) ||
            !GetWindowRect(hwnd, &current) || current.left != target.left ||
            current.top != target.top || current.right != target.right ||
            current.bottom != target.bottom || !InvalidateRect(hwnd, nullptr, FALSE)) {
            throw Failure{"player-placement", Exit::error};
        }
        if (toggle) {
            overlay_ = {};
        }
        if (state_.fullscreen) {
            RECT client{};
            if (!GetClientRect(hwnd, &client) || client.right != target.width() ||
                client.bottom != target.height()) {
                throw Failure{"player-fullscreen-client", Exit::error};
            }
        }
        if (state_.fullscreen || stream_) {
            overlay_.layout_changed();
            overlay_.reveal(Clock::now());
        }
        std::printf("player_mode=%s x=%d y=%d width=%d height=%d\n",
                    state_.fullscreen ? "fullscreen" : "windowed",
                    target.left, target.top, target.width(), target.height());
    }

    bool draw_controls(HDC dc, int width) const noexcept {
        if (!SelectObject(dc, GetStockObject(DEFAULT_GUI_FONT)) || !SetBkMode(dc, TRANSPARENT)) {
            return false;
        }
        for (auto button : {Button::windowed, Button::diagnostics, Button::exit}) {
            const auto box = player::button_bounds(button, width, stream_ != nullptr);
            if (!box.valid()) {
                continue;
            }
            RECT rect{box.left, box.top, box.right, box.bottom};
            if (!RectVisible(dc, &rect)) {
                continue;
            }
            const bool hot = overlay_.hover == button || overlay_.focus == button;
            const bool pressed = overlay_.pressed == button && overlay_.hover == button;
            const auto background = GetSysColorBrush(hot ? COLOR_HIGHLIGHT : COLOR_BTNFACE);
            const auto text = GetSysColor(hot ? COLOR_HIGHLIGHTTEXT : COLOR_BTNTEXT);
            const auto label = button == Button::windowed
                ? (state_.fullscreen ? L"Windowed (F11)" : L"Fullscreen (F11)")
                : button == Button::diagnostics ? L"Diagnostics"
                : stream_ ? L"Disconnect (Esc)" : L"Exit (Esc)";
            if (!FillRect(dc, &rect, background) || SetTextColor(dc, text) == CLR_INVALID ||
                !DrawTextW(dc, label, -1, &rect, DT_CENTER | DT_VCENTER | DT_SINGLELINE) ||
                ((pressed || overlay_.focus == button) && !DrawFocusRect(dc, &rect))) {
                return false;
            }
        }
        if (stream_) {
            const int left = std::max(0, width / 2 - 240);
            RECT panel{left, 46, width - left, overlay_.diagnostics ? 148 : 100};
            if (RectVisible(dc, &panel)) {
                wchar_t text[380];
                const int used = std::swprintf(text, 380,
                    L"Requested: %ls (%u Mbps) | 1080p60 mode\n"
                    L"Mute unavailable: video only. Remote input off.\n"
                    L"Disconnect stops streaming. The game stays open.",
                    live::preset(stream_->bitrate),
                    static_cast<unsigned>(stream_->bitrate / 1'000'000));
                if (used < 0 || used >= 380) {
                    return false;
                }
                if (overlay_.diagnostics &&
                    std::swprintf(text + used, 380 - used,
                        L"\nVerified: %zu   GDI paints: %zu   Hidden: %zu"
                        L"\nSource skips: %zu   Stale: %zu   Peak pending: %zu"
                        L"\nReceived: %zu KiB   Display FPS unknown",
                        progress_->decoded, progress_->paints, progress_->hidden, stream_->gaps,
                        progress_->superseded, progress_->peak, stream_->payload_bytes / 1024) < 0) {
                    return false;
                }
                if (!FillRect(dc, &panel, GetSysColorBrush(COLOR_WINDOW)) ||
                    SetTextColor(dc, GetSysColor(COLOR_WINDOWTEXT)) == CLR_INVALID ||
                    !DrawTextW(dc, text, -1, &panel, DT_CENTER | DT_NOPREFIX)) {
                    return false;
                }
            }
        }
        return true;
    }

    void paint(HWND hwnd) noexcept {
        PAINTSTRUCT ps{};
        const auto dc = BeginPaint(hwnd, &ps);
        RECT client{};
        if (!dc || !GetClientRect(hwnd, &client)) {
            frame_.failed = true;
        } else if (stream_ && (!picture_ || state_.minimized)) {
            FillRect(dc, &client, static_cast<HBRUSH>(GetStockObject(BLACK_BRUSH)));
            frame_.blitted = false;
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
            bool full = false;
            if (!fit.valid() || !FillRect(dc, &client, black)) {
                frame_.failed = true;
            } else if (RectVisible(dc, &picture)) {
                const auto rows = StretchDIBits(dc, fit.left, fit.top, fit.width(), fit.height(),
                                                0, 0, present_reference::width,
                                                present_reference::visible_height, frame_.pixels.data(),
                                                &dib, DIB_RGB_COLORS, SRCCOPY);
                full = player::complete_blit(bounds(client), bounds(clip), simple, rows);
                frame_.failed = frame_.failed || rows <= 0;
            }
            // Draw even on a partial exposure wholly inside a black border.
            if (overlay_.visible && !draw_controls(dc, client.right)) {
                frame_.failed = true;
            }
            frame_.blitted = full && !frame_.failed;
            overlay_.on_paint(frame_.blitted);
        }
        EndPaint(hwnd, &ps);
    }

    void invoke(Button button) noexcept {
        if (button == Button::exit) {
            state_.stop();
        } else if (button == Button::diagnostics && stream_) {
            overlay_.diagnostics = !overlay_.diagnostics;
        } else if (button == Button::windowed) {
            state_.request_toggle();
        }
    }

    void pointer(HWND hwnd, UINT msg, LPARAM lp) noexcept {
        RECT client{};
        TRACKMOUSEEVENT track{sizeof(TRACKMOUSEEVENT), TME_LEAVE, hwnd, 0};
        if (!GetClientRect(hwnd, &client) || !TrackMouseEvent(&track)) {
            frame_.failed = true;
            return;
        }
        const auto target = player::hit_test(client.right, GET_X_LPARAM(lp), GET_Y_LPARAM(lp), stream_ != nullptr);
        const auto now = Clock::now();
        if (msg == WM_LBUTTONDOWN) {
            overlay_.down(target, now);
        } else if (msg == WM_LBUTTONUP) {
            invoke(overlay_.up(target, now));
        } else if (!overlay_.move(target, now)) {
            return;
        }
        InvalidateRect(hwnd, nullptr, FALSE);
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
                if (self->stream_ || self->state_.fullscreen || lp || HIWORD(wp)) {
                    return 0;
                }
                if (LOWORD(wp) == exit_id) {
                    self->state_.stop();
                } else if (LOWORD(wp) == toggle_id) {
                    self->state_.request_toggle();
                }
                return 0;
            case WM_KEYDOWN: {
                const bool repeat = (lp & (1L << 30)) != 0;
                if (wp == VK_ESCAPE) {
                    self->state_.stop();
                } else if (wp == VK_F11) {
                    self->state_.request_toggle(repeat);
                } else if ((self->state_.fullscreen || self->stream_) && !repeat) {
                    if (wp == VK_TAB) {
                        self->overlay_.tab(GetKeyState(VK_SHIFT) < 0, Clock::now(),
                                           self->stream_ != nullptr);
                    } else if (wp == VK_SPACE || wp == VK_RETURN) {
                        self->invoke(self->overlay_.activate(Clock::now()));
                    } else {
                        return 0;
                    }
                    InvalidateRect(hwnd, nullptr, FALSE);
                }
                return 0;
            }
            case WM_MOUSEMOVE:
            case WM_LBUTTONDOWN:
            case WM_LBUTTONUP:
                if (self->state_.fullscreen || self->stream_) {
                    self->pointer(hwnd, msg, lp);
                    return 0;
                }
                break;
            case WM_MOUSELEAVE:
                self->overlay_.leave();
                InvalidateRect(hwnd, nullptr, FALSE);
                return 0;
            case WM_KILLFOCUS:
            case WM_CANCELMODE:
                self->overlay_ = {};
                InvalidateRect(hwnd, nullptr, FALSE);
                break;
            case WM_SIZE:
                self->state_.resize(wp == SIZE_MINIMIZED, self->stream_ != nullptr);
                if (wp == SIZE_MINIMIZED) {
                    self->picture_ = false;
                    self->overlay_ = {};
                } else {
                    self->overlay_.layout_changed();
                    InvalidateRect(hwnd, nullptr, FALSE);
                }
                return 0;
            case WM_DPICHANGED:
                if (!self->stream_) {
                    break;
                }
                [[fallthrough]];
            case WM_DISPLAYCHANGE:
            case WM_SETTINGCHANGE:
                self->overlay_.layout_changed();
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
    const live::Stream* stream_;
    const live::Progress* progress_;
    bool picture_ = true;
    player::WindowState state_{};
    player::Overlay overlay_{};
    const Clock::time_point deadline_;
    present_reference::OwnedWindow window_;
};

} // namespace windows_video::decode_fixture
