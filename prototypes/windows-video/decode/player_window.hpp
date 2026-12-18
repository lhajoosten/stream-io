#pragma once

#include "../conversion/synthetic_nv12.hpp"
#include "../present/owned_window.hpp"
#include "live_controls.hpp"
#include "gpu_presenter.hpp"
#include "../desktop_trace.hpp"

#include <cwchar>

#include <windowsx.h>

#include <chrono>
#include <cstdio>
#include <optional>

namespace windows_video::decode_fixture {

// The windowed menu is detached in fullscreen. One thread owns the HWND
// and the bridge outlives every paint, including local control repaints.
template<class Presenter>
class PlayerWindowFor {
public:
    using Clock = std::chrono::steady_clock;

    PlayerWindowFor(const std::vector<std::uint8_t>& pixels, Clock::time_point deadline,
                    const live::Stream* stream = nullptr, const live::Progress* progress = nullptr,
                    Presenter* gpu = nullptr, desktop_trace::Recorder* trace = nullptr)
        : frame_{pixels}, stream_(stream), progress_(progress), gpu_(gpu), trace_(trace),
          deadline_(deadline), window_{nullptr, frame_} {
        if ((stream_ == nullptr) != (progress_ == nullptr)) {
            throw Failure{"player-diagnostics", Exit::error};
        }
        if ((gpu_ != nullptr) != (stream_ && stream_->source_kind == live::Source::synthetic_d3d11)) {
            throw Failure{"player-presenter", Exit::error};
        }
        if (!gpu_ && pixels.size() != present_reference::bgra_size) {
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
        const auto title = live::window_title(stream_ ? stream_->source_kind : live::Source::synthetic);
        window_.handle = CreateWindowExW(
            0, cls.lpszClassName, title, window_style,
            CW_USEDEFAULT, CW_USEDEFAULT, 1120, 700, nullptr, nullptr, klass_.instance, this);
        if (!window_.handle) {
            throw Failure{"player-create-window", Exit::error};
        }
        if (!stream_) {
            attach_menu(window_.handle);
        } else if (!SetTimer(window_.handle, stall_timer, 100, nullptr)) {
            throw Failure{"player-stall-timer", Exit::error};
        }
        reposition();
        check();
        ShowWindow(window_.handle, SW_SHOWNORMAL);
        if (!stream_) {
            check_menu();
        }
    }

    ~PlayerWindowFor() {
        // The owning HWND guard is destroyed immediately after this body.
        if (gpu_) gpu_->close();
    }

    PlayerWindowFor(const PlayerWindowFor&) = delete;
    PlayerWindowFor& operator=(const PlayerWindowFor&) = delete;

    // The single redraw texture is about to be overwritten. Until a fresh
    // submit succeeds, an incidental WM_PAINT cannot replay it as the old tick.
    void replacing() noexcept { gpu_current_ = false; }

    void pump() {
        check();
        expire_picture(window_.handle);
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
            if (stream_ && minimized()) {
                return;
            }
        }
        // Query outside the paint path only when opening Diagnostics or
        // after a move, resize or mode change. Zero means unavailable.
        if constexpr (pattern_rate == 120) {
            if (overlay_.diagnostics && !monitor_hz_) {
                monitor_hz_ = current_monitor_hz(window_.handle);
                InvalidateRect(window_.handle, nullptr, FALSE);
            }
        }
        if (overlay_.expire(Clock::now())) {
            InvalidateRect(window_.handle, nullptr, FALSE);
        }
        if (!gpu_ && (!IsWindowVisible(window_.handle) || IsIconic(window_.handle))) {
            throw Failure{"player-window-interrupted", Exit::error};
        }
    }

