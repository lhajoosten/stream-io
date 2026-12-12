#pragma once

#include "display_owner.hpp"
#include "encoder.hpp"

namespace windows_video::display {

using Microsoft::WRL::ComPtr;

constexpr auto bgra = DXGI_FORMAT_B8G8R8A8_UNORM;

inline D3D11_VIDEO_PROCESSOR_CONTENT_DESC desktop_content(FrameSize source) {
    D3D11_VIDEO_PROCESSOR_CONTENT_DESC content{};
    content.InputFrameFormat = D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE;
    content.InputFrameRate = {pattern_rate, 1};
    content.InputWidth = source.width;
    content.InputHeight = source.height;
    content.OutputFrameRate = content.InputFrameRate;
    content.OutputWidth = encoded_size.width;
    content.OutputHeight = encoded_size.height;
    content.Usage = D3D11_VIDEO_USAGE_PLAYBACK_NORMAL;
    return content;
}

inline RECT full_rect(FrameSize size) {
    return {0, 0, static_cast<LONG>(size.width), static_cast<LONG>(size.height)};
}

inline bool matches_source(const D3D11_TEXTURE2D_DESC& desc, FrameSize size) {
    return desc.Width == size.width && desc.Height == size.height && desc.Format == bgra &&
           desc.MipLevels == 1 && desc.ArraySize == 1 &&
           desc.SampleDesc.Count == 1 && desc.SampleDesc.Quality == 0;
}

// Same verified D3D11 device and immediate context as the MFT. Duplication
// surfaces need not support processor views. Queue a GPU copy into a private
// input while the lease is held. Never map it or give the MFT a leased frame.
class DesktopConverter {
public:
    DesktopConverter(const VideoDevice& graphics, FrameSize source)
        : graphics_(graphics), source_(source) {
        auto* device = graphics_.device.Get();
        check(graphics_.device.As(&video_), "display-video-device", device);
        check(graphics_.context.As(&context_), "display-video-context", device);
        const auto content = desktop_content(source_);
        check(video_->CreateVideoProcessorEnumerator(&content, enumerator_.GetAddressOf()),
              "display-video-modes", device);
        ComPtr<ID3D11VideoProcessorEnumerator1> modes;
        check(enumerator_.As(&modes), "display-conversion-modes", device);
        constexpr auto rgb = DXGI_COLOR_SPACE_RGB_FULL_G22_NONE_P709;
        constexpr auto yuv = DXGI_COLOR_SPACE_YCBCR_STUDIO_G22_LEFT_P709;
        BOOL supported = FALSE;
        check(modes->CheckVideoProcessorFormatConversion(bgra, rgb, DXGI_FORMAT_NV12, yuv,
                                                        &supported), "display-color", device);
        if (!supported) throw Failure{"unsupported-display-color", Exit::unsupported};
        check(video_->CreateVideoProcessor(enumerator_.Get(), 0, processor_.GetAddressOf()),
              "display-processor", device);
        input_ = make_texture(source_, bgra, 0);
        D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC view{};
        view.ViewDimension = D3D11_VPIV_DIMENSION_TEXTURE2D;
        check(video_->CreateVideoProcessorInputView(input_.Get(), enumerator_.Get(), &view,
                                                   input_view_.GetAddressOf()),
              "display-input-view", device);
        auto* processor = processor_.Get();
        // The processor scales the entire desktop during GPU color conversion.
        // CopyResource below always operates between identical native sizes.
        const auto full = full_rect(source_);
        const auto target = full_rect(encoded_size);
        context_->VideoProcessorSetStreamFrameFormat(processor, 0, content.InputFrameFormat);
        context_->VideoProcessorSetStreamAutoProcessingMode(processor, 0, FALSE);
        context_->VideoProcessorSetStreamSourceRect(processor, 0, TRUE, &full);
        context_->VideoProcessorSetStreamDestRect(processor, 0, TRUE, &target);
        context_->VideoProcessorSetOutputTargetRect(processor, TRUE, &target);
        context_->VideoProcessorSetStreamColorSpace1(processor, 0, rgb);
        context_->VideoProcessorSetOutputColorSpace1(processor, yuv);
    }

    void copy(const ComPtr<IDXGIResource>& resource) {
        ComPtr<ID3D11Texture2D> texture;
        check(resource.As(&texture), "display-frame-texture");
        D3D11_TEXTURE2D_DESC desc{};
        texture->GetDesc(&desc);
        ComPtr<ID3D11Device> owner;
        texture->GetDevice(owner.GetAddressOf());
        if (owner.Get() != graphics_.device.Get() || !matches_source(desc, source_)) {
            throw Failure{"display-texture-changed", Exit::mismatch};
        }
        graphics_.context->CopyResource(input_.Get(), texture.Get());
        check(graphics_.device->GetDeviceRemovedReason(), "display-copy", graphics_.device.Get());
    }

