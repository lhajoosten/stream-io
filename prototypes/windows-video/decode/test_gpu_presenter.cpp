// Windows-only. WARP and an owned HWND, no hardware adapter selection,
// capture, decoder, desktop sampling or input injection.
#define WIN32_LEAN_AND_MEAN
#define NOMINMAX
#include "gpu_presenter.hpp"

#include <chrono>
#include <cstdlib>
#include <string_view>

namespace windows_video::decode_fixture {

using Microsoft::WRL::ComPtr;

void require(bool ok, const char* stage) {
    if (!ok) throw GpuError{stage};
}

struct GpuPresenterProbe {
    static void vectors() {
        D3D11_TEXTURE2D_DESC desc{};
        desc.Format = DXGI_FORMAT_NV12;
        desc.Width = pattern_width;
        desc.Height = 1088;
        desc.ArraySize = 3;
        desc.MipLevels = desc.SampleDesc.Count = 1;
        require(GpuPresenter::valid_source(desc, 2) &&
                !GpuPresenter::valid_source(desc, 3), "array-slice");
        desc.Height = 1080;
        require(GpuPresenter::valid_source(desc, 0), "unpad");
        desc.Height = 1084;
        require(!GpuPresenter::valid_source(desc, 0), "invalid-crop");
        desc.Height = 1088;
        desc.MipLevels = 2;
        require(!GpuPresenter::valid_source(desc, 0), "mip-slice");

        GpuPresenter gpu;
        gpu.permit_ = true;
        require(gpu.submit(DXGI_ERROR_WAS_STILL_DRAWING) == PresentOutcome::busy &&
                gpu.submit(DXGI_STATUS_OCCLUDED) == PresentOutcome::occluded && gpu.permit_ && !gpu.failed() &&
                gpu.busy_ == 1 && gpu.occluded_ == 1 && !gpu.accepted_, "backpressure");
        require(gpu.submit(S_OK) == PresentOutcome::accepted && gpu.accepted_ == 1 && !gpu.permit_, "accepted");
        try {
            gpu.submit(DXGI_ERROR_DEVICE_REMOVED);
        } catch (const GpuError& error) {
            gpu.record(error);
        }
        gpu.close();
        gpu.close();
        require(gpu.failed() && gpu.failure().device_lost() && gpu.accepted_ == 1 &&
                GpuError{"removed", E_FAIL, DXGI_ERROR_DEVICE_RESET}.device_lost() &&
                !GpuError{"unsupported", DXGI_ERROR_UNSUPPORTED}.device_lost(), "loss");
        std::puts("simulated source, busy, occlusion, acceptance and loss vectors passed");
    }

    // Substitute an owned auto-reset event for the DXGI latency object.
    // These Win32 wait checks do not depend on WARP support or timer precision.
    static void wait_vectors() {
        using namespace std::chrono_literals;
        GpuPresenter gpu;
        gpu.ready_ = CreateEventW(nullptr, FALSE, FALSE, nullptr);
        require(gpu.ready_ != nullptr, "create-latency-event");
        require(gpu.wait_for_slot(0ms) == GpuSlot::timeout, "initial-poll");

        // Test the two MsgWait wake sources independently. The message
        // queue may win when both are ready with MWMO_INPUTAVAILABLE.
        require(SetEvent(gpu.ready_) != 0, "signal-ready-wait");
        require(gpu.wait_for_slot(4ms) == GpuSlot::ready, "ready-wake");
        require(gpu.permit_, "ready-wake-permit");
        require(gpu.submit(S_OK) == PresentOutcome::accepted, "ready-wake-submit");
        require(gpu.wait_for_slot(0ms) == GpuSlot::timeout, "ready-wake-consumed");

        MSG msg{};
        PeekMessageW(&msg, nullptr, 0, 0, PM_NOREMOVE); // create the thread queue
        require(PostThreadMessageW(GetCurrentThreadId(), WM_APP, 0, 0) != 0, "post-input");
        require(gpu.wait_for_slot(4ms) == GpuSlot::messages, "queued-input");
        require(!gpu.permit_, "input-no-permit");

        // Leave the message queued. With both sources ready, production's
        // initial zero-time poll checks the event alone before any MsgWait.
        require(SetEvent(gpu.ready_) != 0, "signal-priority-poll");
        using Clock = std::chrono::steady_clock;
        const auto ready = wait_for_gpu(Clock::now() + 500ms, [&](auto timeout) {
            require(timeout == 0ms, "priority-poll-only");
            return gpu.wait_for_slot(timeout);
        }, [] { return false; }, [] { return Clock::now(); });
        require(ready.result == SlotResult::ready && !ready.elapsed_us, "priority-poll-ready");
        require(gpu.permit_, "priority-poll-permit");
        require(gpu.wait_for_slot(0ms) == GpuSlot::ready, "permit-retained");
        require(PeekMessageW(&msg, nullptr, WM_APP, WM_APP, PM_REMOVE) != 0, "input-preserved");
        require(msg.message == WM_APP, "input-identity");
        require(gpu.submit(S_OK) == PresentOutcome::accepted, "priority-submit");
        require(!gpu.permit_, "permit-consumed");
        require(gpu.wait_for_slot(0ms) == GpuSlot::timeout, "single-permit");
        gpu.close();
        check_closed(gpu);
    }