    PresentOutcome present(std::uint32_t tick = 0, Clock::time_point decoded = {}) {
        pump();
        if (gpu_ && !gpu_started_) {
            gpu_started_ = true;
            gpu_retry_ = true;
        }
        const auto hidden = [&] {
            return minimized() || decoded < picture_.resumed ||
                   (gpu_ && !IsWindowVisible(window_.handle));
        };
        if (stream_ && hidden()) return PresentOutcome::hidden;
        if (gpu_) {
            // Leave the compositor's previous picture on its original lease
            // while pumping. replacing() has already disabled texture replay.
            const auto expires = decoded + live::Picture::lifetime;
            const auto stale = [&] {
                return Clock::now() >= expires || live::obsolete(tick, stream_->tick);
            };
            if (stale()) return PresentOutcome::superseded;
            const auto until = slots_.deadline(tick, decoded, std::min(deadline_, expires));
            const auto attempt = wait_for_gpu(until,
                [&](auto timeout) { return gpu_->wait_for_slot(timeout); },
                [&] { pump(); return !hidden() && !stale(); },
                [&] { return gpu_->slot_time(); });
            check();
            if (hidden()) return PresentOutcome::hidden;
            if (stale()) return PresentOutcome::superseded;
            gpu_->statistics.slot(attempt);
            if (attempt.result != SlotResult::ready) {
                frame_.blitted = false;
                gpu_retry_ = !picture_.visible;
                return PresentOutcome::readiness;
            }
        }
        const auto previous = picture_;
        if (stream_) {
            const bool waiting = !picture_.visible;
            if (!picture_.show(tick, decoded, Clock::now())) {
                return PresentOutcome::superseded;
            }
            if (waiting) {
                overlay_.layout_changed();
            }
        }
        if (gpu_) {
            // Call DXGI explicitly once for this tick. WM_PAINT never changes
            // this result, including reentrant messages during a DXGI call.
            RECT client{};
            if (!GetClientRect(window_.handle, &client)) {
                throw Failure{"player-client", Exit::error};
            }
            std::uint32_t video_id = 0;
            const auto outcome = draw_gpu(window_.handle, client, &video_id);
            check();
            if (hidden()) {
                gpu_->statistics.discontinuity();
                return PresentOutcome::hidden;
            }
            expire_picture(window_.handle);
            if (!picture_.visible) {
                gpu_->statistics.discontinuity();
                return PresentOutcome::superseded;
            }
            if (outcome != PresentOutcome::accepted) {
                // The compositor retains the previous submission. Preserve
                // its original expiry without redrawing the dropped texture
                // or flashing a blank between consecutive video frames.
                picture_ = previous;
                gpu_current_ = false;
                gpu_retry_ = !picture_.visible;
                expire_picture(window_.handle);
                return outcome;
            }
            gpu_->statistics.accepted_video(video_id);
            gpu_current_ = true;
            return PresentOutcome::accepted;
        }
        // Ignore incidental/partial repaints, even if they drew the same
        // bridge pixels during the pump. Require our own full synchronous paint.
        const auto revision = layout_revision_;
        frame_.blitted = false;
        const auto start = trace_ ? Clock::now() : Clock::time_point{};
        const bool drawn = InvalidateRect(window_.handle, nullptr, FALSE) &&
                           UpdateWindow(window_.handle) && frame_.blitted && GdiFlush();
        const auto painted = trace_ ? Clock::now() : Clock::time_point{};
        check();
        if (stream_ && (minimized() || decoded < picture_.resumed)) {
            return PresentOutcome::hidden;
        }
        if (stream_ && !picture_.visible) {
            return PresentOutcome::superseded;
        }
        if (stream_ && revision != layout_revision_) {
            // A reentrant resize invalidated the destination. A later
            // repaint must not earn credit for this submission.
            InvalidateRect(window_.handle, nullptr, FALSE);
            return PresentOutcome::other;
        }
        if (!drawn || !IsWindowVisible(window_.handle)) {
            throw Failure{"player-incomplete-paint", Exit::error};
        }
        if (trace_) trace_->interval(desktop_trace::Event::paint, tick, start, painted);
        return PresentOutcome::accepted;
    }

    void finish() {
        pump();
        close();
    }

    void interrupt() {
        closing_ = true;
        picture_ = {};
        overlay_ = {};
        // Never pump queued input after a terminal event. Replace the picture
        // before teardown. Local stop has its own status and exit code.
        if (!frame_.closed && !minimized()) {
            RedrawWindow(window_.handle, nullptr, nullptr, RDW_INVALIDATE | RDW_UPDATENOW);
        }
        close();
    }

private:
    // The Windows smoke test observes the owning HWND and paint state
    // without searching for other windows or reading the desktop.
    friend struct PlayerWindowProbe;

