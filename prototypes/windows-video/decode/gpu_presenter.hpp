#pragma once

#include "../conversion/synthetic_nv12.hpp"
#include "../present/nv12_reference.hpp"
#include "gpu_statistics.hpp"
#include "player_contract.hpp"

#include <dxgi1_3.h>

#include <cstdio>
#include <exception>
#include <optional>

namespace windows_video::decode_fixture {

inline bool gpu_device_lost(HRESULT hr) noexcept {
    return hr == DXGI_ERROR_DEVICE_REMOVED || hr == DXGI_ERROR_DEVICE_RESET ||
           hr == DXGI_ERROR_DEVICE_HUNG || hr == DXGI_ERROR_DRIVER_INTERNAL_ERROR;
}

struct GpuError final : std::exception {
    GpuError(const char* stage_name, HRESULT hr = E_FAIL, HRESULT reason = S_OK) noexcept
        : stage(stage_name), result(hr), removed_reason(reason) {}
    const char* what() const noexcept override { return stage; }
    bool device_lost() const noexcept {
        return gpu_device_lost(result) || FAILED(removed_reason);
    }

    const char* stage;
    HRESULT result;
    HRESULT removed_reason;
};

// Owned by the player thread. Queue all copies and blits on the decoder's
// protected immediate context. The caller owns the sample until stage returns.
// Keep one current picture for redraw, no sample or presentation queue in RAM.
class GpuPresenter {
    template<class T> using Ptr = Microsoft::WRL::ComPtr<T>;
public:
    GpuPresenter() = default;
    GpuPresenter(const GpuPresenter&) = delete;
    GpuPresenter& operator=(const GpuPresenter&) = delete;
    ~GpuPresenter() { close(); }

    GpuStatistics statistics;

    bool failed() const noexcept { return error_.has_value(); }
    // The first failure is terminal. Call only when failed() is true.
    const GpuError& failure() const noexcept { return *error_; }

    void stage(ID3D11Texture2D& source, UINT subresource) try {
        if (failed()) throw *error_;
        if (closed_ || drawing_) throw GpuError{"gpu-stage-state"};
        D3D11_TEXTURE2D_DESC desc{};
        source.GetDesc(&desc);
        if (!valid_source(desc, subresource)) throw GpuError{"gpu-source", E_INVALIDARG};
        Ptr<ID3D11Device> owner;
        source.GetDevice(owner.GetAddressOf());
        if (!owner || (device_ && owner.Get() != device_.Get())) {
            throw GpuError{"gpu-source-device"};
        }
        if (!picture_) {
            device_ = owner;
            device_->GetImmediateContext(context_.GetAddressOf());
            D3D11_TEXTURE2D_DESC image{};
            image.Width = pattern_width;
            image.Height = pattern_height;
            image.Format = DXGI_FORMAT_NV12;
            image.MipLevels = image.ArraySize = image.SampleDesc.Count = 1;
            image.Usage = D3D11_USAGE_DEFAULT;
            check_hr(device_->CreateTexture2D(&image, nullptr, picture_.GetAddressOf()), "gpu-picture");
        }
        // Even-aligned NV12 region, both planes. MipLevels == 1 makes
        // subresource the array slice. Never scale the eight coded padding rows.
        constexpr D3D11_BOX crop{0, 0, 0, pattern_width, pattern_height, 1};
        context_->CopySubresourceRegion(picture_.Get(), 0, 0, 0, 0, &source, subresource, &crop);
        check_hr(device_->GetDeviceRemovedReason(), "gpu-copy");
        ++copies_;
    } catch (const GpuError& error) {
        record(error);
        throw;
    }

    static std::chrono::steady_clock::time_point slot_time() noexcept {
        return std::chrono::steady_clock::now();
    }