    // Exercise the real chain and GDI interop even on WARP implementations
    // without video processing. Substitute only the decoder's device.
    static void attach(GpuPresenter& gpu, ID3D11Device* device) {
        gpu.device_ = device;
        device->GetImmediateContext(gpu.context_.GetAddressOf());
    }

    static void inspect(const GpuPresenter& gpu, UINT accepted) {
        DXGI_SWAP_CHAIN_DESC1 desc{};
        UINT latency = 0;
        require(gpu.chain_ && gpu.chain_->GetDesc1(&desc) == S_OK &&
                gpu.chain_->GetMaximumFrameLatency(&latency) == S_OK && latency == 1 &&
                desc.BufferCount == 2 && desc.SwapEffect == DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL &&
                desc.Width == gpu.width_ && desc.Height == gpu.height_ &&
                gpu.accepted_ == accepted, "chain-state");
    }

    static void check_closed(const GpuPresenter& gpu) {
        require(gpu.closed_ && !gpu.ready_ && !gpu.surface_ && !gpu.chain_ &&
                !gpu.context_ && !gpu.device_ && !gpu.picture_ && !gpu.statistics.pending(), "release");
    }
};

namespace {

constexpr RECT client{0, 0, 1440, 900};
constexpr auto fit = player::fit_picture(client.right, client.bottom);
static_assert(fit.left == 0 && fit.top == 45 && fit.width() == 1440 && fit.height() == 810);

struct Window {
    HWND hwnd = CreateWindowExW(WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW, L"STATIC", L"GPU test",
        WS_POPUP, 0, 0, client.right, client.bottom, nullptr, nullptr, GetModuleHandleW(nullptr), nullptr);
    ~Window() { if (hwnd) DestroyWindow(hwnd); }
};

// WARP fixture retries are external to the single-attempt production draw.
template<class Attempt>
void until_ready(HWND hwnd, GpuPresenter& gpu, Attempt attempt) {
    const auto deadline = std::chrono::steady_clock::now() + std::chrono::seconds(3);
    while (!attempt()) {
        if (gpu.failed()) throw gpu.failure();
        require(std::chrono::steady_clock::now() < deadline, "warp-timeout");
        MSG msg{};
        while (PeekMessageW(&msg, hwnd, 0, 0, PM_REMOVE)) DispatchMessageW(&msg);
        Sleep(1);
    }
}

void check_chain(ID3D11Device* device) {
    Window window;
    const auto hwnd = window.hwnd;
    require(hwnd != nullptr, "warp-window");
    GpuPresenter gpu;
    GpuPresenterProbe::attach(gpu, device);
    const auto overlay = [](HDC dc) {
        return GetPixel(dc, 10, 10) == 0 && PatBlt(dc, 0, 0, 40, 40, WHITENESS) &&
               GetPixel(dc, 10, 10) == RGB(255, 255, 255);
    };
    require(gpu.draw(hwnd, client, fit, false, overlay) == PresentOutcome::hidden && !gpu.failed(), "hidden");
    ShowWindow(hwnd, SW_SHOWNOACTIVATE);
    bool expired = false;
    until_ready(hwnd, gpu, [&] {
        require(gpu.draw(hwnd, client, fit, false, overlay, true, [&]() noexcept {
            expired = true;
            return false;
        }) != PresentOutcome::accepted, "stale-submission");
        return expired;
    });
    GpuPresenterProbe::inspect(gpu, 0);
    until_ready(hwnd, gpu, [&] {
        return gpu.draw(hwnd, client, fit, false, overlay) == PresentOutcome::accepted;
    });
    GpuPresenterProbe::inspect(gpu, 1);
    ShowWindow(hwnd, SW_SHOWMINNOACTIVE);
    require(IsIconic(hwnd) && gpu.draw(hwnd, client, fit, false, overlay) == PresentOutcome::hidden, "minimize");
    ShowWindow(hwnd, SW_RESTORE);
    require(SetWindowPos(hwnd, nullptr, 0, 0, 801, 451,
                         SWP_NOZORDER | SWP_NOACTIVATE) != 0, "resize");
    until_ready(hwnd, gpu, [&] {
        return gpu.draw(hwnd, {0, 0, 801, 451}, player::fit_picture(801, 451), false,
                        [](HDC) { return false; }, false) == PresentOutcome::accepted;
    });
    GpuPresenterProbe::inspect(gpu, 2);
    require(!gpu.statistics.pending() && !gpu.statistics.observed, "redraw-credit");
    until_ready(hwnd, gpu, [&] {
        require(gpu.draw(hwnd, {0, 0, 801, 451}, player::fit_picture(801, 451), false,
                          [](HDC) { return false; }) != PresentOutcome::accepted, "bad-overlay-submitted");
        return gpu.failed();
    });
    require(gpu.failed() && !gpu.failure().device_lost() &&
            std::string_view(gpu.failure().what()) == "gpu-overlay", "overlay-error");
    gpu.close();
    gpu.close();
    GpuPresenterProbe::check_closed(gpu);
    std::puts("WARP flip, stale guard, overlay, minimize, resize and teardown passed");
}

bool close_color(COLORREF actual, present_reference::Color expected) {
    const auto bgra = present_reference::bgra(expected);
    return actual != CLR_INVALID &&
           std::abs(GetRValue(actual) - bgra[2]) <= 4 &&
           std::abs(GetGValue(actual) - bgra[1]) <= 4 &&
           std::abs(GetBValue(actual) - bgra[0]) <= 4;
}

void check_video(ID3D11Device* device) {
    UINT support = 0;
    const auto query = device->CheckFormatSupport(DXGI_FORMAT_NV12, &support);
    if (FAILED(query)) throw GpuError{"warp-nv12", query, device->GetDeviceRemovedReason()};
    if (!(support & D3D11_FORMAT_SUPPORT_TEXTURE2D)) {
        throw GpuError{"warp-nv12", DXGI_ERROR_UNSUPPORTED};
    }
    // Slice zero is all zeros. Slice one has contrasting padding and
    // reverses bar order below the midpoint. Release both before rendering.
    namespace ref = present_reference;
    std::vector<BYTE> empty(ref::nv12_size), bars(ref::nv12_size);
    for (std::size_t row = 0; row < ref::coded_rows; ++row) {
        for (std::size_t x = 0; x < ref::frame_width; ++x) {
            const auto code = ref::fixture_color(row, x);
            bars[row * ref::frame_width + x] = code.y;
            bars[ref::y_size + row / 2 * ref::frame_width + x] = x % 2 ? code.v : code.u;
        }
    }
    D3D11_TEXTURE2D_DESC desc{};
    desc.Width = pattern_width;
    desc.Height = ref::coded_height;
    desc.MipLevels = desc.SampleDesc.Count = 1;
    desc.ArraySize = 2;
    desc.Format = DXGI_FORMAT_NV12;
    const D3D11_SUBRESOURCE_DATA data[] = {{empty.data(), pattern_width, 0},
                                          {bars.data(), pattern_width, 0}};
    ComPtr<ID3D11Texture2D> source;
    const auto created = device->CreateTexture2D(&desc, data, source.GetAddressOf());
    if (FAILED(created)) throw GpuError{"warp-array", created, device->GetDeviceRemovedReason()};
    Window window;
    require(window.hwnd != nullptr, "warp-video-window");
    GpuPresenter gpu;
    gpu.stage(*source.Get(), 1);
    source.Reset();
    ShowWindow(window.hwnd, SW_SHOWNOACTIVATE);
    std::uint32_t id = 0;
    until_ready(window.hwnd, gpu, [&] {
        return gpu.draw(window.hwnd, client, fit, true, [](HDC dc) {
            for (std::size_t i = 0; i < ref::bars.size(); ++i) {
                const int x = static_cast<int>(i) * 360 + 180;
                if (!close_color(GetPixel(dc, x, fit.top + 8), ref::bars[i]) ||
                    !close_color(GetPixel(dc, x, fit.bottom - 2), ref::bars[3 - i]) ||
                    GetPixel(dc, x, fit.top - 1) != 0 || GetPixel(dc, x, fit.bottom) != 0) {
                    return false;
                }
            }
            return true;
        }, true, []() noexcept { return true; }, &id) == PresentOutcome::accepted;
    });
    GpuPresenterProbe::inspect(gpu, 1);
    gpu.statistics.accepted_video(id);
    require(gpu.statistics.pending() == (id != 0), "matched-present-id");
    gpu.close();
    require(gpu.statistics.observed <= 1 && !gpu.statistics.refresh_gaps.count, "single-video");
    GpuPresenterProbe::check_closed(gpu);
    std::puts("WARP NV12 array slice, crop, BT.709 and centered 1440x810 passed");
}

} // namespace
} // namespace windows_video::decode_fixture

