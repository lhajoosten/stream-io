#define WIN32_LEAN_AND_MEAN
#define NOMINMAX
#include "display_owner.hpp"
#include "encoder.hpp"

namespace {

using namespace windows_video;
using namespace windows_video::encoder;
using namespace windows_video::display;

constexpr auto bgra = DXGI_FORMAT_B8G8R8A8_UNORM;

// Same verified D3D11 device and immediate context as the MFT. Duplication
// surfaces need not support processor views. Queue a GPU copy into a private
// input while the lease is held. Never map it or give the MFT a leased frame.
class DesktopConverter {
public:
    explicit DesktopConverter(const VideoDevice& graphics) : graphics_(graphics) {
        auto* device = graphics_.device.Get();
        check(graphics_.device.As(&video_), "display-video-device", device);
        check(graphics_.context.As(&context_), "display-video-context", device);
        D3D11_VIDEO_PROCESSOR_CONTENT_DESC content{};
        content.InputFrameFormat = D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE;
        content.InputFrameRate = {pattern_rate, 1};
        content.InputWidth = pattern_width;
        content.InputHeight = pattern_height;
        content.OutputFrameRate = content.InputFrameRate;
        content.OutputWidth = content.InputWidth;
        content.OutputHeight = content.InputHeight;
        content.Usage = D3D11_VIDEO_USAGE_PLAYBACK_NORMAL;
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
        input_ = make_texture(bgra, 0);
        D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC view{};
        view.ViewDimension = D3D11_VPIV_DIMENSION_TEXTURE2D;
        check(video_->CreateVideoProcessorInputView(input_.Get(), enumerator_.Get(), &view,
                                                   input_view_.GetAddressOf()),
              "display-input-view", device);
        auto* processor = processor_.Get();
        const RECT bounds{0, 0, pattern_width, pattern_height};
        context_->VideoProcessorSetStreamFrameFormat(processor, 0, content.InputFrameFormat);
        context_->VideoProcessorSetStreamAutoProcessingMode(processor, 0, FALSE);
        context_->VideoProcessorSetStreamSourceRect(processor, 0, TRUE, &bounds);
        context_->VideoProcessorSetStreamDestRect(processor, 0, TRUE, &bounds);
        context_->VideoProcessorSetOutputTargetRect(processor, TRUE, &bounds);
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
        if (owner.Get() != graphics_.device.Get() || desc.Width != pattern_width ||
            desc.Height != pattern_height || desc.Format != bgra || desc.MipLevels != 1 ||
            desc.ArraySize != 1 || desc.SampleDesc.Count != 1 || desc.SampleDesc.Quality != 0) {
            throw Failure{"display-texture-changed", Exit::mismatch};
        }
        graphics_.context->CopyResource(input_.Get(), texture.Get());
        check(graphics_.device->GetDeviceRemovedReason(), "display-copy", graphics_.device.Get());
    }

