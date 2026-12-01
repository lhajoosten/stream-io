#define WIN32_LEAN_AND_MEAN
#define NOMINMAX
#include <windows.h>
#include <d3d11.h>
#include <dxgi.h>
#include <mfapi.h>
#include <objbase.h>
#include <wrl/client.h>

#include <cstdio>
#include <limits>
#include <string_view>

namespace {

using Microsoft::WRL::ComPtr;

enum ExitCode : int {
    ok = 0,
    invalid_usage = 2,
    adapter_unavailable = 3,
    output_unavailable = 4,
    dxgi_failure = 5,
    d3d_failure = 6,
    com_failure = 7,
    mf_startup_failure = 8,
    mf_shutdown_failure = 9,
};

int Error(ExitCode code, const char* stage) {
    std::fprintf(stderr, "error stage=%s\n", stage);
    return code;
}

int ApiError(ExitCode code, const char* stage, HRESULT hr) {
    std::fprintf(stderr, "error stage=%s hresult=0x%08X\n", stage, static_cast<unsigned>(hr));
    return code;
}

bool ParseIndex(std::string_view text, unsigned& result) {
    if (text.empty()) {
        return false;
    }
    unsigned value = 0;
    for (char character : text) {
        if (character < '0' || character > '9') {
            return false;
        }
        const auto digit = static_cast<unsigned>(character - '0');
        if (value > (std::numeric_limits<unsigned>::max() - digit) / 10) {
            return false;
        }
        value = value * 10 + digit;
    }
    result = value;
    return true;
}

bool IsHardware(const DXGI_ADAPTER_DESC1& desc) {
    // DXGI can expose the Microsoft Basic Render Driver without the software flag.
    return (desc.Flags & DXGI_ADAPTER_FLAG_SOFTWARE) == 0 &&
           !(desc.VendorId == 0x1414 && desc.DeviceId == 0x008C);
}

const wchar_t* LocalDisplayName(const DXGI_OUTPUT_DESC& desc) {
    constexpr std::wstring_view prefix = L"\\\\.\\DISPLAY";
    const std::wstring_view buffer{desc.DeviceName, ARRAYSIZE(desc.DeviceName)};
    const auto name = buffer.substr(0, buffer.find(L'\0'));
    if (name.size() < buffer.size() && name.starts_with(prefix) && name.size() > prefix.size() &&
        name.find_first_not_of(L"0123456789", prefix.size()) == std::wstring_view::npos) {
        return desc.DeviceName;
    }
    return L"unknown";
}

int ReadAdapter(IDXGIFactory1& factory, unsigned index, ComPtr<IDXGIAdapter1>& adapter,
                DXGI_ADAPTER_DESC1& desc) {
    HRESULT hr = factory.EnumAdapters1(index, adapter.ReleaseAndGetAddressOf());
    if (hr == DXGI_ERROR_NOT_FOUND) {
        return adapter_unavailable;
    }
    if (FAILED(hr)) {
        return ApiError(dxgi_failure, "EnumAdapters1", hr);
    }
    hr = adapter->GetDesc1(&desc);
    return FAILED(hr) ? ApiError(dxgi_failure, "GetAdapterDesc1", hr) : ok;
}

int ReadOutput(IDXGIAdapter1& adapter, unsigned index, DXGI_OUTPUT_DESC& desc) {
    ComPtr<IDXGIOutput> output;
    HRESULT hr = adapter.EnumOutputs(index, output.GetAddressOf());
    if (hr == DXGI_ERROR_NOT_FOUND) {
        return output_unavailable;
    }
    if (FAILED(hr)) {
        return ApiError(dxgi_failure, "EnumOutputs", hr);
    }
    hr = output->GetDesc(&desc);
    return FAILED(hr) ? ApiError(dxgi_failure, "GetOutputDesc", hr) : ok;
}

int ListOutputs(IDXGIAdapter1& adapter, unsigned adapter_index) {
    for (unsigned index = 0;; ++index) {
        DXGI_OUTPUT_DESC desc{};
        const int result = ReadOutput(adapter, index, desc);
        if (result == output_unavailable) {
            return ok;
        }
        if (result != ok) {
            return result;
        }
        if (desc.AttachedToDesktop) {
            const auto& rect = desc.DesktopCoordinates;
            std::printf("output adapter=%u index=%u display=%ls desktop=%ld,%ld,%ld,%ld\n",
                        adapter_index, index, LocalDisplayName(desc),
                        rect.left, rect.top, rect.right, rect.bottom);
        }
    }
}

int ListAdapters(IDXGIFactory1& factory) {
    bool found_hardware = false;
    for (unsigned index = 0;; ++index) {
        ComPtr<IDXGIAdapter1> adapter;
        DXGI_ADAPTER_DESC1 desc{};
        const int result = ReadAdapter(factory, index, adapter, desc);
        if (result == adapter_unavailable) {
            return found_hardware ? ok : Error(adapter_unavailable, "no-hardware-adapters");
        }
        if (result != ok) {
            return result;
        }
        if (IsHardware(desc)) {
            found_hardware = true;
            std::printf("adapter index=%u vendor=0x%04X device=0x%04X luid=%08X:%08X\n",
                        index, desc.VendorId, desc.DeviceId,
                        static_cast<unsigned>(desc.AdapterLuid.HighPart),
                        static_cast<unsigned>(desc.AdapterLuid.LowPart));
            const int outputs_result = ListOutputs(*adapter.Get(), index);
            if (outputs_result != ok) {
                return outputs_result;
            }
        }
    }
}

int SelectAdapter(IDXGIFactory1& factory, unsigned index, ComPtr<IDXGIAdapter1>& adapter,
                  DXGI_ADAPTER_DESC1& desc) {
    const int result = ReadAdapter(factory, index, adapter, desc);
    if (result == adapter_unavailable || (result == ok && !IsHardware(desc))) {
        return Error(adapter_unavailable, "adapter-unavailable");
    }
    return result;
}

int ProbeMediaFoundation() {
    const HRESULT com_hr = CoInitializeEx(nullptr, COINIT_MULTITHREADED);
    if (FAILED(com_hr)) {
        return ApiError(com_failure, "CoInitializeEx", com_hr);
    }
    const HRESULT startup_hr = MFStartup(MF_VERSION, MFSTARTUP_NOSOCKET);
    HRESULT shutdown_hr = S_OK;
    if (SUCCEEDED(startup_hr)) {
        shutdown_hr = MFShutdown();
    }
    CoUninitialize();
    if (FAILED(startup_hr)) {
        return ApiError(mf_startup_failure, "MFStartup", startup_hr);
    }
    if (FAILED(shutdown_hr)) {
        return ApiError(mf_shutdown_failure, "MFShutdown", shutdown_hr);
    }
    std::puts("com=ok mf_startup=ok mf_shutdown=ok");
    return ok;
}

int ProbeDevice(IDXGIFactory1& factory, unsigned adapter_index, unsigned output_adapter_index,
                unsigned output_index, bool probe_mf) {
    ComPtr<IDXGIAdapter1> adapter;
    DXGI_ADAPTER_DESC1 desc{};
    int result = SelectAdapter(factory, adapter_index, adapter, desc);
    if (result != ok) {
        return result;
    }

    ComPtr<IDXGIAdapter1> output_adapter = adapter;
    if (output_adapter_index != adapter_index) {
        DXGI_ADAPTER_DESC1 output_desc{};
        result = SelectAdapter(factory, output_adapter_index, output_adapter, output_desc);
        if (result != ok) {
            return result;
        }
    }
    DXGI_OUTPUT_DESC output_desc{};
    result = ReadOutput(*output_adapter.Get(), output_index, output_desc);
    if (result == output_unavailable || (result == ok && !output_desc.AttachedToDesktop)) {
        return Error(output_unavailable, "output-unavailable");
    }
    if (result != ok) {
        return result;
    }

    ComPtr<ID3D11Device> device;
    D3D_FEATURE_LEVEL feature_level{};
    HRESULT hr = D3D11CreateDevice(adapter.Get(), D3D_DRIVER_TYPE_UNKNOWN, nullptr,
                                   D3D11_CREATE_DEVICE_VIDEO_SUPPORT, nullptr, 0,
                                   D3D11_SDK_VERSION, device.GetAddressOf(), &feature_level, nullptr);
    if (FAILED(hr)) {
        return ApiError(d3d_failure, "D3D11CreateDevice", hr);
    }
    ComPtr<ID3D11VideoDevice> video_device;
    hr = device.As(&video_device);
    if (FAILED(hr)) {
        return ApiError(d3d_failure, "QueryInterfaceVideoDevice", hr);
    }
    std::printf("d3d11=ok video_interface=ok feature_level=0x%04X adapter=%u vendor=0x%04X "
                "device=0x%04X output_adapter=%u output=%u\n",
                static_cast<unsigned>(feature_level), adapter_index, desc.VendorId, desc.DeviceId,
                output_adapter_index, output_index);
    return probe_mf ? ProbeMediaFoundation() : ok;
}

int Usage() {
    std::fputs("usage: windows_preflight --probe --list\n"
               "       windows_preflight --probe --adapter N --output N [--output-adapter N] [--mf]\n",
               stderr);
    return invalid_usage;
}

} // namespace

