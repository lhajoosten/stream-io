// Test-only hardware isolation. No DXGI duplication, input media, files or sockets.
#define WIN32_LEAN_AND_MEAN
#define NOMINMAX
#include "encode/encoder.hpp"
#include "../scene.hpp"

namespace {
using namespace windows_video;
using namespace windows_video::encoder;
using Texture = ComPtr<ID3D11Texture2D>;
static_assert(pattern_width == 2560 && pattern_height == 1440 && pattern_rate == 120);

Texture create(const VideoDevice& gpu, bool staging, bool encoder_input) {
    D3D11_TEXTURE2D_DESC desc{};
    desc.Width = pattern_width;
    desc.Height = pattern_height;
    desc.MipLevels = desc.ArraySize = desc.SampleDesc.Count = 1;
    desc.Format = DXGI_FORMAT_NV12;
    desc.Usage = staging ? D3D11_USAGE_STAGING : D3D11_USAGE_DEFAULT;
    if (staging) desc.CPUAccessFlags = D3D11_CPU_ACCESS_READ;
    if (encoder_input) desc.BindFlags = D3D11_BIND_RENDER_TARGET | D3D11_BIND_VIDEO_ENCODER;
    Texture texture;
    check(gpu.device->CreateTexture2D(&desc, nullptr, texture.GetAddressOf()),
          "lab-texture", gpu.device.Get());
    return texture;
}

class Scenes {
public:
    explicit Scenes(const VideoDevice& gpu) {
        std::vector<BYTE> pixels(pattern_width * pattern_height * 3 / 2, 128);
        for (unsigned i = 0; i < images_.size(); ++i) {
            for (unsigned y = 0; y < pattern_height; ++y) {
                for (unsigned x = 0; x < pattern_width; ++x) {
                    pixels[y * pattern_width + x] = replay::luma(i, x, y);
                }
            }
            images_[i] = create(gpu, false, false);
            gpu.context->UpdateSubresource(images_[i].Get(), 0, nullptr, pixels.data(), pattern_width, 0);
        }
    }