    void close() {
        if (trace_) trace_->waiting(false, 0, Clock::now());
        if (gpu_) gpu_->close();
        if (!window_.close() || !klass_.unregister()) {
            throw Failure{"player-window-cleanup", Exit::error};
        }
    }

    static constexpr DWORD window_style = WS_OVERLAPPEDWINDOW & ~static_cast<DWORD>(WS_MAXIMIZEBOX);
    static constexpr UINT toggle_id = 1;
    static constexpr UINT exit_id = 2;
    static constexpr UINT_PTR stall_timer = 3;
    using Button = player::Button;

    // Rebuild outside WndProc on layout/settings changes, never per frame.
    // The class has no private DC. EndPaint releases the common DC and
    // deselects its font before the next change or owner destruction.
    struct ControlFont {
        HFONT handle = nullptr;
        unsigned scale = player::base_dpi;

        ControlFont() = default;
        ControlFont(const ControlFont&) = delete;
        ControlFont& operator=(const ControlFont&) = delete;

        ~ControlFont() {
            if (handle) {
                DeleteObject(handle);
            }
        }

        void configure(UINT dpi, player::Bounds work) {
            NONCLIENTMETRICSW metrics{};
            metrics.cbSize = sizeof(metrics);
            if (!dpi || !SystemParametersInfoForDpi(SPI_GETNONCLIENTMETRICS,
                    sizeof(metrics), &metrics, 0, dpi)) {
                throw Failure{"player-font-metrics", Exit::error};
            }
            auto& font = metrics.lfMessageFont;
            const int height = font.lfHeight < 0 && font.lfHeight > -4096
                ? -font.lfHeight : player::scaled(12, dpi);
            scale = live::control_scale(dpi, height, work);
            font.lfHeight = -std::min(height, player::scaled(12, scale));
            const auto replacement = CreateFontIndirectW(&font);
            if (!replacement) {
                throw Failure{"player-font", Exit::error};
            }
            if (handle) {
                DeleteObject(handle);
            }
            handle = replacement;
        }
    };

    void expire_picture(HWND hwnd, bool painting = false) noexcept {
        if (stream_ && picture_.expire(stream_->tick, Clock::now())) {
            overlay_.layout_changed();
            overlay_.diagnostics = false;
            InvalidateRect(hwnd, nullptr, FALSE);
            if (!painting) {
                UpdateWindow(hwnd);
            }
        }
    }

    bool minimized() const {
        return state_.minimized || IsIconic(window_.handle);
    }

    void check() const {
        if (frame_.closed || frame_.failed) {
            throw Failure{"player-window-interrupted", Exit::error};
        }
        if (state_.interruption) {
            throw Failure{state_.interruption, Exit::error};
        }
        if (gpu_ && gpu_->failed()) {
            throw gpu_->failure();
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

    static unsigned current_monitor_hz(HWND hwnd) noexcept {
        const auto monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONULL);
        MONITORINFOEXW info{};
        info.cbSize = sizeof(info);
        DEVMODEW mode{};
        mode.dmSize = sizeof(mode);
        if (!monitor || !GetMonitorInfoW(monitor, &info) ||
            !EnumDisplaySettingsW(info.szDevice, ENUM_CURRENT_SETTINGS, &mode) ||
            !(mode.dmFields & DM_DISPLAYFREQUENCY) || mode.dmDisplayFrequency <= 1) {
            return 0;
        }
        return mode.dmDisplayFrequency;
    }

    void reposition() {
        const auto hwnd = window_.handle;
        MONITORINFO info{};
        info.cbSize = sizeof(info);
        const auto locate = [&] {
            const auto monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
            return monitor && GetMonitorInfoW(monitor, &info);
        };
        // A monitor handle can become invalid between lookup and query.
        // Resolve once more against the new topology in the live viewer.
        const bool found = locate() || (stream_ && locate());
        RECT current{};
        if (!found || !GetWindowRect(hwnd, &current)) {
            throw Failure{"player-monitor", Exit::error};
        }
        const bool toggle = state_.toggle;
        const auto dpi = stream_ ? GetDpiForWindow(hwnd) : player::base_dpi;
        if (stream_) {
            font_.configure(dpi, bounds(info.rcWork));
        }
        const auto target = state_.update(bounds(current), bounds(info.rcMonitor),
                                          bounds(info.rcWork), dpi, font_.scale);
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
            !GetWindowRect(hwnd, &current) || !InvalidateRect(hwnd, nullptr, FALSE)) {
            throw Failure{"player-placement", Exit::error};
        }
        if (toggle && !stream_) {
            overlay_ = {};
        }
        // SetWindowPos can synchronously change DPI or topology. Reconcile
        // again on the next pump against the new monitor, not stale bounds.
        if (stream_ && (state_.display_changed || minimized())) {
            return;
        }
        const auto placed = bounds(current);
        const bool exact = current.left == target.left && current.top == target.top &&
                           current.right == target.right && current.bottom == target.bottom;
        if (!exact && (!stream_ || state_.fullscreen ||
                       !player::usable_window(placed, bounds(info.rcWork)))) {
            throw Failure{"player-placement", Exit::error};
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
                    placed.left, placed.top, placed.width(), placed.height());
    }