int main(int argc, char* argv[]) {
    if (argc < 3 || std::string_view{argv[1]} != "--probe") {
        return Usage();
    }
    const bool list = argc == 3 && std::string_view{argv[2]} == "--list";
    unsigned adapter = 0;
    unsigned output = 0;
    unsigned output_adapter = 0;
    bool probe_mf = false;
    if (!list) {
        if (argc < 6 || std::string_view{argv[2]} != "--adapter" ||
            !ParseIndex(argv[3], adapter) || std::string_view{argv[4]} != "--output" ||
            !ParseIndex(argv[5], output)) {
            return Usage();
        }
        output_adapter = adapter;
        int next = 6;
        if (next < argc && std::string_view{argv[next]} == "--output-adapter") {
            if (argc - next < 2 || !ParseIndex(argv[next + 1], output_adapter)) {
                return Usage();
            }
            next += 2;
        }
        if (next < argc && std::string_view{argv[next]} == "--mf") {
            probe_mf = true;
            ++next;
        }
        if (next != argc) {
            return Usage();
        }
    }

    ComPtr<IDXGIFactory1> factory;
    const HRESULT hr = CreateDXGIFactory1(IID_PPV_ARGS(factory.GetAddressOf()));
    if (FAILED(hr)) {
        return ApiError(dxgi_failure, "CreateDXGIFactory1", hr);
    }
    return list ? ListAdapters(*factory.Get())
                : ProbeDevice(*factory.Get(), adapter, output_adapter, output, probe_mf);
}