    ComPtr<ID3D11Texture2D> convert(UINT tick) {
        auto output = make_texture(DXGI_FORMAT_NV12, D3D11_BIND_RENDER_TARGET | D3D11_BIND_VIDEO_ENCODER);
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
    ComPtr<ID3D11Texture2D> make_texture(DXGI_FORMAT format, UINT bind) const {
        D3D11_TEXTURE2D_DESC desc{};
        desc.Width = pattern_width;
        desc.Height = pattern_height;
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
    ComPtr<ID3D11VideoDevice> video_;
    ComPtr<ID3D11VideoContext1> context_;
    ComPtr<ID3D11VideoProcessorEnumerator> enumerator_;
    ComPtr<ID3D11VideoProcessor> processor_;
    ComPtr<ID3D11Texture2D> input_;
    ComPtr<ID3D11VideoProcessorInputView> input_view_;
};

class DisplaySource {
public:
    DisplaySource(const VideoDevice& graphics, const OwnerWindow& owner, const Route& route)
        : device_(*graphics.device.Get()), owner_(owner), route_(route), converter_(graphics) {}

    bool live_timing() const { return true; }
    std::uint64_t source_qpc() const { return updates_.last; }

    const char* mode() const { return "local-display"; }

    std::optional<std::uint64_t> poll(const sustained::Progress& progress, std::uint64_t now,
                                      std::uint64_t epoch) {
        owner_.verify();
        return poll_due(progress, now, epoch, [&](std::uint64_t deadline) {
            deadline_ = deadline;
            frequency_ = progress.frequency();
            return acquire(epoch);
        }, qpc);
    }

private:
    bool acquire(std::uint64_t epoch) {
        verify();
        if (qpc() >= deadline_) return false;
        if (!duplication_) {
            check(route_.output().DuplicateOutput(&device_, duplication_.GetAddressOf()),
                  "duplicate-selected-display", &device_);
            DXGI_OUTDUPL_DESC desc{};
            duplication_->GetDesc(&desc);
            if (desc.ModeDesc.Width != pattern_width || desc.ModeDesc.Height != pattern_height ||
                desc.ModeDesc.Format != bgra || desc.Rotation != DXGI_MODE_ROTATION_IDENTITY ||
                desc.ModeDesc.ScanlineOrdering == DXGI_MODE_SCANLINE_ORDER_UPPER_FIELD_FIRST ||
                desc.ModeDesc.ScanlineOrdering == DXGI_MODE_SCANLINE_ORDER_LOWER_FIELD_FIRST) {
                throw Failure{"display-duplication-mode", Exit::unsupported};
            }
            verify();
        }
        if (qpc() >= deadline_) return false;
        DXGI_OUTDUPL_FRAME_INFO info{};
        ComPtr<IDXGIResource> acquired;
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
            const auto now = qpc();
            fresh = updates_.accept(info.LastPresentTime.QuadPart, info.ProtectedContentMaskedOut != FALSE,
                                    now, epoch, frequency_) && now < deadline_;
            if (fresh) converter_.copy(resource);
        }
        check(lease.release(), "release-display-frame", &device_);
        return fresh;
    }

public:
    ComPtr<ID3D11Texture2D> texture(UINT tick) { return converter_.convert(tick); }

    void before_submit() const {
        verify();
        const auto now = qpc();
        if (now >= deadline_ || now < updates_.last || now - updates_.last > frequency_ / 10) {
            throw Failure{"display-stale-before-submit", Exit::error};
        }
    }

    void stop() noexcept { duplication_.Reset(); }

    void report() const {
        std::printf("source=selected-display pointer_only=%u obsolete_updates=%u\n",
                    updates_.pointer_only, updates_.skipped);
    }

    // Only numeric metadata reaches this sink. No compressed copy, pipe,
    // serialized header, network endpoint or fixture destination exists here.
    std::string* payload() const { return nullptr; }
    void frame(UINT tick, std::uint64_t source, std::uint64_t encoded, DWORD bytes,
               const PollTimer&) {
        const live::Frame next{tick, source, encoded, bytes};
        if (!next.valid_after(previous_)) throw Failure{"display-frame-order", Exit::mismatch};
        previous_ = next;
        std::printf("source=selected-display tick=%u source_us=%llu encoded_us=%llu\n",
                    tick, source, encoded);
    }

private:
    void verify() const {
        owner_.verify();
        route_.verify();
    }

    ID3D11Device& device_;
    const OwnerWindow& owner_;
    const Route& route_;
    DesktopConverter converter_;
    ComPtr<IDXGIOutputDuplication> duplication_;
    Updates updates_;
    std::optional<live::Frame> previous_;
    std::uint64_t deadline_ = 0;
    std::uint64_t frequency_ = 0;
};

void trial(const Selection& selection) {
    require_local_console();
    if (!SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2)) {
        throw Failure{"display-dpi-awareness", Exit::unsupported};
    }
    ComPtr<IDXGIFactory1> factory;
    check(CreateDXGIFactory1(IID_PPV_ARGS(factory.GetAddressOf())), "display-factory");
    const Route route(*factory.Get(), selection);
    OwnerWindow owner;
    const auto verify = [&] {
        owner.verify();
        route.verify();
    };
    approved_run(verify, [&] { return owner.prompt(selection); }, [&] {
        std::puts("source=selected-display scope=local-only target_fps=60");
        run(route.selected(), true, balanced, [&](auto& transform, auto& events, Streams streams,
                                                 const VideoDevice& graphics, auto& inputs) {
            verify();
            DisplaySource source(graphics, owner, route);
            encode_paced(transform, events, streams, graphics, inputs, source);
            verify();
            source.report();
        });
        verify();
    });
}

} // namespace

int main(int argc, char** argv) {
    const auto selection = windows_video::display::parse(argc, argv);
    if (!selection) {
        std::fputs("usage: video-display --local-display-once <adapter> <output> "
                   "<0xDEVICE> <HIGH8:LOW8> <DISPLAYn>\n", stderr);
        return static_cast<int>(Exit::usage);
    }
    try {
        trial(*selection);
        std::puts("status=local-display-drained engine=unverified");
        return 0;
    } catch (const Failure& error) {
        std::fprintf(stderr, "category=%s stage=%s hr=0x%08x removed_reason=0x%08x\n",
                     category(error.code), error.stage, static_cast<unsigned>(error.result),
                     static_cast<unsigned>(error.removed_reason));
        return static_cast<int>(error.code);
    } catch (const std::exception& error) {
        std::fprintf(stderr, "category=error stage=local-display detail=%s\n", error.what());
        return static_cast<int>(Exit::error);
    }
}