    bool draw_controls(HDC dc, RECT client) const noexcept {
        const int width = client.right;
        const HGDIOBJ font = stream_ ? font_.handle : GetStockObject(DEFAULT_GUI_FONT);
        if (!SelectObject(dc, font) || !SetBkMode(dc, TRANSPARENT)) {
            return false;
        }
        for (auto button : player::buttons) {
            const auto box = player::button_bounds(button, width, stream_ != nullptr, font_.scale);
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
            const bool compact = stream_ && box.width() < player::scaled(120, font_.scale);
            const auto label = button == Button::windowed
                ? (compact ? (state_.fullscreen ? L"Windowed" : L"Fullscreen") :
                   (state_.fullscreen ? L"Windowed (F11)" : L"Fullscreen (F11)"))
                : button == Button::diagnostics ? (overlay_.diagnostics ? L"Back" : L"Diagnostics")
                : button == Button::sizing ? L"Fit / 1:1 (F8)"
                : compact ? L"Disconnect" : stream_ ? L"Disconnect (Esc)" : L"Exit (Esc)";
            if (!FillRect(dc, &rect, background) || SetTextColor(dc, text) == CLR_INVALID ||
                !DrawTextW(dc, label, -1, &rect, DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS) ||
                ((pressed || overlay_.focus == button) && !DrawFocusRect(dc, &rect))) {
                return false;
            }
        }
        if (!stream_) {
            return true;
        }

        live::Panel status;
        const auto sizing = state_.layout(width, client.bottom).sizing;
        if (!status.format(*stream_, *progress_, overlay_.diagnostics, picture_.visible,
                           sizing, monitor_hz_.value_or(0))) {
            return false;
        }
        const int left = std::max(0, width / 2 - player::scaled(240, font_.scale));
        const int margin = player::scaled(4, font_.scale);
        RECT panel{left, player::scaled(46, font_.scale), width - left, client.bottom};
        RECT content{panel.left + margin, panel.top + margin,
                     panel.right - margin, panel.bottom - margin};
        constexpr UINT format = DT_CENTER | DT_NOPREFIX | DT_WORDBREAK;
        if (!DrawTextW(dc, status.text, -1, &content, format | DT_CALCRECT)) {
            return false;
        }
        panel.bottom = std::min(client.bottom, content.bottom + margin);
        content.bottom = panel.bottom - margin;
        content.right = panel.right - margin;
        return !RectVisible(dc, &panel) ||
               (FillRect(dc, &panel, GetSysColorBrush(COLOR_WINDOW)) &&
                SetTextColor(dc, GetSysColor(COLOR_WINDOWTEXT)) != CLR_INVALID &&
                DrawTextW(dc, status.text, -1, &content, format));
    }

    bool draw_notice(HDC dc, RECT client, const wchar_t* message) const noexcept {
        const int top = (client.bottom - player::scaled(40, font_.scale)) / 2;
        RECT rect{client.left, top, client.right, client.bottom - top};
        return !RectVisible(dc, &rect) ||
               (SelectObject(dc, font_.handle) && SetBkMode(dc, TRANSPARENT) &&
                FillRect(dc, &rect, GetSysColorBrush(COLOR_WINDOW)) &&
                SetTextColor(dc, GetSysColor(COLOR_WINDOWTEXT)) != CLR_INVALID &&
                DrawTextW(dc, message, -1, &rect, DT_CENTER | DT_VCENTER | DT_SINGLELINE));
    }

