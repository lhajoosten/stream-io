#define WIN32_LEAN_AND_MEAN
#define NOMINMAX
#include <windows.h>
#ifdef STREAM_IO_ROUTING_ONLY
#include <dxgi.h>
#else
#include <d3d11.h>
#include <dxgi1_2.h>
#endif
#include <wrl/client.h>

#include "host_routing.hpp"

#include <charconv>
#include <cstdio>
#include <string_view>

namespace {

using Microsoft::WRL::ComPtr;

enum Exit : int { ok = 0, usage = 2, unavailable = 3, timed_out = 4, failure = 5 };

int error(Exit code, const char* stage) {
    std::fprintf(stderr, "error stage=%s\n", stage);
    return code;
}

int api_error(const char* stage, HRESULT result) {
    std::fprintf(stderr, "error stage=%s hr=0x%08lx\n", stage, static_cast<unsigned long>(result));
    return failure;
}

bool parse_index(std::string_view text, UINT& index) {
    const auto end = text.data() + text.size();
    const auto parsed = std::from_chars(text.data(), end, index);
    return parsed.ec == std::errc{} && parsed.ptr == end &&
           (text.size() == 1 || text.front() != '0');
}

#ifndef STREAM_IO_ROUTING_ONLY
constexpr ULONGLONG budget_ms = 1500;

// A successful AcquireNextFrame takes one lease even for pointer-only frames.
// The guard outlives the resource references and releases on every failure path.
class FrameLease {
public:
    explicit FrameLease(IDXGIOutputDuplication& source) : source_(source) {}
    FrameLease(const FrameLease&) = delete;
    FrameLease& operator=(const FrameLease&) = delete;

    ~FrameLease() {
        if (held_) {
            (void)source_.ReleaseFrame();
        }
    }

    void mark_acquired() { held_ = true; }

    HRESULT release() {
        held_ = false;
        return source_.ReleaseFrame();
    }

private:
    IDXGIOutputDuplication& source_;
    bool held_ = false;
};

host_routing::OutputIdentity read_identity(const DXGI_OUTPUT_DESC& desc) {
    const auto& rect = desc.DesktopCoordinates;
    return {reinterpret_cast<std::uintptr_t>(desc.Monitor),
            static_cast<std::int32_t>(rect.left), static_cast<std::int32_t>(rect.top),
            static_cast<std::int32_t>(rect.right), static_cast<std::int32_t>(rect.bottom)};
}

struct StrictOutput {
    IDXGIFactory1& factory;
    IDXGIOutput& output;
    std::string_view display;
    host_routing::OutputIdentity original;

    int verify(const DXGI_OUTPUT_DESC& desc) const {
        const std::wstring_view raw{desc.DeviceName, ARRAYSIZE(desc.DeviceName)};
        const auto end = raw.find(L'\0');
        const auto name = end == std::wstring_view::npos ? std::wstring_view{} : raw.substr(0, end);
        if (const auto* stage = host_routing::strict_output_rejection(
                desc.AttachedToDesktop != FALSE, factory.IsCurrent() != FALSE, name, display,
                read_identity(desc), original)) {
            return error(unavailable, stage);
        }
        return ok;
    }