    // A chain is opened by the first draw. Until then there is no prior
    // submission to pace against. prepare() always checks the permit again
    // because a message dispatched by the caller may consume it on a redraw.
    GpuSlot wait_for_slot(std::chrono::milliseconds timeout) try {
        if (!ready_ || permit_) return GpuSlot::ready;
        const auto state = timeout.count() == 0 ? WaitForSingleObject(ready_, 0)
            : MsgWaitForMultipleObjectsEx(1, &ready_, static_cast<DWORD>(timeout.count()),
                                          QS_ALLINPUT, MWMO_INPUTAVAILABLE);
        if (state == WAIT_TIMEOUT) {
            // A lost device may stop signalling entirely. Even a failed
            // poll can now be the last check for an overdue picture.
            if (device_) check_hr(device_->GetDeviceRemovedReason(), "gpu-device");
            if (timeout.count() > 0) ++busy_;
            return GpuSlot::timeout;
        }
        if (state == WAIT_OBJECT_0 + 1) return GpuSlot::messages;
        if (state != WAIT_OBJECT_0) throw GpuError{"gpu-wait", HRESULT_FROM_WIN32(GetLastError())};
        permit_ = true;
        return GpuSlot::ready;
    } catch (const GpuError& error) {
        record(error);
        throw;
    }

    // Accepted means DXGI accepted this submission, including incidental redraws.
    // The player alone accounts for distinct source ticks. Flip presentation
    // cannot establish monitor visibility, full occlusion or scanout.
    template<class Overlay, class Current = bool(*)() noexcept>
    PresentOutcome draw(HWND hwnd, RECT client, player::Bounds fit, bool video,
                        Overlay&& overlay, bool needs_overlay = true,
                        Current current = []() noexcept { return true; },
                        std::uint32_t* video_id = nullptr) noexcept {
        if (closed_ || failed() || drawing_) return PresentOutcome::other;
        if (!visible(hwnd)) return PresentOutcome::hidden;
        drawing_ = true;
        auto result = PresentOutcome::other;
        try {
            sample_display();
            if (prepare(hwnd, client, fit, video)) {
                if (needs_overlay) draw_overlay(overlay);
                // Preparing a new target or obtaining the DC can take time
                // and dispatch messages. Recheck the player's lease last.
                if (!closed_ && !failed() && visible(hwnd) && current()) {
                    result = submit(chain_->Present(0, DXGI_PRESENT_DO_NOT_WAIT));
                    if (result == PresentOutcome::accepted) {
                        UINT count = 0;
                        const auto status = chain_->GetLastPresentCount(&count);
                        const auto id = statistics.submitted(status == S_OK ? count : 0);
                        if (video_id && video) *video_id = id;
                        else statistics.discontinuity(); // UI or incidental video redraw
                    }
                }
            } else {
                result = PresentOutcome::readiness;
            }
        } catch (const GpuError& error) {
            record(error);
        }
        drawing_ = false;
        if (closed_) release();
        return result;
    }

    void close() noexcept {
        if (closed_) return;
        closed_ = true;
        if (!drawing_) release();
    }

private:
    friend struct GpuPresenterProbe;
    static constexpr auto format = DXGI_FORMAT_B8G8R8A8_UNORM;
    static constexpr UINT flags = DXGI_SWAP_CHAIN_FLAG_GDI_COMPATIBLE |
                                  DXGI_SWAP_CHAIN_FLAG_FRAME_LATENCY_WAITABLE_OBJECT;

    static bool valid_source(const D3D11_TEXTURE2D_DESC& d, UINT slice) noexcept {
        return d.Format == DXGI_FORMAT_NV12 && d.Width == pattern_width &&
               (d.Height == pattern_height || d.Height == present_reference::coded_height) &&
               d.MipLevels == 1 && slice < d.ArraySize && d.Usage == D3D11_USAGE_DEFAULT &&
               d.SampleDesc.Count == 1 && d.SampleDesc.Quality == 0;
    }

    static bool visible(HWND hwnd) noexcept {
        return IsWindowVisible(hwnd) && !IsIconic(hwnd);
    }

    void check_hr(HRESULT hr, const char* stage) const {
        if (FAILED(hr)) {
            throw GpuError{stage, hr, device_ ? device_->GetDeviceRemovedReason() : S_OK};
        }
    }