    static bool draw_borders(HDC dc, RECT client, player::Bounds fit) noexcept {
        // Never erase the previous picture before StretchDIBits replaces it.
        // The paint DC clips these strips to the invalidated region.
        for (const auto& strip : player::picture_borders(client.right, client.bottom, fit)) {
            if (strip.valid()) {
                const RECT rect{strip.left, strip.top, strip.right, strip.bottom};
                if (RectVisible(dc, &rect) &&
                    !FillRect(dc, &rect, static_cast<HBRUSH>(GetStockObject(BLACK_BRUSH)))) {
                    return false;
                }
            }
        }
        return true;
    }

    void draw_video(HDC dc, RECT client) noexcept {
        const auto fit = state_.layout(client.right, client.bottom).picture;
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
        bool full = false;
        if (!fit.valid() || !draw_borders(dc, client, fit)) {
            frame_.failed = true;
        } else if (RectVisible(dc, &picture)) {
            // Shrinking with BLACKONWHITE can bitwise-AND neighboring
            // compressed colors. Select source pixels on every paint DC.
            if (!SetStretchBltMode(dc, COLORONCOLOR)) {
                frame_.failed = true;
                frame_.blitted = false;
                return;
            }
            const auto rows = StretchDIBits(dc, fit.left, fit.top, fit.width(), fit.height(),
                                            0, 0, present_reference::width,
                                            present_reference::visible_height, frame_.pixels.data(),
                                            &dib, DIB_RGB_COLORS, SRCCOPY);
            full = player::complete_blit(bounds(client), bounds(clip), simple, rows);
            frame_.failed = frame_.failed || rows <= 0;
        }
        // Draw even on a partial exposure wholly inside a black border.
        if (overlay_.visible && !draw_controls(dc, client)) {
            frame_.failed = true;
        }
        frame_.blitted = full && !frame_.failed;
    }

    bool draw_waiting(HDC dc, RECT client) const noexcept {
        if (state_.interruption) return draw_notice(dc, client, L"Disconnecting…");
        if (closing_) return draw_notice(dc, client, L"Playback interrupted");
        return overlay_.visible ? draw_controls(dc, client)
                                : draw_notice(dc, client, L"Waiting for video");
    }

    PresentOutcome draw_gpu(HWND hwnd, RECT client, std::uint32_t* video_id = nullptr) noexcept {
        frame_.blitted = false;
        if (minimized() || !IsWindowVisible(hwnd)) return PresentOutcome::hidden;
        if (IsRectEmpty(&client)) return PresentOutcome::other;
        const bool video = picture_.visible && !closing_ && !state_.interruption;
        const bool controls = overlay_.visible;
        const auto focus = overlay_.focus;
        const auto revision = layout_revision_;
        const auto overlay = [&](HDC target) noexcept {
            return video ? draw_controls(target, client) : draw_waiting(target, client);
        };
        const auto current = [&]() noexcept {
            RECT latest{};
            return revision == layout_revision_ && !frame_.closed && !minimized() &&
                GetClientRect(hwnd, &latest) &&
                EqualRect(&latest, &client) &&
                (!video || (picture_.visible && !state_.interruption && !closing_ &&
                            Clock::now() < picture_.expires && Clock::now() < deadline_ &&
                            !live::obsolete(picture_.tick, stream_->tick)));
        };
        const auto fit = state_.layout(client.right, client.bottom).picture;
        const auto outcome = gpu_->draw(hwnd, client, fit, video, overlay,
                                        !video || controls, current, video_id);
        const bool accepted = outcome == PresentOutcome::accepted;
        gpu_retry_ = !accepted;
        frame_.blitted = accepted && video;
        // A reentrant key or resize must not arm a selection that was never drawn.
        overlay_.on_paint(accepted && controls && focus == overlay_.focus && current());
        return outcome;
    }

