#pragma once

#include "../pattern/pattern.hpp"

#include <d3d11_1.h>
#include <dxgi1_2.h>
#include <wrl/client.h>

namespace windows_video {

enum class Exit : int { error = 1, usage = 2, unsupported = 3, mismatch = 4 };

struct Failure {
    const char* stage;
    Exit code;
    HRESULT result = S_OK;
    HRESULT removed_reason = S_OK;
};

void check(HRESULT result, const char* stage, ID3D11Device* device = nullptr);
const char* category(Exit code);
void list_adapters(IDXGIFactory1& factory);

struct SelectedAdapter {
    Microsoft::WRL::ComPtr<IDXGIAdapter1> adapter;
    LUID luid;
};

SelectedAdapter select_adapter(IDXGIFactory1& factory, std::uint32_t index);

struct VideoDevice {
    Microsoft::WRL::ComPtr<ID3D11Device> device;
    Microsoft::WRL::ComPtr<ID3D11DeviceContext> context;
};

VideoDevice create_video_device(const SelectedAdapter& selected);

class SyntheticNv12Converter {
public:
    explicit SyntheticNv12Converter(const VideoDevice& graphics);
    Microsoft::WRL::ComPtr<ID3D11Texture2D> make_output() const;

    // Output must come from make_output(). The caller owns its lifetime and tells the converter
    // when it can write again. GPU commands use the same device and immediate context.
    void blit(ID3D11Texture2D& output, std::uint32_t tick, UINT frame_number);

private:
    VideoDevice graphics_;
    Microsoft::WRL::ComPtr<ID3D11VideoDevice> video_;
    Microsoft::WRL::ComPtr<ID3D11VideoContext1> video_context_;
    Microsoft::WRL::ComPtr<ID3D11VideoProcessorEnumerator> enumerator_;
    Microsoft::WRL::ComPtr<ID3D11VideoProcessor> processor_;
    Microsoft::WRL::ComPtr<ID3D11Texture2D> input_;
    Microsoft::WRL::ComPtr<ID3D11VideoProcessorInputView> input_view_;
    PatternFrame frame_{pattern_width, pattern_height};
};

} // namespace windows_video
