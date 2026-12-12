#pragma once

#include "display_policy.hpp"
#include "../conversion/synthetic_nv12.hpp"

#include <dxgi1_6.h>
#include <cwchar>
#include <string>

namespace windows_video::display {

inline void require_local_session() {
    DWORD session = 0;
    if (!ProcessIdToSessionId(GetCurrentProcessId(), &session) || !session ||
        session != WTSGetActiveConsoleSessionId() || GetSystemMetrics(SM_REMOTESESSION) ||
        GetSystemMetrics(SM_REMOTECONTROL)) {
        throw Failure{"local-interactive-console-required", Exit::unsupported};
    }
}

inline void require_local_console() {
    require_local_session();
    DWORD mode = 0;
    if (!GetConsoleMode(GetStdHandle(STD_INPUT_HANDLE), &mode) ||
        !GetConsoleMode(GetStdHandle(STD_OUTPUT_HANDLE), &mode) ||
        !GetConsoleMode(GetStdHandle(STD_ERROR_HANDLE), &mode)) {
        throw Failure{"local-interactive-console-required", Exit::unsupported};
    }
}

// One window owned and pumped by the encoder thread. Its address remains
// stable from WM_NCCREATE through DestroyWindow. The callback never throws.
class OwnerWindow {
public:
    OwnerWindow() {
        WNDCLASSW cls{};
        cls.lpfnWndProc = procedure;
        cls.hInstance = GetModuleHandleW(nullptr);
        cls.hCursor = LoadCursorW(nullptr, IDC_ARROW);
        cls.lpszClassName = L"StreamIoLocalDisplay";
        if (!RegisterClassW(&cls)) throw Failure{"register-stop-window", Exit::error};
        window_ = CreateWindowExW(WS_EX_TOPMOST, cls.lpszClassName, L"Stream I/O local trial",
                                  WS_CAPTION | WS_SYSMENU | WS_VISIBLE, CW_USEDEFAULT,
                                  CW_USEDEFAULT, 360, 140, nullptr, nullptr, cls.hInstance, this);
        if (!window_) throw Failure{"create-stop-window", Exit::error};
    }

    OwnerWindow(const OwnerWindow&) = delete;
    OwnerWindow& operator=(const OwnerWindow&) = delete;
    ~OwnerWindow() { DestroyWindow(window_); }