    void record(const GpuError& error) noexcept {
        if (failed()) return;
        error_ = error;
        std::fprintf(stderr, "stage=%s hr=0x%08x removed_reason=0x%08x\n", error.stage,
                     static_cast<unsigned>(error.result), static_cast<unsigned>(error.removed_reason));
    }

    void sample_display() noexcept {
        if (!chain_ || !statistics.pending()) return;
        DXGI_FRAME_STATISTICS frame{};
        if (chain_->GetFrameStatistics(&frame) == S_OK) {
            // SyncQPCTime is a refresh reference, not this picture's timestamp.
            statistics.observe(frame.PresentCount, frame.PresentRefreshCount);
        } else {
            // Includes DXGI_ERROR_FRAME_STATISTICS_DISJOINT. Timing evidence
            // is optional. Device health is checked on the normal draw path.
            statistics.discontinuity();
        }
    }

    void open(HWND hwnd, UINT width, UINT height) {
        Ptr<IDXGIDevice> dxgi;
        Ptr<IDXGIAdapter> adapter;
        Ptr<IDXGIFactory2> factory;
        check_hr(device_.As(&dxgi), "gpu-dxgi");
        check_hr(dxgi->GetAdapter(adapter.GetAddressOf()), "gpu-adapter");
        check_hr(adapter->GetParent(IID_PPV_ARGS(factory.GetAddressOf())), "gpu-factory");
        DXGI_SWAP_CHAIN_DESC1 desc{};
        desc.Width = width;
        desc.Height = height;
        desc.Format = format;
        desc.SampleDesc.Count = 1;
        desc.BufferUsage = DXGI_USAGE_RENDER_TARGET_OUTPUT;
        desc.BufferCount = 2;
        desc.SwapEffect = DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL;
        desc.AlphaMode = DXGI_ALPHA_MODE_IGNORE;
        desc.Flags = flags;
        Ptr<IDXGISwapChain1> swap;
        check_hr(factory->CreateSwapChainForHwnd(device_.Get(), hwnd, &desc, nullptr, nullptr,
                                                swap.GetAddressOf()), "gpu-create-chain");
        check_hr(factory->MakeWindowAssociation(hwnd, DXGI_MWA_NO_WINDOW_CHANGES |
                                               DXGI_MWA_NO_ALT_ENTER), "gpu-windowed");
        check_hr(swap.As(&chain_), "gpu-chain2");
        check_hr(chain_->SetMaximumFrameLatency(1), "gpu-set-latency");
        ready_ = chain_->GetFrameLatencyWaitableObject();
        if (!ready_) throw GpuError{"gpu-latency-handle"};
        hwnd_ = hwnd;
        width_ = width;
        height_ = height;
        std::fputs("gpu_chain=flip_sequential gpu_buffers=2 gpu_latency_limit=1 "
                   "gpu_copy=visible_nv12 gpu_color=studio_bt709_to_full_rgb\n", stderr);
    }

