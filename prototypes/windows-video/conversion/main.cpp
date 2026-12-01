#define WIN32_LEAN_AND_MEAN
#define NOMINMAX
#include "probe.hpp"

#include <windows.h>
#include <d3d11_1.h>
#include <dxgi1_2.h>
#include <wrl/client.h>

#include <chrono>
#include <cstdio>
#include <exception>

namespace {

using Microsoft::WRL::ComPtr;
using namespace windows_video;

constexpr auto input_format = DXGI_FORMAT_B8G8R8X8_UNORM;
constexpr auto output_format = DXGI_FORMAT_NV12;
constexpr auto input_color = DXGI_COLOR_SPACE_RGB_FULL_G22_NONE_P709;
constexpr auto output_color = DXGI_COLOR_SPACE_YCBCR_STUDIO_G22_LEFT_P709;
constexpr auto output_bind = D3D11_BIND_RENDER_TARGET | D3D11_BIND_VIDEO_ENCODER;
constexpr auto map_timeout = std::chrono::seconds(2);

enum class Exit : int { error = 1, usage = 2, unsupported = 3, mismatch = 4 };

struct Failure {
    const char* stage;
    Exit code;
    HRESULT result = S_OK;
    HRESULT removed_reason = S_OK;
};

void check(HRESULT result, const char* stage, ID3D11Device* device = nullptr) {
    if (SUCCEEDED(result)) {
        return;
    }
    const auto reason = device ? device->GetDeviceRemovedReason() : S_OK;
    const bool unsupported = result == E_NOINTERFACE || result == DXGI_ERROR_UNSUPPORTED ||
                             result == E_NOTIMPL;
    const auto code = unsupported && SUCCEEDED(reason) ? Exit::unsupported : Exit::error;
    throw Failure{stage, code, result, reason};
}

void print_adapter(std::uint32_t index, const DXGI_ADAPTER_DESC1& desc) {
    std::printf("adapter=%u vendor=0x%04x device=0x%04x subsystem=0x%08x revision=0x%02x "
                "luid=%08x:%08x software=%u flags=0x%x\n",
                static_cast<unsigned>(index), desc.VendorId, desc.DeviceId, desc.SubSysId,
                desc.Revision, static_cast<unsigned>(desc.AdapterLuid.HighPart),
                static_cast<unsigned>(desc.AdapterLuid.LowPart),
                static_cast<unsigned>((desc.Flags & DXGI_ADAPTER_FLAG_SOFTWARE) != 0), desc.Flags);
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

struct ReadMapping {
    ID3D11DeviceContext& context;
    ID3D11Texture2D& texture;
    ReadMapping(ID3D11DeviceContext& context, ID3D11Texture2D& texture)
        : context(context), texture(texture) {}
    ReadMapping(const ReadMapping&) = delete;
    ReadMapping& operator=(const ReadMapping&) = delete;
    ~ReadMapping() { context.Unmap(&texture, 0); }
};

void validate_output(ID3D11Device& device, ID3D11DeviceContext& context, ID3D11Texture2D& staging,
                     ID3D11Texture2D& output, std::size_t frame_index) {
    context.CopyResource(&staging, &output);
    context.Flush();
    const auto deadline = std::chrono::steady_clock::now() + map_timeout;
    D3D11_MAPPED_SUBRESOURCE mapped{};
    for (;;) {
        const auto result = context.Map(&staging, 0, D3D11_MAP_READ, D3D11_MAP_FLAG_DO_NOT_WAIT,
                                        &mapped);
        if (result != DXGI_ERROR_WAS_STILL_DRAWING) {
            check(result, "map-nv12", &device);
            break;
        }
        check(device.GetDeviceRemovedReason(), "device-removed", &device);
        if (std::chrono::steady_clock::now() >= deadline) {
            throw Failure{"map-nv12-timeout", Exit::error, result};
        }
        Sleep(1);
    }
    const ReadMapping unmap(context, staging);
    if (!mapped.pData || mapped.RowPitch < pattern_width) {
        throw Failure{"map-nv12-layout", Exit::error};
    }
    const auto* pixels = static_cast<const std::uint8_t*>(mapped.pData);
    const auto tick = static_cast<unsigned>(conversion_ticks[frame_index]);
    std::printf("readback tick=%u row_pitch=%u\n", tick, mapped.RowPitch);
    bool valid = true;
    const auto verify = [&](const ConversionSample& point) {
        const auto actual = read_nv12(pixels, mapped.RowPitch, point.x, point.y);
        const auto expected = point.codes;
        std::printf("sample tick=%u x=%d y=%d expected=%d,%d,%d actual=%d,%d,%d\n",
                    tick, point.x, point.y, expected.y, expected.u, expected.v,
                    actual.y, actual.u, actual.v);
        valid &= matches(actual, expected);
    };
    for (const auto& point : bar_samples) {
        verify(point);
    }
    verify(motion_samples[frame_index]);
    check(device.GetDeviceRemovedReason(), "device-removed", &device);
    if (!valid) {
        throw Failure{"nv12-sample-mismatch", Exit::mismatch};
    }
}

void convert(IDXGIFactory1& factory, std::uint32_t index) {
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

    ComPtr<ID3D11Device> device;
    ComPtr<ID3D11DeviceContext> context;
    constexpr D3D_FEATURE_LEVEL levels[] = {D3D_FEATURE_LEVEL_11_1, D3D_FEATURE_LEVEL_11_0};
    D3D_FEATURE_LEVEL actual_level{};
    check(D3D11CreateDevice(adapter.Get(), D3D_DRIVER_TYPE_UNKNOWN, nullptr,
                            D3D11_CREATE_DEVICE_VIDEO_SUPPORT | D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                            levels, ARRAYSIZE(levels), D3D11_SDK_VERSION, device.GetAddressOf(),
                            &actual_level, context.GetAddressOf()), "create-device");
    confirm_device_adapter(*device.Get(), adapter_desc.AdapterLuid);
    std::printf("device_adapter=matched feature_level=0x%x\n", static_cast<unsigned>(actual_level));

    ComPtr<ID3D11VideoDevice> video;
    ComPtr<ID3D11VideoContext1> video_context;
    check(device.As(&video), "video-device", device.Get());
    check(context.As(&video_context), "video-context1", device.Get());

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
    ComPtr<ID3D11VideoProcessorEnumerator> enumerator;
    ComPtr<ID3D11VideoProcessorEnumerator1> enumerator1;
    check(video->CreateVideoProcessorEnumerator(&content, enumerator.GetAddressOf()),
          "video-processor-enumerator", device.Get());
    check(enumerator.As(&enumerator1), "video-processor-enumerator1", device.Get());
    check_conversion(*enumerator1.Get(), *device.Get());

    D3D11_VIDEO_PROCESSOR_CAPS caps{};
    check(enumerator->GetVideoProcessorCaps(&caps), "video-processor-caps", device.Get());
    std::printf("rate_conversion_caps=%u max_input_streams=%u max_stream_states=%u\n",
                caps.RateConversionCapsCount, caps.MaxInputStreams, caps.MaxStreamStates);
    if (!caps.RateConversionCapsCount || !caps.MaxInputStreams || !caps.MaxStreamStates) {
        throw Failure{"video-processor-mode-unsupported", Exit::unsupported};
    }
    ComPtr<ID3D11VideoProcessor> processor;
    check(video->CreateVideoProcessor(enumerator.Get(), 0, processor.GetAddressOf()),
          "video-processor", device.Get());

    D3D11_TEXTURE2D_DESC desc{};
    desc.Width = pattern_width;
    desc.Height = pattern_height;
    desc.MipLevels = 1;
    desc.ArraySize = 1;
    desc.Format = input_format;
    desc.SampleDesc.Count = 1;
    desc.Usage = D3D11_USAGE_DEFAULT;
    ComPtr<ID3D11Texture2D> input;
    check(device->CreateTexture2D(&desc, nullptr, input.GetAddressOf()), "create-rgb", device.Get());
    desc.Format = output_format;
    desc.BindFlags = output_bind;
    ComPtr<ID3D11Texture2D> output;
    check(device->CreateTexture2D(&desc, nullptr, output.GetAddressOf()), "create-nv12", device.Get());
    desc.Usage = D3D11_USAGE_STAGING;
    desc.BindFlags = 0;
    desc.CPUAccessFlags = D3D11_CPU_ACCESS_READ;
    ComPtr<ID3D11Texture2D> staging;
    check(device->CreateTexture2D(&desc, nullptr, staging.GetAddressOf()), "create-staging-nv12",
          device.Get());

    D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC input_view_desc{};
    input_view_desc.ViewDimension = D3D11_VPIV_DIMENSION_TEXTURE2D;
    ComPtr<ID3D11VideoProcessorInputView> input_view;
    check(video->CreateVideoProcessorInputView(input.Get(), enumerator.Get(), &input_view_desc,
                                              input_view.GetAddressOf()), "input-view", device.Get());
    D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC output_view_desc{};
    output_view_desc.ViewDimension = D3D11_VPOV_DIMENSION_TEXTURE2D;
    ComPtr<ID3D11VideoProcessorOutputView> output_view;
    check(video->CreateVideoProcessorOutputView(output.Get(), enumerator.Get(), &output_view_desc,
                                               output_view.GetAddressOf()), "output-view", device.Get());

    const RECT frame_rect{0, 0, pattern_width, pattern_height};
    video_context->VideoProcessorSetStreamFrameFormat(processor.Get(), 0, content.InputFrameFormat);
    video_context->VideoProcessorSetStreamAutoProcessingMode(processor.Get(), 0, FALSE);
    video_context->VideoProcessorSetStreamSourceRect(processor.Get(), 0, TRUE, &frame_rect);
    video_context->VideoProcessorSetStreamDestRect(processor.Get(), 0, TRUE, &frame_rect);
    video_context->VideoProcessorSetOutputTargetRect(processor.Get(), TRUE, &frame_rect);
    video_context->VideoProcessorSetStreamColorSpace1(processor.Get(), 0, input_color);
    video_context->VideoProcessorSetOutputColorSpace1(processor.Get(), output_color);

    const unsigned bind = output_bind;
    std::printf("texture=owned_nv12 usage=default bind_flags=0x%x cpu_access=0\n", bind);
    PatternFrame frame(pattern_width, pattern_height);
    D3D11_VIDEO_PROCESSOR_STREAM stream{};
    stream.Enable = TRUE;
    stream.pInputSurface = input_view.Get();
    for (std::size_t i = 0; i < conversion_ticks.size(); ++i) {
        frame.draw(conversion_ticks[i]);
        context->UpdateSubresource(input.Get(), 0, nullptr, frame.pixels(),
                                   pattern_width * sizeof(std::uint32_t), 0);
        const auto frame_number = static_cast<UINT>(i);
        check(video_context->VideoProcessorBlt(processor.Get(), output_view.Get(), frame_number,
                                               1, &stream), "video-processor-blt", device.Get());
        std::printf("blit=ok tick=%u\n", static_cast<unsigned>(conversion_ticks[i]));
        validate_output(*device.Get(), *context.Get(), *staging.Get(), *output.Get(), i);
    }
}

const char* category(Exit code) {
    switch (code) {
        case Exit::unsupported: return "unsupported";
        case Exit::mismatch: return "mismatch";
        default: return "error";
    }
}

} // namespace

int main(int argc, char** argv) {
    const bool list = argc == 2 && std::string_view(argv[1]) == "--list-adapters";
    std::uint32_t index = 0;
    const bool run = argc == 3 && std::string_view(argv[1]) == "--adapter" &&
                     parse_adapter_index(argv[2], index);
    if (!list && !run) {
        std::fputs("usage: video-conversion --list-adapters | --adapter <index>\n", stderr);
        return static_cast<int>(Exit::usage);
    }
    try {
        ComPtr<IDXGIFactory1> factory;
        check(CreateDXGIFactory1(IID_PPV_ARGS(factory.GetAddressOf())), "dxgi-factory");
        if (list) {
            list_adapters(*factory.Get());
        } else {
            convert(*factory.Get(), index);
            std::puts("status=validated frames=2");
        }
        return 0;
    } catch (const Failure& error) {
        std::fprintf(stderr, "category=%s stage=%s hr=0x%08x removed_reason=0x%08x\n",
                     category(error.code), error.stage, static_cast<unsigned>(error.result),
                     static_cast<unsigned>(error.removed_reason));
        return static_cast<int>(error.code);
    } catch (const std::exception& error) {
        std::fprintf(stderr, "category=error stage=synthetic-frame detail=%s\n", error.what());
        return static_cast<int>(Exit::error);
    }
}