    bool prompt(const Selection& selection) {
        const std::wstring name(selection.display.begin(), selection.display.end());
        wchar_t message[640]{};
        const auto written = std::swprintf(message, ARRAYSIZE(message),
            L"Capture and hardware-encode the entire %ls desktop locally for up to 15 seconds?\n\n"
            L"NVIDIA adapter %u, output %u, PCI 0x%04X, LUID %08X:%08X\n"
            L"1920 x 1080 SDR, H.264. No sharing, saved media, audio or remote input.\n\n"
            L"Choose Yes only for this separately approved clean test scene. "
            L"Use Stop or Esc to end the trial.",
            name.c_str(), selection.adapter, selection.output, selection.expected.device,
            selection.expected.luid.high, selection.expected.luid.low);
        if (written <= 0 || static_cast<std::size_t>(written) >= ARRAYSIZE(message)) return false;
        const auto start = GetTickCount64();
        const auto answer = MessageBoxW(window_, message, L"Allow one local display trial?",
                                        MB_YESNO | MB_DEFBUTTON2 | MB_ICONWARNING | MB_TOPMOST);
        const auto now = GetTickCount64();
        if (answer != IDYES || now - start >= 60'000) return false;
        approved_ = now;
        RECT rect{};
        const auto label = L"Stop encoding " + name + L" locally (Esc)";
        if (!GetClientRect(window_, &rect) ||
            !CreateWindowExW(0, L"BUTTON", label.c_str(), WS_CHILD | WS_VISIBLE | BS_PUSHBUTTON,
                             0, 0, rect.right, rect.bottom, window_, nullptr,
                             GetModuleHandleW(nullptr), nullptr)) {
            throw Failure{"create-stop-button", Exit::error};
        }
        return true;
    }

    void verify() const {
        MSG message{};
        unsigned count = 0;
        while (PeekMessageW(&message, nullptr, 0, 0, PM_REMOVE)) {
            if (++count > 128 || message.message == WM_QUIT ||
                (message.message == WM_KEYDOWN && message.wParam == VK_ESCAPE)) {
                throw Failure{"display-stopped", Exit::error};
            }
            TranslateMessage(&message);
            DispatchMessageW(&message);
        }
        if (stopped_ || !IsWindowVisible(window_) || IsIconic(window_)) {
            throw Failure{"display-stopped", Exit::error};
        }
        if (approved_ && GetTickCount64() - *approved_ >= 25'000) {
            throw Failure{"display-trial-timeout", Exit::error};
        }
        require_local_console();
    }

private:
    static LRESULT CALLBACK procedure(HWND window, UINT message, WPARAM w, LPARAM l) noexcept {
        if (message == WM_NCCREATE) {
            const auto* create = reinterpret_cast<const CREATESTRUCTW*>(l);
            SetWindowLongPtrW(window, GWLP_USERDATA, reinterpret_cast<LONG_PTR>(create->lpCreateParams));
        }
        auto* owner = reinterpret_cast<OwnerWindow*>(GetWindowLongPtrW(window, GWLP_USERDATA));
        if (!owner) return message == WM_NCCREATE ? FALSE : DefWindowProcW(window, message, w, l);
        switch (message) {
            case WM_CLOSE:
            case WM_COMMAND:
            case WM_DISPLAYCHANGE:
            case WM_DESTROY:
            case WM_ENDSESSION:
            case WM_POWERBROADCAST:
                owner->stopped_ = true;
                return 0;
        }
        return DefWindowProcW(window, message, w, l);
    }

    HWND window_{};
    bool stopped_ = false;
    std::optional<ULONGLONG> approved_;
};

template <std::size_t N>
std::wstring_view local_name(const wchar_t (&buffer)[N]) {
    const std::wstring_view raw(buffer, N);
    const auto end = raw.find(L'\0');
    if (end == std::wstring_view::npos) throw Failure{"invalid-display-name", Exit::error};
    return raw.substr(0, end);
}

inline host_routing::OutputIdentity identity(const DXGI_OUTPUT_DESC1& desc) {
    const auto& rect = desc.DesktopCoordinates;
    return {reinterpret_cast<std::uintptr_t>(desc.Monitor),
            static_cast<std::int32_t>(rect.left), static_cast<std::int32_t>(rect.top),
            static_cast<std::int32_t>(rect.right), static_cast<std::int32_t>(rect.bottom)};
}

inline host_routing::Adapter adapter_identity(const DXGI_ADAPTER_DESC1& desc) {
    return {desc.VendorId, desc.DeviceId,
            {static_cast<std::uint32_t>(desc.AdapterLuid.HighPart),
             static_cast<std::uint32_t>(desc.AdapterLuid.LowPart)},
            (desc.Flags & (DXGI_ADAPTER_FLAG_SOFTWARE | DXGI_ADAPTER_FLAG_REMOTE)) != 0};
}

inline bool upright_sdr(const DXGI_OUTPUT_DESC1& desc) {
    return desc.Rotation == DXGI_MODE_ROTATION_IDENTITY &&
           desc.ColorSpace == DXGI_COLOR_SPACE_RGB_FULL_G22_NONE_P709 && desc.BitsPerColor == 8;
}

inline void verify_monitor(const DXGI_OUTPUT_DESC1& desc) {
    MONITORINFOEXW monitor{};
    monitor.cbSize = sizeof(monitor);
    if (!GetMonitorInfoW(desc.Monitor, &monitor) ||
        !EqualRect(&monitor.rcMonitor, &desc.DesktopCoordinates) ||
        local_name(monitor.szDevice) != local_name(desc.DeviceName)) {
        throw Failure{"display-monitor-changed", Exit::unsupported};
    }
}

// DXGI enumeration can be stale. Require a single active physical path
// for this GDI source on the same adapter. Never follow a clone or retry.
struct Path {
    UINT32 source;
    UINT32 target;
};

inline std::optional<Path> physical_path(const Selection& selection) {
    DISPLAYCONFIG_PATH_INFO paths[16]{};
    DISPLAYCONFIG_MODE_INFO modes[48]{};
    UINT32 path_count = ARRAYSIZE(paths);
    UINT32 mode_count = ARRAYSIZE(modes);
    if (QueryDisplayConfig(QDC_ONLY_ACTIVE_PATHS, &path_count, paths, &mode_count, modes,
                           nullptr) != ERROR_SUCCESS || path_count > ARRAYSIZE(paths)) {
        throw Failure{"query-display-paths", Exit::unsupported};
    }
    const auto matches_luid = [&](LUID id) {
        return static_cast<std::uint32_t>(id.HighPart) == selection.expected.luid.high &&
               id.LowPart == selection.expected.luid.low;
    };
    std::optional<Path> result;
    for (UINT32 i = 0; i < path_count; ++i) {
        const auto& src = paths[i].sourceInfo;
        const auto& dst = paths[i].targetInfo;
        if (!matches_luid(src.adapterId)) continue;
        DISPLAYCONFIG_SOURCE_DEVICE_NAME name{};
        name.header = {DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME, sizeof(name), src.adapterId, src.id};
        if (DisplayConfigGetDeviceInfo(&name.header) != ERROR_SUCCESS) {
            throw Failure{"query-display-source", Exit::unsupported};
        }
        if (!host_routing::exact_display(local_name(name.viewGdiDeviceName), selection.display)) continue;
        if (result || !matches_luid(dst.adapterId) || !dst.targetAvailable ||
            !(paths[i].flags & DISPLAYCONFIG_PATH_ACTIVE) ||
            dst.rotation != DISPLAYCONFIG_ROTATION_IDENTITY ||
            (dst.outputTechnology != DISPLAYCONFIG_OUTPUT_TECHNOLOGY_HDMI &&
             dst.outputTechnology != DISPLAYCONFIG_OUTPUT_TECHNOLOGY_DISPLAYPORT_EXTERNAL &&
             dst.outputTechnology != DISPLAYCONFIG_OUTPUT_TECHNOLOGY_DVI)) {
            return std::nullopt;
        }
        result = Path{src.id, dst.id};
    }
    return result;
}

class Route {
public:
    Route(IDXGIFactory1& factory, const Selection& selection, Purpose purpose = Purpose::local)
        : factory_(factory), selection_(selection), purpose_(purpose) {
        check(factory.EnumAdapters1(selection.adapter, selected_.adapter.GetAddressOf()),
              "select-display-adapter");
        selected_.luid = verify_adapter();
        Microsoft::WRL::ComPtr<IDXGIOutput> output;
        check(selected_.adapter->EnumOutputs(selection.output, output.GetAddressOf()), "select-output");
        check(output.As(&output_), "display-output6");
        DXGI_OUTPUT_DESC1 desc{};
        check(output_->GetDesc1(&desc), "display-desc");
        original_ = identity(desc);
        const auto path = physical_path(selection_);
        if (!path) throw Failure{"unsupported-display-path", Exit::unsupported};
        path_ = *path;
    }