    void paint(HWND hwnd) noexcept {
        // A modal resize can deliver WM_PAINT between pump calls. Expand
        // this repaint to the entire client if the old picture aged out.
        expire_picture(hwnd, true);
        PAINTSTRUCT ps{};
        const auto dc = BeginPaint(hwnd, &ps);
        const auto revision = layout_revision_;
        RECT client{};
        if (!dc || !GetClientRect(hwnd, &client)) {
            frame_.failed = true;
        } else if (gpu_) {
            // Validate Win32's update region without painting this HWND via
            // GDI. Both video and status/controls go through the swap chain.
            EndPaint(hwnd, &ps);
            if (gpu_started_ && (!picture_.visible || gpu_current_) && !IsRectEmpty(&ps.rcPaint)) {
                draw_gpu(hwnd, client);
            }
            return;
        } else if (stream_ && (!picture_.visible || state_.minimized || state_.interruption)) {
            frame_.blitted = false;
            if (!IsRectEmpty(&ps.rcPaint) && !state_.minimized) {
                RECT clip{};
                const bool simple = GetClipBox(dc, &clip) == SIMPLEREGION;
                const bool cleared = FillRect(dc, &client,
                    static_cast<HBRUSH>(GetStockObject(BLACK_BRUSH))) != 0;
                const bool drawn = draw_waiting(dc, client);
                frame_.failed = frame_.failed || !cleared || !drawn;
                if (trace_ && !frame_.failed && IsWindowVisible(hwnd)) {
                    trace_->waiting(!closing_ && !state_.interruption, stream_->tick, Clock::now());
                }
                // The local controls remain operable during a stall. A blank
                // repaint can arm them but can never count as a video blit.
                overlay_.on_paint(revision == layout_revision_ && !frame_.failed &&
                                  player::complete_paint(bounds(client), bounds(clip), simple));
            }
        } else if (!IsRectEmpty(&ps.rcPaint)) {
            draw_video(dc, client);
            if (trace_ && frame_.blitted) trace_->waiting(false, 0, Clock::now());
            overlay_.on_paint(revision == layout_revision_ && frame_.blitted);
        }
        EndPaint(hwnd, &ps);
    }