    int verify() const {
        DXGI_OUTPUT_DESC current{};
        const auto result = output.GetDesc(&current);
        return FAILED(result) ? api_error("read-current-output-descriptor", result) : verify(current);
    }
};

int observe(IDXGIOutputDuplication& duplication, const StrictOutput* strict) {
    LARGE_INTEGER frequency{};
    if (!QueryPerformanceFrequency(&frequency) || frequency.QuadPart <= 0) {
        return error(failure, "qpc-frequency");
    }

    const auto deadline = GetTickCount64() + budget_ms;
    for (;;) {
        if (strict) {
            const auto checked = strict->verify();
            if (checked != ok) {
                return checked;
            }
        }
        const auto now = GetTickCount64();
        if (now >= deadline) {
            return error(timed_out, "no-desktop-image");
        }

        FrameLease lease(duplication);
        ComPtr<IDXGIResource> resource;
        DXGI_OUTDUPL_FRAME_INFO frame{};
        LARGE_INTEGER start{};
        LARGE_INTEGER end{};
        if (!QueryPerformanceCounter(&start)) {
            return error(failure, "qpc-start");
        }
        const HRESULT result = duplication.AcquireNextFrame(
            static_cast<UINT>(deadline - now), &frame, resource.GetAddressOf());
        const BOOL recorded_end = QueryPerformanceCounter(&end);
        if (SUCCEEDED(result)) {
            lease.mark_acquired();
        }
        if (!recorded_end) {
            return error(failure, "qpc-end");
        }
        if (result == DXGI_ERROR_WAIT_TIMEOUT) {
            return error(timed_out, "no-desktop-image");
        }
        if (FAILED(result)) {
            return api_error("acquire-frame", result);
        }

        // Mouse-only updates have no desktop presentation timestamp.
        const auto presented = frame.LastPresentTime.QuadPart;
        if (presented == 0) {
            resource.Reset();
            const auto released = lease.release();
            if (FAILED(released)) {
                return api_error("release-pointer-frame", released);
            }
            continue;
        }
        if (frame.ProtectedContentMaskedOut) {
            return error(failure, "protected-content-masked");
        }
        if (start.QuadPart < 0 || end.QuadPart < start.QuadPart ||
            presented < 0 || presented > end.QuadPart || !resource) {
            return error(failure, "invalid-frame-metadata");
        }

        D3D11_TEXTURE2D_DESC dimensions{};
        {
            ComPtr<ID3D11Texture2D> texture;
            const auto queried = resource.As(&texture);
            if (FAILED(queried)) {
                return api_error("query-texture-descriptor", queried);
            }
            texture->GetDesc(&dimensions);
        }
        if (dimensions.Width == 0 || dimensions.Height == 0) {
            return error(failure, "invalid-frame-dimensions");
        }
        resource.Reset();
        const auto released = lease.release();
        if (FAILED(released)) {
            return api_error("release-desktop-frame", released);
        }
        if (strict) {
            const auto checked = strict->verify();
            if (checked != ok) {
                return checked;
            }
        }
        std::printf("ok %swidth=%u height=%u qpc_frequency=%lld acquire_start_qpc=%lld "
                    "acquire_return_qpc=%lld source_update_qpc=%lld\n",
                    strict ? "scope=approved-output-metadata-only " : "",
                    dimensions.Width, dimensions.Height, frequency.QuadPart, start.QuadPart,
                    end.QuadPart, presented);
        return ok;
    }
}

#endif

int probe(UINT adapter_index, UINT output_index, const host_routing::Expected* expected,
          std::string_view expected_display) {
    ComPtr<IDXGIFactory1> factory;
    auto result = CreateDXGIFactory1(IID_PPV_ARGS(factory.GetAddressOf()));
    if (FAILED(result)) {
        return api_error("create-dxgi-factory", result);
    }
    ComPtr<IDXGIAdapter1> adapter;
    result = factory->EnumAdapters1(adapter_index, adapter.GetAddressOf());
    if (result == DXGI_ERROR_NOT_FOUND) {
        return error(unavailable, "adapter-unavailable");
    }
    if (FAILED(result)) {
        return api_error("enumerate-adapter", result);
    }
    DXGI_ADAPTER_DESC1 adapter_info{};
    result = adapter->GetDesc1(&adapter_info);
    if (FAILED(result)) {
        return api_error("read-adapter-descriptor", result);
    }
    const host_routing::Adapter route_adapter{
        adapter_info.VendorId, adapter_info.DeviceId,
        {static_cast<std::uint32_t>(adapter_info.AdapterLuid.HighPart),
         static_cast<std::uint32_t>(adapter_info.AdapterLuid.LowPart)},
        (adapter_info.Flags & DXGI_ADAPTER_FLAG_SOFTWARE) != 0,
    };
    if (expected) {
        if (const auto* stage = host_routing::adapter_rejection(route_adapter, *expected)) {
            return error(unavailable, stage);
        }
    } else if (route_adapter.software) {
        return error(unavailable, "software-adapter");
    }

    ComPtr<IDXGIOutput> output;
    result = adapter->EnumOutputs(output_index, output.GetAddressOf());
    if (result == DXGI_ERROR_NOT_FOUND) {
        return error(unavailable, "output-unavailable");
    }
    if (FAILED(result)) {
        return api_error("enumerate-output", result);
    }
    DXGI_OUTPUT_DESC output_info{};
    result = output->GetDesc(&output_info);
    if (FAILED(result)) {
        return api_error("read-output-descriptor", result);
    }
    if (expected && expected_display.empty()) {
        const auto& bounds = output_info.DesktopCoordinates;
        if (const auto* stage = host_routing::output_rejection(
                output_info.AttachedToDesktop != FALSE,
                bounds.right > bounds.left && bounds.bottom > bounds.top,
                factory->IsCurrent() != FALSE)) {
            return error(unavailable, stage);
        }
        std::printf("ok scope=routing-only adapter=%u output=%u vendor=0x%04X device=0x%04X "
                    "luid=%08X:%08X desktop=%ld,%ld,%ld,%ld\n",
                    adapter_index, output_index, route_adapter.vendor, route_adapter.device,
                    route_adapter.luid.high, route_adapter.luid.low,
                    bounds.left, bounds.top, bounds.right, bounds.bottom);
        return ok;
    }
#ifdef STREAM_IO_ROUTING_ONLY
    // The installer build has no D3D11 device or duplication path.
    return usage;
#else
    if (!output_info.AttachedToDesktop) {
        return error(unavailable, "output-detached");
    }

    const StrictOutput output_guard{
        *factory.Get(), *output.Get(), expected_display, read_identity(output_info),
    };
    const auto* strict = expected_display.empty() ? nullptr : &output_guard;
    if (strict) {
        const auto checked = strict->verify(output_info);
        if (checked != ok) {
            return checked;
        }
    }
    ComPtr<ID3D11Device> device;
    result = D3D11CreateDevice(adapter.Get(), D3D_DRIVER_TYPE_UNKNOWN, nullptr,
                               D3D11_CREATE_DEVICE_BGRA_SUPPORT, nullptr, 0,
                               D3D11_SDK_VERSION, device.GetAddressOf(), nullptr, nullptr);
    if (FAILED(result)) {
        return api_error("create-d3d11-device", result);
    }
    ComPtr<IDXGIOutput1> output1;
    result = output.As(&output1);
    if (FAILED(result)) {
        return api_error("query-output-duplication-interface", result);
    }
    if (strict) {
        const auto checked = strict->verify();
        if (checked != ok) {
            return checked;
        }
    }
    ComPtr<IDXGIOutputDuplication> duplication;
    result = output1->DuplicateOutput(device.Get(), duplication.GetAddressOf());
    if (FAILED(result)) {
        return api_error("duplicate-output", result);
    }
    return observe(*duplication.Get(), strict);
#endif
}

}  // namespace