    ComPtr<ID3D11Texture2D> convert(UINT tick) {
        auto output = make_texture(encoded_size, DXGI_FORMAT_NV12,
                                   D3D11_BIND_RENDER_TARGET | D3D11_BIND_VIDEO_ENCODER);
        D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC view{};
        view.ViewDimension = D3D11_VPOV_DIMENSION_TEXTURE2D;
        ComPtr<ID3D11VideoProcessorOutputView> target;
        check(video_->CreateVideoProcessorOutputView(output.Get(), enumerator_.Get(), &view,
                                                    target.GetAddressOf()),
              "display-output-view", graphics_.device.Get());
        D3D11_VIDEO_PROCESSOR_STREAM stream{};
        stream.Enable = TRUE;
        stream.pInputSurface = input_view_.Get();
        check(context_->VideoProcessorBlt(processor_.Get(), target.Get(), tick, 1, &stream),
              "display-convert", graphics_.device.Get());
        return output;
    }

private:
    ComPtr<ID3D11Texture2D> make_texture(FrameSize size, DXGI_FORMAT format, UINT bind) const {
        D3D11_TEXTURE2D_DESC desc{};
        desc.Width = size.width;
        desc.Height = size.height;
        desc.Format = format;
        desc.MipLevels = 1;
        desc.ArraySize = 1;
        desc.SampleDesc.Count = 1;
        desc.Usage = D3D11_USAGE_DEFAULT;
        desc.BindFlags = bind;
        ComPtr<ID3D11Texture2D> texture;
        check(graphics_.device->CreateTexture2D(&desc, nullptr, texture.GetAddressOf()),
              "display-create-texture", graphics_.device.Get());
        return texture;
    }

    const VideoDevice& graphics_;
    const FrameSize source_;
    ComPtr<ID3D11VideoDevice> video_;
    ComPtr<ID3D11VideoContext1> context_;
    ComPtr<ID3D11VideoProcessorEnumerator> enumerator_;
    ComPtr<ID3D11VideoProcessor> processor_;
    ComPtr<ID3D11Texture2D> input_;
    ComPtr<ID3D11VideoProcessorInputView> input_view_;
};

// Shared input only. Each executable supplies its own permission checks and
// output policy. This class has no way to retain or emit encoded bytes.
template <class Owner>
class DisplayCapture {
public:
    DisplayCapture(const VideoDevice& graphics, const Owner& owner, const Route& route)
        : device_(*graphics.device.Get()), owner_(owner), route_(route),
          converter_(graphics, route.size()) {}

    bool live_timing() const { return true; }
    std::uint64_t source_qpc() const { return updates_.last; }

    std::optional<std::uint64_t> poll(const sustained::Progress& progress, std::uint64_t now,
                                      std::uint64_t epoch) {
        owner_.verify();
        return poll_due(progress, now, epoch, [&](std::uint64_t deadline) {
            deadline_ = deadline;
            frequency_ = progress.frequency();
            return acquire(epoch);
        }, encoder::qpc);
    }

private:
    bool acquire(std::uint64_t epoch) {
        verify();
        if (encoder::qpc() >= deadline_) return false;
        if (!duplication_) {
            check(route_.output().DuplicateOutput(&device_, duplication_.GetAddressOf()),
                  "duplicate-selected-display", &device_);
            DXGI_OUTDUPL_DESC desc{};
            duplication_->GetDesc(&desc);
            const auto source = route_.size();
            if (desc.ModeDesc.Width != source.width || desc.ModeDesc.Height != source.height ||
                desc.ModeDesc.Format != bgra || desc.Rotation != DXGI_MODE_ROTATION_IDENTITY ||
                desc.ModeDesc.ScanlineOrdering == DXGI_MODE_SCANLINE_ORDER_UPPER_FIELD_FIRST ||
                desc.ModeDesc.ScanlineOrdering == DXGI_MODE_SCANLINE_ORDER_LOWER_FIELD_FIRST) {
                throw Failure{"display-duplication-mode", Exit::unsupported};
            }
            verify();
        }
        DXGI_OUTDUPL_FRAME_INFO info{};
        ComPtr<IDXGIResource> acquired;
        const auto started = encoder::qpc();
        if (started >= deadline_) return false;
        const auto result = duplication_->AcquireNextFrame(0, &info, acquired.GetAddressOf());
        if (result == DXGI_ERROR_WAIT_TIMEOUT) return false;
        check(result, "acquire-display-frame", &device_);
        Lease lease(*duplication_.Get());
        bool fresh = false;
        {
            // Destroy resource references before releasing, even on failure.
            const auto resource = std::move(acquired);
            if (result != S_OK || !resource) throw Failure{"display-frame", Exit::error};
            verify();
            const auto now = encoder::qpc();
            fresh = updates_.accept(info.LastPresentTime.QuadPart, info.ProtectedContentMaskedOut != FALSE,
                                    now, epoch, frequency_) && now < deadline_;
            if (fresh) {
                converter_.copy(resource);
                acquisition_qpc_ = started;
            }
        }
        check(lease.release(), "release-display-frame", &device_);
        return fresh;
    }

public:
    ComPtr<ID3D11Texture2D> texture(UINT tick) { return converter_.convert(tick); }

    void before_submit() const {
        verify();
        const auto now = encoder::qpc();
        if (now >= deadline_ || now < updates_.last || now - updates_.last > frequency_ / 10) {
            throw Failure{"display-stale-before-submit", Exit::error};
        }
    }

    void stop() noexcept { duplication_.Reset(); }

    void report() const {
        std::printf("source=selected-display pointer_only=%u obsolete_updates=%u\n",
                    updates_.pointer_only, updates_.skipped);
    }

protected:
    // The local diagnostic reports the original desktop update. The sharing
    // trial measures from initiation of the successful acquisition (C1).
    std::uint64_t acquisition_qpc() const { return acquisition_qpc_; }

    void verify() const {
        route_.verify();
        owner_.verify();
    }

private:
    ID3D11Device& device_;
    const Owner& owner_;
    const Route& route_;
    DesktopConverter converter_;
    ComPtr<IDXGIOutputDuplication> duplication_;
    Updates updates_;
    std::uint64_t acquisition_qpc_ = 0;
    std::uint64_t deadline_ = 0;
    std::uint64_t frequency_ = 0;
};

} // namespace windows_video::display