    const SelectedAdapter& selected() const { return selected_; }
    IDXGIOutput6& output() const { return *output_.Get(); }
    HMONITOR monitor() const { return reinterpret_cast<HMONITOR>(original_.monitor); }
    FrameSize size() const { return source_size(original_, purpose_).value(); }

    void verify() const {
        verify_adapter();
        DXGI_OUTPUT_DESC1 desc{};
        check(output_->GetDesc1(&desc), "display-current-desc");
        const auto path = physical_path(selection_);
        const bool current = factory_.IsCurrent() && path && path->source == path_.source &&
                             path->target == path_.target;
        if (const auto* reason = reject_output(selection_, desc.AttachedToDesktop != FALSE, current,
                                             upright_sdr(desc), local_name(desc.DeviceName),
                                             identity(desc), original_, purpose_)) {
            throw Failure{reason, Exit::unsupported};
        }
        verify_monitor(desc);
    }

private:
    LUID verify_adapter() const {
        DXGI_ADAPTER_DESC1 desc{};
        check(selected_.adapter->GetDesc1(&desc), "display-adapter-desc");
        if (const auto* reason = host_routing::adapter_rejection(adapter_identity(desc),
                                                               selection_.expected)) {
            throw Failure{reason, Exit::unsupported};
        }
        return desc.AdapterLuid;
    }

    IDXGIFactory1& factory_;
    const Selection& selection_;
    const Purpose purpose_;
    SelectedAdapter selected_{};
    Microsoft::WRL::ComPtr<IDXGIOutput6> output_;
    host_routing::OutputIdentity original_{};
    Path path_{};
};

} // namespace windows_video::display