    void invoke(Button button) noexcept {
        if (button == Button::exit) {
            state_.stop();
            overlay_ = {};
            picture_ = {};
            if (window_.handle) {
                InvalidateRect(window_.handle, nullptr, FALSE);
            }
        } else if (button == Button::diagnostics && stream_) {
            overlay_.diagnostics = !overlay_.diagnostics;
            monitor_hz_.reset();
        } else if (button == Button::sizing && stream_ && !state_.interruption) {
            state_.one_to_one = !state_.one_to_one;
            ++layout_revision_;
            overlay_.pressed = Button::none;
            overlay_.reveal(Clock::now());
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
        const auto target = player::hit_test(client.right, GET_X_LPARAM(lp), GET_Y_LPARAM(lp),
                                             stream_ != nullptr, font_.scale);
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
    // dies. DXGI may allocate on resize. No exceptions escape this callback.
    static LRESULT CALLBACK dispatch(HWND hwnd, UINT msg, WPARAM wp, LPARAM lp) noexcept {
        if (msg == WM_NCCREATE) {
            const auto* params = reinterpret_cast<const CREATESTRUCTW*>(lp);
            SetLastError(ERROR_SUCCESS);
            if (!SetWindowLongPtrW(hwnd, GWLP_USERDATA, reinterpret_cast<LONG_PTR>(params->lpCreateParams))
                && GetLastError() != ERROR_SUCCESS) {
                return FALSE;
            }
        }
        auto* self = reinterpret_cast<PlayerWindowFor*>(GetWindowLongPtrW(hwnd, GWLP_USERDATA));
        if (self) {
            switch (msg) {
            case WM_NCDESTROY:
                if (self->gpu_) self->gpu_->close();
                if (self->stream_) {
                    KillTimer(hwnd, stall_timer);
                }
                self->frame_.closed = true;
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                break;
            case WM_TIMER:
                if (self->stream_ && wp == stall_timer) {
                    // A native move/size or system menu loop can dispatch
                    // timer and paint messages while the decoder is paused.
                    const bool retry = self->gpu_retry_;
                    self->expire_picture(hwnd);
                    if (retry && self->gpu_retry_ && !self->minimized()) {
                        InvalidateRect(hwnd, nullptr, FALSE);
                        UpdateWindow(hwnd);
                    }
                    return 0;
                }
                break;
            case WM_GETMINMAXINFO: {
                auto* limits = reinterpret_cast<MINMAXINFO*>(lp);
                limits->ptMinTrackSize = {player::scaled(player::minimum_width, self->font_.scale),
                                          player::scaled(player::minimum_height, self->font_.scale)};
                return 0;
            }
            case WM_CLOSE:
                self->invoke(Button::exit);
                return 0;
            case WM_COMMAND:
                if (self->stream_ || self->state_.fullscreen || lp || HIWORD(wp)) {
                    return 0;
                }
                if (LOWORD(wp) == exit_id) {
                    self->invoke(Button::exit);
                } else if (LOWORD(wp) == toggle_id) {
                    self->state_.request_toggle();
                }
                return 0;
            case WM_KEYDOWN: {
                const bool repeat = (lp & (1L << 30)) != 0;
                if (wp == VK_ESCAPE) {
                    self->invoke(Button::exit);
                } else if (wp == VK_F11) {
                    self->state_.request_toggle(repeat);
                } else if ((self->state_.fullscreen || self->stream_) && !repeat) {
                    if (wp == VK_F8 && self->stream_) {
                        self->invoke(Button::sizing);
                    } else if (wp == VK_TAB) {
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
            case WM_SHOWWINDOW:
                if (!wp && self->trace_) self->trace_->waiting(false, 0, Clock::now());
                if (self->gpu_started_) {
                    self->gpu_->statistics.discontinuity();
                    self->picture_.restore(Clock::now());
                    self->overlay_.layout_changed();
                    if (wp) InvalidateRect(hwnd, nullptr, FALSE);
                }
                break;
            case WM_MOVE:
                self->monitor_hz_.reset();
                break;
            case WM_SIZE: {
                self->monitor_hz_.reset();
                ++self->layout_revision_;
                if (self->gpu_) self->gpu_->statistics.discontinuity();
                const bool hidden = wp == SIZE_MINIMIZED ||
                    (self->stream_ && (!LOWORD(lp) || !HIWORD(lp)));
                if (!hidden && self->stream_ && self->state_.minimized) {
                    self->picture_.restore(Clock::now());
                }
                self->state_.resize(hidden, self->stream_ != nullptr);
                if (hidden) {
                    if (self->trace_) self->trace_->waiting(false, 0, Clock::now());
                    self->picture_ = {};
                    self->overlay_ = {};
                } else {
                    self->overlay_.layout_changed();
                    if (self->state_.one_to_one) self->overlay_.reveal(Clock::now());
                    InvalidateRect(hwnd, nullptr, FALSE);
                }
                return 0;
            }
            case WM_DPICHANGED:
                if (!self->stream_) {
                    break;
                }
                // Windows owns the suggested RECT only for this message.
                // Apply it during the native move loop. A fullscreen window
                // must match its monitor, and an iconic one has no useful
                // current position. The next pump rechecks the work area.
                if (!self->state_.fullscreen && !self->state_.minimized && lp) {
                    const auto next = bounds(*reinterpret_cast<const RECT*>(lp));
                    if (next.valid()) {
                        // This hint is best effort. The next pump performs
                        // checked placement even if the display vanished.
                        SetWindowPos(hwnd, nullptr, next.left, next.top, next.width(), next.height(),
                                     SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOSENDCHANGING);
                    }
                }
                [[fallthrough]];
            case WM_DISPLAYCHANGE:
            case WM_SETTINGCHANGE:
                self->monitor_hz_.reset();
                ++self->layout_revision_;
                if (self->gpu_) self->gpu_->statistics.discontinuity();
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
    Presenter* gpu_;
    desktop_trace::Recorder* trace_;
    SlotSchedule slots_;
    bool gpu_started_ = false;
    bool gpu_current_ = false;
    bool gpu_retry_ = false;
    live::Picture picture_{};
    ControlFont font_{};
    std::optional<unsigned> monitor_hz_;
    bool closing_ = false;
    player::WindowState state_{};
    std::uint64_t layout_revision_ = 0;
    player::Overlay overlay_{};
    const Clock::time_point deadline_;
    present_reference::OwnedWindow window_;
};

using PlayerWindow = PlayerWindowFor<GpuPresenter>;

} // namespace windows_video::decode_fixture