    bool prepare(HWND hwnd, RECT client, player::Bounds fit, bool video) {
        if (!device_ || (video && !picture_) || (hwnd_ && hwnd_ != hwnd) ||
            client.left || client.top || client.right <= 0 || client.bottom <= 0 ||
            !fit.valid() || fit.left < 0 || fit.top < 0 ||
            fit.right > client.right || fit.bottom > client.bottom) {
            throw GpuError{"gpu-layout", E_INVALIDARG};
        }
        check_hr(device_->GetDeviceRemovedReason(), "gpu-device");
        const auto width = static_cast<UINT>(client.right);
        const auto height = static_cast<UINT>(client.bottom);
        if (!chain_) open(hwnd, width, height);
        // Never block a redraw. Keep the permit until a successful
        // submission, including across WAS_STILL_DRAWING.
        if (wait_for_slot(std::chrono::milliseconds::zero()) != GpuSlot::ready) {
            ++busy_;
            return false;
        }
        if (width != width_ || height != height_) {
            statistics.discontinuity();
            release_views();
            check_hr(chain_->ResizeBuffers(0, width, height, DXGI_FORMAT_UNKNOWN, flags), "gpu-resize");
            width_ = width;
            height_ = height;
            ++resizes_;
        }
        if (!surface_) {
            Ptr<ID3D11Texture2D> back;
            check_hr(chain_->GetBuffer(0, IID_PPV_ARGS(back.GetAddressOf())), "gpu-buffer");
            check_hr(back.As(&surface_), "gpu-surface");
            check_hr(device_->CreateRenderTargetView(back.Get(), nullptr, target_.GetAddressOf()),
                     "gpu-target");
        }
        constexpr float black[] = {0, 0, 0, 1};
        context_->ClearRenderTargetView(target_.Get(), black);
        if (video) {
            if (!processor_) configure();
            const RECT dest{fit.left, fit.top, fit.right, fit.bottom};
            video_->VideoProcessorSetOutputTargetRect(processor_.Get(), TRUE, &dest);
            video_->VideoProcessorSetStreamDestRect(processor_.Get(), 0, TRUE, &dest);
            D3D11_VIDEO_PROCESSOR_STREAM stream{};
            stream.Enable = TRUE;
            stream.InputFrameOrField = blits_;
            stream.pInputSurface = input_.Get();
            check_hr(video_->VideoProcessorBlt(processor_.Get(), output_.Get(), blits_, 1, &stream),
                     "gpu-blit");
            ++blits_;
        }
        return true;
    }

    void configure() {
        Ptr<ID3D11VideoDevice> api;
        check_hr(device_.As(&api), "gpu-video-device");
        check_hr(context_.As(&video_), "gpu-video-context");
        D3D11_VIDEO_PROCESSOR_CONTENT_DESC desc{};
        desc.InputFrameFormat = D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE;
        desc.InputFrameRate = {pattern_rate, 1};
        desc.InputWidth = pattern_width;
        desc.InputHeight = pattern_height;
        desc.OutputFrameRate = desc.InputFrameRate;
        desc.OutputWidth = width_;
        desc.OutputHeight = height_;
        desc.Usage = D3D11_VIDEO_USAGE_PLAYBACK_NORMAL;
        Ptr<ID3D11VideoProcessorEnumerator> modes;
        Ptr<ID3D11VideoProcessorEnumerator1> colors;
        check_hr(api->CreateVideoProcessorEnumerator(&desc, modes.GetAddressOf()), "gpu-video-modes");
        check_hr(modes.As(&colors), "gpu-color-modes");
        constexpr auto yuv = DXGI_COLOR_SPACE_YCBCR_STUDIO_G22_LEFT_P709;
        constexpr auto rgb = DXGI_COLOR_SPACE_RGB_FULL_G22_NONE_P709;
        BOOL supported = FALSE;
        check_hr(colors->CheckVideoProcessorFormatConversion(DXGI_FORMAT_NV12, yuv, format, rgb,
                                                             &supported), "gpu-color-query");
        if (!supported) throw GpuError{"gpu-bt709", DXGI_ERROR_UNSUPPORTED};
        check_hr(api->CreateVideoProcessor(modes.Get(), 0, processor_.GetAddressOf()), "gpu-processor");
        D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC in{};
        in.ViewDimension = D3D11_VPIV_DIMENSION_TEXTURE2D;
        check_hr(api->CreateVideoProcessorInputView(picture_.Get(), modes.Get(), &in,
                                                   input_.GetAddressOf()), "gpu-input");
        Ptr<ID3D11Texture2D> back;
        check_hr(surface_.As(&back), "gpu-output-buffer");
        D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC out{};
        out.ViewDimension = D3D11_VPOV_DIMENSION_TEXTURE2D;
        check_hr(api->CreateVideoProcessorOutputView(back.Get(), modes.Get(), &out,
                                                    output_.GetAddressOf()), "gpu-output");
        const RECT src{0, 0, pattern_width, pattern_height};
        video_->VideoProcessorSetStreamSourceRect(processor_.Get(), 0, TRUE, &src);
        video_->VideoProcessorSetStreamFrameFormat(processor_.Get(), 0, desc.InputFrameFormat);
        video_->VideoProcessorSetStreamAutoProcessingMode(processor_.Get(), 0, FALSE);
        video_->VideoProcessorSetStreamColorSpace1(processor_.Get(), 0, yuv);
        video_->VideoProcessorSetOutputColorSpace1(processor_.Get(), rgb);
    }

