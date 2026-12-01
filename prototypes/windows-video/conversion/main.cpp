#define WIN32_LEAN_AND_MEAN
#define NOMINMAX
#include "probe.hpp"
#include "synthetic_nv12.hpp"

#include <chrono>
#include <cstdio>
#include <exception>

namespace {

using Microsoft::WRL::ComPtr;
using namespace windows_video;

constexpr auto map_timeout = std::chrono::seconds(2);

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
    const auto graphics = create_video_device(select_adapter(factory, index));
    SyntheticNv12Converter converter(graphics);
    const auto output = converter.make_output();
    D3D11_TEXTURE2D_DESC desc{};
    output->GetDesc(&desc);
    desc.Usage = D3D11_USAGE_STAGING;
    desc.BindFlags = 0;
    desc.CPUAccessFlags = D3D11_CPU_ACCESS_READ;
    ComPtr<ID3D11Texture2D> staging;
    check(graphics.device->CreateTexture2D(&desc, nullptr, staging.GetAddressOf()),
          "create-staging-nv12", graphics.device.Get());

    for (std::size_t i = 0; i < conversion_ticks.size(); ++i) {
        converter.blit(*output.Get(), conversion_ticks[i], static_cast<UINT>(i));
        validate_output(*graphics.device.Get(), *graphics.context.Get(), *staging.Get(), *output.Get(), i);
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
