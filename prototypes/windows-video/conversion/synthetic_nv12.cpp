#define WIN32_LEAN_AND_MEAN
#define NOMINMAX
#include "synthetic_nv12.hpp"

#include <cstdio>

namespace windows_video {

using Microsoft::WRL::ComPtr;

namespace {

constexpr auto input_format = DXGI_FORMAT_B8G8R8X8_UNORM;
constexpr auto output_format = DXGI_FORMAT_NV12;
constexpr auto input_color = DXGI_COLOR_SPACE_RGB_FULL_G22_NONE_P709;
constexpr auto output_color = DXGI_COLOR_SPACE_YCBCR_STUDIO_G22_LEFT_P709;
constexpr auto output_bind = D3D11_BIND_RENDER_TARGET | D3D11_BIND_VIDEO_ENCODER;

D3D11_TEXTURE2D_DESC frame_texture(DXGI_FORMAT format) {
    D3D11_TEXTURE2D_DESC desc{};
    desc.Width = pattern_width;
    desc.Height = pattern_height;
    desc.MipLevels = 1;
    desc.ArraySize = 1;
    desc.Format = format;
    desc.SampleDesc.Count = 1;
    desc.Usage = D3D11_USAGE_DEFAULT;
    return desc;
}

void print_adapter(std::uint32_t index, const DXGI_ADAPTER_DESC1& desc) {
    std::printf("adapter=%u vendor=0x%04x device=0x%04x subsystem=0x%08x revision=0x%02x "
                "luid=%08x:%08x software=%u flags=0x%x\n",
                static_cast<unsigned>(index), desc.VendorId, desc.DeviceId, desc.SubSysId,
                desc.Revision, static_cast<unsigned>(desc.AdapterLuid.HighPart),
                static_cast<unsigned>(desc.AdapterLuid.LowPart),
                static_cast<unsigned>((desc.Flags & DXGI_ADAPTER_FLAG_SOFTWARE) != 0), desc.Flags);
}

void confirm_device_adapter(ID3D11Device& device, LUID selected) {
    ComPtr<IDXGIDevice> dxgi_device;
    check(device.QueryInterface(IID_PPV_ARGS(dxgi_device.GetAddressOf())), "dxgi-device", &device);
    ComPtr<IDXGIAdapter> actual;
    check(dxgi_device->GetAdapter(actual.GetAddressOf()), "device-adapter", &device);
    DXGI_ADAPTER_DESC desc{};
    check(actual->GetDesc(&desc), "device-adapter-desc", &device);
    if (desc.AdapterLuid.HighPart != selected.HighPart ||
        desc.AdapterLuid.LowPart != selected.LowPart) {
        throw Failure{"device-adapter-mismatch", Exit::error};
    }
}

void check_conversion(ID3D11VideoProcessorEnumerator1& enumerator, ID3D11Device& device) {
    UINT input_flags = 0;
    UINT output_flags = 0;
    check(enumerator.CheckVideoProcessorFormat(input_format, &input_flags), "query-input-format",
          &device);
    check(enumerator.CheckVideoProcessorFormat(output_format, &output_flags), "query-output-format",
          &device);
    std::printf("input=B8G8R8X8_UNORM input_color=RGB_FULL_G22_NONE_P709 input_flags=0x%x "
                "output=NV12 output_color=YCBCR_STUDIO_G22_LEFT_P709 output_flags=0x%x\n",
                input_flags, output_flags);
    if ((input_flags & D3D11_VIDEO_PROCESSOR_FORMAT_SUPPORT_INPUT) == 0) {
        throw Failure{"input-format-unsupported", Exit::unsupported};
    }
    if ((output_flags & D3D11_VIDEO_PROCESSOR_FORMAT_SUPPORT_OUTPUT) == 0) {
        throw Failure{"output-format-unsupported", Exit::unsupported};
    }
    BOOL pair_supported = FALSE;
    const auto result = enumerator.CheckVideoProcessorFormatConversion(
        input_format, input_color, output_format, output_color, &pair_supported);
    std::printf("pair_supported=%d pair_hr=0x%08x\n",
                pair_supported != FALSE, static_cast<unsigned>(result));
    check(result, "query-color-space-pair", &device);
    if (!pair_supported) {
        throw Failure{"color-space-pair-unsupported", Exit::unsupported};
    }
}

} // namespace

void check(HRESULT result, const char* stage, ID3D11Device* device) {
    if (SUCCEEDED(result)) {
        return;
    }
    const auto reason = device ? device->GetDeviceRemovedReason() : S_OK;
    const bool unsupported = result == E_NOINTERFACE || result == DXGI_ERROR_UNSUPPORTED ||
                             result == E_NOTIMPL;
    const auto code = unsupported && SUCCEEDED(reason) ? Exit::unsupported : Exit::error;
    throw Failure{stage, code, result, reason};
}

const char* category(Exit code) {
    switch (code) {
        case Exit::unsupported: return "unsupported";
        case Exit::mismatch: return "mismatch";
        default: return "error";
    }
}

void list_adapters(IDXGIFactory1& factory) {
    for (UINT index = 0;; ++index) {
        ComPtr<IDXGIAdapter1> adapter;
        const auto result = factory.EnumAdapters1(index, adapter.GetAddressOf());
        if (result == DXGI_ERROR_NOT_FOUND) {
            return;
        }
        check(result, "list-adapters");
        DXGI_ADAPTER_DESC1 desc{};
        check(adapter->GetDesc1(&desc), "adapter-desc");
        print_adapter(index, desc);
    }
}

SelectedAdapter select_adapter(IDXGIFactory1& factory, std::uint32_t index) {
    ComPtr<IDXGIAdapter1> adapter;
    const auto selection = factory.EnumAdapters1(index, adapter.GetAddressOf());
    if (selection == DXGI_ERROR_NOT_FOUND) {
        throw Failure{"adapter-unavailable", Exit::unsupported, selection};
    }
    check(selection, "select-adapter");
    DXGI_ADAPTER_DESC1 adapter_desc{};
    check(adapter->GetDesc1(&adapter_desc), "adapter-desc");
    print_adapter(index, adapter_desc);
    if ((adapter_desc.Flags & DXGI_ADAPTER_FLAG_SOFTWARE) != 0) {
        throw Failure{"software-adapter", Exit::unsupported};
    }

    return {adapter, adapter_desc.AdapterLuid};
}

VideoDevice create_video_device(const SelectedAdapter& selected) {
    ComPtr<ID3D11Device> device;
    ComPtr<ID3D11DeviceContext> context;
    constexpr D3D_FEATURE_LEVEL levels[] = {D3D_FEATURE_LEVEL_11_1, D3D_FEATURE_LEVEL_11_0};
    D3D_FEATURE_LEVEL actual_level{};
    check(D3D11CreateDevice(selected.adapter.Get(), D3D_DRIVER_TYPE_UNKNOWN, nullptr,
                            D3D11_CREATE_DEVICE_VIDEO_SUPPORT | D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                            levels, ARRAYSIZE(levels), D3D11_SDK_VERSION, device.GetAddressOf(),
                            &actual_level, context.GetAddressOf()), "create-device");
    confirm_device_adapter(*device.Get(), selected.luid);
    std::printf("device_adapter=matched feature_level=0x%x\n", static_cast<unsigned>(actual_level));

    return {device, context};
}

SyntheticNv12Converter::SyntheticNv12Converter(const VideoDevice& graphics) : graphics_(graphics) {
    const auto& device = graphics_.device;
    const auto& context = graphics_.context;
    check(device.As(&video_), "video-device", device.Get());
    check(context.As(&video_context_), "video-context1", device.Get());

    D3D11_VIDEO_PROCESSOR_CONTENT_DESC content{};
    content.InputFrameFormat = D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE;
    content.InputFrameRate = {pattern_rate, 1};
    content.InputWidth = pattern_width;
    content.InputHeight = pattern_height;
    content.OutputFrameRate = content.InputFrameRate;
    content.OutputWidth = content.InputWidth;
    content.OutputHeight = content.InputHeight;
    content.Usage = D3D11_VIDEO_USAGE_PLAYBACK_NORMAL;
    std::printf("width=%u height=%u frame_rate=%u/1 frame_format=progressive\n",
                content.InputWidth, content.InputHeight, pattern_rate);
    ComPtr<ID3D11VideoProcessorEnumerator1> enumerator1;
    check(video_->CreateVideoProcessorEnumerator(&content, enumerator_.GetAddressOf()),
          "video-processor-enumerator", device.Get());
    check(enumerator_.As(&enumerator1), "video-processor-enumerator1", device.Get());
    check_conversion(*enumerator1.Get(), *device.Get());

    D3D11_VIDEO_PROCESSOR_CAPS caps{};
    check(enumerator_->GetVideoProcessorCaps(&caps), "video-processor-caps", device.Get());
    std::printf("rate_conversion_caps=%u max_input_streams=%u max_stream_states=%u\n",
                caps.RateConversionCapsCount, caps.MaxInputStreams, caps.MaxStreamStates);
    if (!caps.RateConversionCapsCount || !caps.MaxInputStreams || !caps.MaxStreamStates) {
        throw Failure{"video-processor-mode-unsupported", Exit::unsupported};
    }
    check(video_->CreateVideoProcessor(enumerator_.Get(), 0, processor_.GetAddressOf()),
          "video-processor", device.Get());

    const auto desc = frame_texture(input_format);
    check(device->CreateTexture2D(&desc, nullptr, input_.GetAddressOf()), "create-rgb", device.Get());
    D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC input_view_desc{};
    input_view_desc.ViewDimension = D3D11_VPIV_DIMENSION_TEXTURE2D;
    check(video_->CreateVideoProcessorInputView(input_.Get(), enumerator_.Get(), &input_view_desc,
                                               input_view_.GetAddressOf()), "input-view", device.Get());

    const RECT frame_rect{0, 0, pattern_width, pattern_height};
    video_context_->VideoProcessorSetStreamFrameFormat(processor_.Get(), 0, content.InputFrameFormat);
    video_context_->VideoProcessorSetStreamAutoProcessingMode(processor_.Get(), 0, FALSE);
    video_context_->VideoProcessorSetStreamSourceRect(processor_.Get(), 0, TRUE, &frame_rect);
    video_context_->VideoProcessorSetStreamDestRect(processor_.Get(), 0, TRUE, &frame_rect);
    video_context_->VideoProcessorSetOutputTargetRect(processor_.Get(), TRUE, &frame_rect);
    video_context_->VideoProcessorSetStreamColorSpace1(processor_.Get(), 0, input_color);
    video_context_->VideoProcessorSetOutputColorSpace1(processor_.Get(), output_color);
}

ComPtr<ID3D11Texture2D> SyntheticNv12Converter::make_output() const {
    auto desc = frame_texture(output_format);
    desc.BindFlags = output_bind;
    ComPtr<ID3D11Texture2D> output;
    check(graphics_.device->CreateTexture2D(&desc, nullptr, output.GetAddressOf()), "create-nv12",
          graphics_.device.Get());
    std::printf("texture=owned_nv12 usage=default bind_flags=0x%x cpu_access=0\n",
                static_cast<unsigned>(output_bind));
    return output;
}

void SyntheticNv12Converter::blit(ID3D11Texture2D& output, std::uint32_t tick, UINT frame_number) {
    D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC output_view_desc{};
    output_view_desc.ViewDimension = D3D11_VPOV_DIMENSION_TEXTURE2D;
    ComPtr<ID3D11VideoProcessorOutputView> output_view;
    check(video_->CreateVideoProcessorOutputView(&output, enumerator_.Get(), &output_view_desc,
                                                output_view.GetAddressOf()), "output-view",
          graphics_.device.Get());
    frame_.draw(tick);
    graphics_.context->UpdateSubresource(input_.Get(), 0, nullptr, frame_.pixels(),
                                         pattern_width * sizeof(std::uint32_t), 0);
    D3D11_VIDEO_PROCESSOR_STREAM stream{};
    stream.Enable = TRUE;
    stream.pInputSurface = input_view_.Get();
    check(video_context_->VideoProcessorBlt(processor_.Get(), output_view.Get(), frame_number,
                                            1, &stream), "video-processor-blt", graphics_.device.Get());
    std::printf("blit=ok tick=%u\n", static_cast<unsigned>(tick));
}

} // namespace windows_video