    ID3D11Texture2D* at(unsigned tick) const { return images_[replay::scene(tick)].Get(); }

private:
    std::array<Texture, 8> images_;
};

// Same paced MFT negotiation, sample ordering, size and H.264 checks as a share.
// No media sink. A slow peer cannot influence this run.
class Source {
public:
    explicit Source(const VideoDevice& gpu) : gpu_(gpu), scenes_(gpu) {}
    const char* mode() const { return "synthetic-cuts"; }
    bool live_timing() const { return true; }
    std::optional<std::uint64_t> poll(const sustained::Progress& progress,
                                      std::uint64_t now, std::uint64_t) const {
        return live::due(progress, now);
    }
    std::uint64_t source_qpc() const { return qpc(); }
    Texture texture(UINT tick) {
        auto output = create(gpu_, false, true);
        gpu_.context->CopyResource(output.Get(), scenes_.at(tick));
        return output;
    }
    void before_submit() const {}
    void stop() const noexcept {}
    std::string* payload() { return nullptr; }
    void frame(UINT, std::uint64_t, std::uint64_t, DWORD, const PollTimer&) const {}

private:
    const VideoDevice& gpu_;
    Scenes scenes_;
};

void host(const SelectedAdapter& adapter, unsigned rate) {
    encoder::run(adapter, true, {"lab", rate * 1'000'000},
        [](auto& transform, auto& events, Streams streams, const VideoDevice& gpu, auto& inputs) {
            Source source(gpu);
            encode_paced(transform, events, streams, gpu, inputs, source);
        });
    std::printf("lab=host target_mbps=%u drained=yes\n", rate);
}

struct Sample {
    long long total_us;
    long long map_us;
    unsigned polls;
};

Sample readback(const VideoDevice& gpu, const Scenes& scenes, unsigned tick, DWORD sleep_ms) {
    const auto start = Clock::now();
    auto staging = create(gpu, true, false);
    gpu.context->CopySubresourceRegion(staging.Get(), 0, 0, 0, 0, scenes.at(tick), 0, nullptr);
    gpu.context->Flush();
    const auto begin_map = Clock::now();
    D3D11_MAPPED_SUBRESOURCE data{};
    unsigned polls = 0;
    for (;;) {
        const auto hr = gpu.context->Map(staging.Get(), 0, D3D11_MAP_READ,
                                         D3D11_MAP_FLAG_DO_NOT_WAIT, &data);
        if (hr != DXGI_ERROR_WAS_STILL_DRAWING) {
            check(hr, "lab-map", gpu.device.Get());
            break;
        }
        if (Clock::now() - start > std::chrono::seconds(1)) throw Failure{"lab-timeout", Exit::error};
        ++polls;
        Sleep(sleep_ms);
    }
    const auto end = Clock::now();
    const bool valid = data.pData && data.RowPitch >= pattern_width &&
        *static_cast<const BYTE*>(data.pData) == replay::luma(replay::scene(tick), 0, 0);
    gpu.context->Unmap(staging.Get(), 0);
    if (!valid) throw Failure{"lab-pixel", Exit::mismatch};
    using Us = std::chrono::microseconds;
    return {std::chrono::duration_cast<Us>(end - start).count(),
            std::chrono::duration_cast<Us>(end - begin_map).count(), polls};
}

void laptop(const SelectedAdapter& adapter) {
    const auto gpu = create_video_device(adapter);
    const Scenes scenes(gpu);
    for (unsigned i = 0; i < 16; ++i) readback(gpu, scenes, i, 1);
    // Alternate order so each policy sees the same sequence of identical textures.
    std::array<std::vector<long long>, 2> totals, maps;
    std::array<unsigned, 2> waited{};
    for (unsigned tick = 0; tick < 480; ++tick) {
        for (const DWORD delay : {tick % 2, 1 - tick % 2}) {
            const auto sample = readback(gpu, scenes, tick, delay);
            totals[delay].push_back(sample.total_us);
            maps[delay].push_back(sample.map_us);
            if (sample.polls) ++waited[delay];
        }
    }
    for (unsigned i : {0u, 1u}) {
        auto& times = totals[i];
        std::sort(times.begin(), times.end());
        std::sort(maps[i].begin(), maps[i].end());
        std::printf("lab=readback sleep_ms=%u samples=480 waited=%u median_us=%lld "
                    "p95_us=%lld map_median_us=%lld over_budget=%zu\n",
                    i, waited[i], times[240], times[455], maps[i][240],
                    static_cast<std::size_t>(std::count_if(times.begin(), times.end(),
                        [](long long us) { return us * 120 > 1'000'000; })));
    }
}
} // namespace

int main(int argc, char** argv) try {
    std::uint32_t index = 0;
    if (argc != 3 || !parse_adapter_index(argv[2], index)) return static_cast<int>(Exit::usage);
    const std::string_view mode = argv[1];
    if (mode != "host" && mode != "laptop") return static_cast<int>(Exit::usage);
    ComPtr<IDXGIFactory1> factory;
    check(CreateDXGIFactory1(IID_PPV_ARGS(factory.GetAddressOf())), "lab-factory");
    const auto adapter = select_adapter(*factory.Get(), index);
    DXGI_ADAPTER_DESC1 desc{};
    check(adapter.adapter->GetDesc1(&desc), "lab-adapter");
    const std::wstring_view name(desc.Description);
    if (name.find(mode == "host" ? L"RTX 4080" : L"B390") == name.npos)
        throw Failure{"lab-wrong-adapter", Exit::unsupported};
    if (mode == "laptop") {
        laptop(adapter);
    } else {
        for (unsigned rate : {60u, 120u}) host(adapter, rate);
    }
    return 0;
} catch (const Failure& error) {
    std::fprintf(stderr, "category=%s stage=%s hr=0x%08x\n", category(error.code), error.stage,
                 static_cast<unsigned>(error.result));
    return static_cast<int>(error.code);
} catch (const std::exception& error) {
    std::fprintf(stderr, "lab failed: %s\n", error.what());
    return 1;
}