int main(int argc, char** argv) {
    UINT adapter = 0;
    UINT output = 0;
    host_routing::Expected expected{};
#ifdef STREAM_IO_ROUTING_ONLY
    if (argc != 6 || std::string_view(argv[1]) != "--check-host-routing" ||
        !parse_index(argv[2], adapter) || !parse_index(argv[3], output) ||
        !host_routing::parse_expected(argv[4], argv[5], expected)) {
        std::fputs("usage: dxgi-routing --check-host-routing <adapter-index> <output-index> "
                   "<0xDEVICE> <LLLLLLLL:LLLLLLLL>\n", stderr);
        return usage;
    }
    return probe(adapter, output, &expected, "");
#else
    const bool capture = argc == 4 && std::string_view(argv[1]) == "--confirm-clean-output";
    const bool routing = argc == 6 && std::string_view(argv[1]) == "--check-host-routing";
    const bool strict = argc == 7 && std::string_view(argv[1]) == "--confirm-clean-nvidia-output";
    if ((!capture && !routing && !strict) ||
        !parse_index(argv[2], adapter) || !parse_index(argv[3], output) ||
        ((routing || strict) && !host_routing::parse_expected(argv[4], argv[5], expected)) ||
        (strict && !host_routing::valid_display(argv[6]))) {
        std::fprintf(stderr, "usage: dxgi-capture-probe --confirm-clean-output <adapter-index> <output-index>\n"
                             "       dxgi-capture-probe --check-host-routing <adapter-index> <output-index> "
                             "<0xDEVICE> <LLLLLLLL:LLLLLLLL>\n"
                             "       dxgi-capture-probe --confirm-clean-nvidia-output <adapter-index> <output-index> "
                             "<0xDEVICE> <LLLLLLLL:LLLLLLLL> <DISPLAYn>\n");
        return usage;
    }
    return probe(adapter, output, routing || strict ? &expected : nullptr,
                 strict ? argv[6] : "");
#endif
}