    // The ordinary video path never acquires an HDC. For controls and the
    // waiting screen, return it to DXGI before any further D3D calls or resize.
    template<class Overlay>
    void draw_overlay(Overlay& overlay) {
        HDC dc = nullptr;
        check_hr(surface_->GetDC(FALSE, &dc), "gpu-overlay-dc");
        // The font belongs to the window and can change on a DPI event.
        // Never leave it selected into a reusable swap-chain DC.
        const auto saved = SaveDC(dc);
        bool ok = false;
        try {
            ok = saved && overlay(dc);
        } catch (...) {
            ok = false;
        }
        const bool restored = saved && RestoreDC(dc, saved);
        const auto flushed = GdiFlush();
        check_hr(surface_->ReleaseDC(nullptr), "gpu-overlay-release");
        if (!ok || !restored || !flushed) throw GpuError{"gpu-overlay"};
        ++overlays_;
    }

    PresentOutcome submit(HRESULT status) {
        if (status == DXGI_ERROR_WAS_STILL_DRAWING) {
            ++busy_;
            return PresentOutcome::busy;
        }
        if (status == DXGI_STATUS_OCCLUDED) {
            ++occluded_;
            return PresentOutcome::occluded;
        }
        check_hr(status, "gpu-present");
        if (status != S_OK) throw GpuError{"gpu-present-status", status};
        permit_ = false;
        ++accepted_;
        return PresentOutcome::accepted;
    }

    void release_views() noexcept {
        output_.Reset();
        input_.Reset();
        processor_.Reset();
        video_.Reset();
        target_.Reset();
        surface_.Reset();
    }

    void release() noexcept {
        // One final non-blocking query. Never wait for more observations.
        sample_display();
        statistics.discontinuity();
        release_views();
        if (ready_) CloseHandle(ready_);
        ready_ = nullptr;
        hwnd_ = nullptr;
        chain_.Reset();
        picture_.Reset();
        if (context_) context_->Flush();
        context_.Reset();
        device_.Reset();
        if (copies_ || failed()) {
            std::fprintf(stderr, "gpu_copies=%u gpu_blits=%u gpu_overlays=%u dxgi_accepted_all=%u "
                         "gpu_busy=%u dxgi_occluded_status=%u gpu_resizes=%u gpu_errors=%u\n",
                         copies_, blits_, overlays_, accepted_, busy_, occluded_, resizes_,
                         static_cast<unsigned>(failed()));
        }
    }

    Ptr<ID3D11Device> device_;
    Ptr<ID3D11DeviceContext> context_;
    Ptr<ID3D11Texture2D> picture_;
    Ptr<IDXGISwapChain2> chain_;
    Ptr<IDXGISurface1> surface_;
    Ptr<ID3D11RenderTargetView> target_;
    Ptr<ID3D11VideoContext1> video_;
    Ptr<ID3D11VideoProcessor> processor_;
    Ptr<ID3D11VideoProcessorInputView> input_;
    Ptr<ID3D11VideoProcessorOutputView> output_;
    HWND hwnd_ = nullptr;
    HANDLE ready_ = nullptr;
    UINT width_ = 0, height_ = 0;
    UINT copies_ = 0, blits_ = 0, overlays_ = 0, accepted_ = 0;
    UINT busy_ = 0, occluded_ = 0, resizes_ = 0;
    bool drawing_ = false, closed_ = false, permit_ = false;
    std::optional<GpuError> error_;
};

} // namespace windows_video::decode_fixture