int main() try {
    using namespace windows_video::decode_fixture;
    GpuPresenterProbe::vectors();
    GpuPresenterProbe::wait_vectors();
    ComPtr<ID3D11Device> device;
    const auto hr = D3D11CreateDevice(nullptr, D3D_DRIVER_TYPE_WARP, nullptr,
        D3D11_CREATE_DEVICE_BGRA_SUPPORT, nullptr, 0, D3D11_SDK_VERSION,
        device.GetAddressOf(), nullptr, nullptr);
    if (FAILED(hr)) throw GpuError{"warp-device", hr};
    check_chain(device.Get());
    check_chain(device.Get());
    check_video(device.Get());
    return 0;
} catch (const windows_video::decode_fixture::GpuError& error) {
    std::fprintf(stderr, "WARP stage=%s result=0x%08x\n", error.what(),
                 static_cast<unsigned>(error.result));
    const std::string_view stage(error.what());
    // CheckFormatSupport can also return E_FAIL for an unsupported format.
    const bool missing_nv12 = stage == "warp-nv12" && error.result == E_FAIL;
    const bool capability = stage == "warp-device" || stage == "warp-nv12" ||
        stage == "gpu-create-chain" || stage == "gpu-video-device" || stage == "gpu-video-context" ||
        stage == "gpu-video-modes" || stage == "gpu-color-modes" || stage == "gpu-color-query" ||
        stage == "gpu-bt709";
    if (!error.device_lost() && capability &&
        (missing_nv12 || error.result == E_NOINTERFACE || error.result == E_NOTIMPL ||
         error.result == DXGI_ERROR_UNSUPPORTED || error.result == DXGI_ERROR_NOT_CURRENTLY_AVAILABLE)) {
        return 77; // Report the missing capability, never count it as a pass.
    }
    return 1;
}
