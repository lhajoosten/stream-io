#define WIN32_LEAN_AND_MEAN
#define NOMINMAX
#include "sparse_validation.hpp"
#include "fixture.hpp"
#include "pre_eos_fixture.hpp"
#include "presentation_bridge.hpp"
#include "continuous_playback.hpp"
#include "received_pipe.hpp"
#include "live_playback.hpp"

#include <d3d11_4.h>
#include <mfapi.h>
#include <mferror.h>
#include <mfidl.h>
#include <mftransform.h>
#include <wmcodecdsp.h>

#include <array>
#include <chrono>
#include <cstdio>
#include <cstring>
#include <exception>
#include <optional>

namespace {

using Microsoft::WRL::ComPtr;
using namespace windows_video;
namespace fixture = decode_fixture;
using Clock = std::chrono::steady_clock;

constexpr UINT coded_height = present_reference::coded_height;
constexpr UINT32 h264_main = 77;
constexpr auto decode_timeout = std::chrono::seconds(10);
// DXVA_NoEncrypt from dxva.h. Retained MinGW has its declaration without an import.
constexpr GUID no_encryption{
    0x1b81bed0, 0xa0c7, 0x11d3, {0xb9, 0x84, 0x00, 0xc0, 0x4f, 0x2e, 0x73, 0xc5}
};

struct ComApartment {
    ComApartment() { check(CoInitializeEx(nullptr, COINIT_MULTITHREADED), "com-mta"); }
    ComApartment(const ComApartment&) = delete;
    ComApartment& operator=(const ComApartment&) = delete;
    ~ComApartment() { CoUninitialize(); }
};

struct MediaFoundation {
    MediaFoundation() { check(MFStartup(MF_VERSION, MFSTARTUP_NOSOCKET), "mf-startup"); }
    MediaFoundation(const MediaFoundation&) = delete;
    MediaFoundation& operator=(const MediaFoundation&) = delete;
    ~MediaFoundation() { MFShutdown(); }
};

void require_decoder_config(ID3D11Device& device) {
    ComPtr<ID3D11VideoDevice> video;
    check(device.QueryInterface(IID_PPV_ARGS(video.GetAddressOf())), "video-device", &device);
    const auto& profile = D3D11_DECODER_PROFILE_H264_VLD_NOFGT;
    BOOL nv12 = FALSE;
    check(video->CheckVideoDecoderFormat(&profile, DXGI_FORMAT_NV12, &nv12),
          "check-h264-decoder-format", &device);
    if (!nv12) {
        throw Failure{"h264-decoder-nv12", Exit::unsupported};
    }
    const D3D11_VIDEO_DECODER_DESC desc{profile, pattern_width, coded_height, DXGI_FORMAT_NV12};
    UINT count = 0;
    check(video->GetVideoDecoderConfigCount(&desc, &count), "h264-decoder-config-count", &device);
    for (UINT i = 0; i < count; ++i) {
        D3D11_VIDEO_DECODER_CONFIG config{};
        check(video->GetVideoDecoderConfig(&desc, i, &config), "h264-decoder-config", &device);
        if (config.guidConfigBitstreamEncryption == no_encryption &&
            config.guidConfigMBcontrolEncryption == no_encryption &&
            config.guidConfigResidDiffEncryption == no_encryption &&
            (config.ConfigBitstreamRaw == 1 || config.ConfigBitstreamRaw == 2)) {
            std::printf("d3d11_capability=H264_VLD_NOFGT format=NV12 width=%d coded_height=%u "
                        "config_count=%u clear_config_index=%u bitstream_raw=%u\n",
                        pattern_width, coded_height, count, i, config.ConfigBitstreamRaw);
            return;
        }
    }
    throw Failure{"h264-clear-vld-config", Exit::unsupported};
}

struct Streams {
    DWORD input = 0;
    DWORD output = 0;
};

Streams decoder_streams(IMFTransform& transform) {
    DWORD inputs = 0;
    DWORD outputs = 0;
    check(transform.GetStreamCount(&inputs, &outputs), "mft-stream-count");
    if (inputs != 1 || outputs != 1) {
        throw Failure{"mft-stream-layout", Exit::unsupported};
    }
    Streams streams;
    const auto hr = transform.GetStreamIDs(1, &streams.input, 1, &streams.output);
    if (hr == E_NOTIMPL) {
        return {};
    }
    check(hr, "mft-stream-ids");
    return streams;
}

void set_input_type(IMFTransform& transform, DWORD input, ID3D11Device& device, UINT32 h264_level) {
    ComPtr<IMFMediaType> type;
    check(MFCreateMediaType(type.GetAddressOf()), "create-input-type");
    check(type->SetGUID(MF_MT_MAJOR_TYPE, MFMediaType_Video), "set-input-major");
    check(type->SetGUID(MF_MT_SUBTYPE, MFVideoFormat_H264), "set-input-subtype");
    check(type->SetUINT64(MF_MT_FRAME_SIZE, Pack2UINT32AsUINT64(pattern_width, pattern_height)),
          "set-input-size");
    check(type->SetUINT64(MF_MT_FRAME_RATE, Pack2UINT32AsUINT64(pattern_rate, 1)),
          "set-input-rate");
    check(type->SetUINT64(MF_MT_PIXEL_ASPECT_RATIO, Pack2UINT32AsUINT64(1, 1)), "set-input-par");
    check(type->SetUINT32(MF_MT_INTERLACE_MODE, MFVideoInterlace_MixedInterlaceOrProgressive),
          "set-input-interlace");
    check(type->SetUINT32(MF_MT_MPEG2_PROFILE, h264_main), "set-input-profile");
    check(type->SetUINT32(MF_MT_MPEG2_LEVEL, h264_level), "set-input-level");
    check(transform.SetInputType(input, type.Get(), 0), "negotiate-h264-input", &device);
    std::printf("input=H264 profile=%u level=%u size=%dx%d nominal_rate=%u/1\n",
                h264_main, h264_level, pattern_width, pattern_height, pattern_rate);
}

bool matching_aperture(IMFMediaType& type, UINT32 height) {
    bool found = false;
    for (const auto* key : {&MF_MT_GEOMETRIC_APERTURE, &MF_MT_MINIMUM_DISPLAY_APERTURE}) {
        MFVideoArea area{};
        UINT32 size = 0;
        const auto hr = type.GetBlob(*key, reinterpret_cast<UINT8*>(&area), sizeof(area), &size);
        if (hr == MF_E_ATTRIBUTENOTFOUND) {
            continue;
        }
        check(hr, "output-display-aperture");
        if (size != sizeof(area) || area.OffsetX.value != 0 || area.OffsetX.fract != 0 ||
            area.OffsetY.value != 0 || area.OffsetY.fract != 0 ||
            area.Area.cx != pattern_width || area.Area.cy != pattern_height) {
            return false;
        }
        found = true;
    }
    return height == pattern_height || found;
}

void set_output_type(IMFTransform& transform, DWORD stream, ID3D11Device& device) {
    constexpr DWORD max_types = 32;
    for (DWORD i = 0; i < max_types; ++i) {
        ComPtr<IMFMediaType> type;
        const auto hr = transform.GetOutputAvailableType(stream, i, type.GetAddressOf());
        if (hr == MF_E_NO_MORE_TYPES) {
            break;
        }
        check(hr, "mft-output-type", &device);
        GUID major{}, subtype{};
        check(type->GetGUID(MF_MT_MAJOR_TYPE, &major), "output-major");
        check(type->GetGUID(MF_MT_SUBTYPE, &subtype), "output-subtype");
        if (major != MFMediaType_Video || subtype != MFVideoFormat_NV12) {
            continue;
        }
        UINT64 size = 0;
        check(type->GetUINT64(MF_MT_FRAME_SIZE, &size), "output-size");
        const auto width = static_cast<UINT32>(size >> 32);
        const auto height = static_cast<UINT32>(size);
        std::printf("offered_output=NV12 index=%lu width=%u height=%u\n", i, width, height);
        if (!present_reference::surface_size(width, height) ||
            !matching_aperture(*type.Get(), height)) {
            continue;
        }
        check(transform.SetOutputType(stream, type.Get(), 0), "negotiate-nv12-output", &device);
        MFT_OUTPUT_STREAM_INFO info{};
        check(transform.GetOutputStreamInfo(stream, &info), "mft-output-stream-info", &device);
        std::printf("output=NV12 width=%u height=%u visible=%dx%d stream_flags=0x%lx\n",
                    width, height, pattern_width, pattern_height, info.dwFlags);
        if (!(info.dwFlags & (MFT_OUTPUT_STREAM_PROVIDES_SAMPLES |
                             MFT_OUTPUT_STREAM_CAN_PROVIDE_SAMPLES))) {
            throw Failure{"mft-must-provide-output-surface", Exit::unsupported};
        }
        return;
    }
    throw Failure{"matching-nv12-output-required", Exit::unsupported};
}

struct DecodeInput {
    const BYTE* bytes;
    const fixture::Sample* entries;
    std::size_t count;
    LONGLONG end_pts;
    bool require_pre_eos;
    bool reference_bridge;
    Clock::time_point deadline = Clock::time_point::max();
    bool continuous = false;
    fixture::ReceivedPipe* received = nullptr;
    bool player = false;

    std::size_t total() const { return continuous ? fixture::continuous_frames : count; }
    LONGLONG pts(std::size_t index) const {
        if (continuous) {
            return static_cast<LONGLONG>(fixture::synthetic_pts(index));
        }
        return index == count ? end_pts : entries[index].pts;
    }
};

ComPtr<IMFSample> make_sample(const BYTE* source, DWORD length, LONGLONG pts,
                              LONGLONG duration, bool clean) {
    ComPtr<IMFMediaBuffer> buffer;
    check(MFCreateMemoryBuffer(length, buffer.GetAddressOf()), "create-input-buffer");
    BYTE* bytes = nullptr;
    DWORD capacity = 0;
    check(buffer->Lock(&bytes, &capacity, nullptr), "lock-input-buffer");
    // All bounds are known after fixture or live AU validation. No throwing calls before Unlock.
    const bool copy = bytes && capacity >= length;
    if (copy) {
        std::memcpy(bytes, source, length);
    }
    check(buffer->Unlock(), "unlock-input-buffer");
    if (!copy) {
        throw Failure{"input-buffer-capacity", Exit::error};
    }
    check(buffer->SetCurrentLength(length), "input-buffer-length");
    ComPtr<IMFSample> sample;
    check(MFCreateSample(sample.GetAddressOf()), "create-input-sample");
    check(sample->AddBuffer(buffer.Get()), "add-input-buffer");
    check(sample->SetSampleTime(pts), "set-input-pts");
    check(sample->SetSampleDuration(duration), "set-input-duration");
    if (clean) {
        check(sample->SetUINT32(MFSampleExtension_CleanPoint, TRUE), "input-clean-point");
    }
    return sample;
}

ComPtr<IMFSample> input_sample(const DecodeInput& input, std::size_t index,
                               fixture::ContinuousPlayback* playback) {
    const auto& entry = input.entries[index % input.count];
    const auto* source = input.bytes + entry.offset;
    fixture::ReceivedUnit unit;
    if (input.received) {
        auto read = input.received->reader(playback);
        fixture::receive_unit(read, index, source, entry.length, unit);
        source = unit.data();
    }
    return make_sample(source, entry.length, input.pts(index),
                       input.pts(index + 1) - input.pts(index), index % input.count == 0);
}

class MappedRead {
public:
    template<class Playback>
    MappedRead(const VideoDevice& graphics, ID3D11Texture2D& staging, Clock::time_point deadline,
               Playback* playback)
        : context_(*graphics.context.Get()), staging_(staging) {
        for (;;) {
            if (Clock::now() >= deadline) {
                throw Failure{"staging-map-timeout", Exit::error, HRESULT_FROM_WIN32(WAIT_TIMEOUT)};
            }
            const auto hr = context_.Map(&staging_, 0, D3D11_MAP_READ, D3D11_MAP_FLAG_DO_NOT_WAIT,
                                         &data);
            if (hr != DXGI_ERROR_WAS_STILL_DRAWING) {
                check(hr, "map-staging-nv12", graphics.device.Get());
                return;
            }
            if (playback) {
                playback->pump();
            }
            Sleep(1);
        }
    }
    MappedRead(const MappedRead&) = delete;
    MappedRead& operator=(const MappedRead&) = delete;
    ~MappedRead() { context_.Unmap(&staging_, 0); }

    D3D11_MAPPED_SUBRESOURCE data{};

private:
    ID3D11DeviceContext& context_;
    ID3D11Texture2D& staging_;
};

void verify_pixels(const D3D11_MAPPED_SUBRESOURCE& map, UINT height, PatternFrame& pattern,
                   std::size_t index, bool live) {
    if (!map.pData || map.RowPitch < static_cast<UINT>(pattern_width)) {
        throw Failure{"invalid-nv12-map", Exit::error};
    }
    const auto* pixels = static_cast<const BYTE*>(map.pData);
    const auto pitch = static_cast<std::size_t>(map.RowPitch);
    int worst = fixture::bar_error(pixels, pitch, height, live);

    // Pinned pictures repeat their counter every second. Live synthetic pictures
    // must match all three variable digits of the absolute source tick.
    pattern.draw(static_cast<std::uint32_t>(live ? index : index % fixture::pre_eos_frame_count));
    unsigned mask = 0;
    fixture::visit_digits(live, [&](int x, int y, std::size_t bit) {
        const bool white = pattern.pixels()[y * pattern_width + x] == 0x00ffffff;
        const auto luma = pixels[pitch * y + x];
        worst = std::max(worst, fixture::code_error(luma, white ? 235 : 16));
        mask |= static_cast<unsigned>(luma >= 126) << bit;
    });
    std::printf("content frame_id=%zu bars=8 digit_mask=0x%02x max_code_error=%d tolerance=%d\n",
                index + 1, mask, worst, fixture::pixel_tolerance);
    if (worst > fixture::pixel_tolerance) {
        throw Failure{"decoded-content-mismatch", Exit::mismatch};
    }
}

struct Surface {
    ComPtr<ID3D11Texture2D> texture;
    UINT subresource;
    D3D11_TEXTURE2D_DESC desc;
};

Surface validated_surface(IMFSample& sample, const VideoDevice& graphics, std::size_t index) {
    DWORD count = 0;
    check(sample.GetBufferCount(&count), "output-buffer-count");
    if (count != 1) {
        throw Failure{"output-buffer-layout", Exit::unsupported};
    }
    UINT32 interlaced = FALSE;
    const auto interlace = sample.GetUINT32(MFSampleExtension_Interlaced, &interlaced);
    if (interlace != MF_E_ATTRIBUTENOTFOUND) {
        check(interlace, "output-interlace-flag");
    }
    if (interlaced) {
        throw Failure{"interlaced-output", Exit::mismatch};
    }
    ComPtr<IMFMediaBuffer> buffer;
    check(sample.GetBufferByIndex(0, buffer.GetAddressOf()), "output-buffer");
    ComPtr<IMFDXGIBuffer> dxgi;
    check(buffer.As(&dxgi), "output-not-dxgi");
    ComPtr<ID3D11Texture2D> texture;
    check(dxgi->GetResource(IID_PPV_ARGS(texture.GetAddressOf())), "output-not-d3d11-texture");
    UINT subresource = 0;
    check(dxgi->GetSubresourceIndex(&subresource), "output-subresource");
    D3D11_TEXTURE2D_DESC desc{};
    texture->GetDesc(&desc);
    std::printf("surface frame_id=%zu subresource=%u array_size=%u width=%u height=%u "
                "format=%u bind_flags=0x%x\n", index + 1, subresource, desc.ArraySize, desc.Width,
                desc.Height, static_cast<unsigned>(desc.Format), desc.BindFlags);
    if (desc.Format != DXGI_FORMAT_NV12 || !(desc.BindFlags & D3D11_BIND_DECODER) ||
        desc.Usage != D3D11_USAGE_DEFAULT || !present_reference::surface_size(desc.Width, desc.Height) ||
        desc.MipLevels != 1 || desc.SampleDesc.Count != 1 || subresource >= desc.ArraySize) {
        throw Failure{"output-decoder-surface-required", Exit::unsupported};
    }

    ComPtr<ID3D11Device> actual;
    texture->GetDevice(actual.GetAddressOf());
    if (!actual.Get()) {
        throw Failure{"output-device-missing", Exit::error};
    }
    ComPtr<IUnknown> expected_identity, actual_identity;
    check(graphics.device.As(&expected_identity), "selected-device-identity", graphics.device.Get());
    check(actual.As(&actual_identity), "output-device-identity", graphics.device.Get());
    if (expected_identity.Get() != actual_identity.Get()) {
        throw Failure{"output-device-mismatch", Exit::mismatch};
    }
    std::puts("output_device=matched");

    return {std::move(texture), subresource, desc};
}

template<class Playback>
void verify_surface(IMFSample& sample, const VideoDevice& graphics, PatternFrame* pattern,
                    std::size_t index, LONGLONG pts, Clock::time_point deadline,
                    fixture::PresentationBridge* bridge, Playback* playback,
                    std::vector<std::uint8_t>* live_pixels = nullptr, bool stale = false,
                    desktop_trace::Recorder* trace = nullptr) {
    const auto [texture, subresource, desc] = validated_surface(sample, graphics, index);
    const auto read_start = trace ? Clock::now() : Clock::time_point{};

    // Only copy the validated decoder array slice. Hold its sample through readback.
    D3D11_TEXTURE2D_DESC staging_desc{};
    staging_desc.Width = desc.Width;
    staging_desc.Height = desc.Height;
    staging_desc.MipLevels = 1;
    staging_desc.ArraySize = 1;
    staging_desc.Format = DXGI_FORMAT_NV12;
    staging_desc.SampleDesc.Count = 1;
    staging_desc.Usage = D3D11_USAGE_STAGING;
    staging_desc.CPUAccessFlags = D3D11_CPU_ACCESS_READ;
    ComPtr<ID3D11Texture2D> staging;
    check(graphics.device->CreateTexture2D(&staging_desc, nullptr, staging.GetAddressOf()),
          "create-staging-nv12", graphics.device.Get());
    graphics.context->CopySubresourceRegion(staging.Get(), 0, 0, 0, 0, texture.Get(),
                                             subresource, nullptr);
    graphics.context->Flush();
    const MappedRead mapping(graphics, *staging.Get(), deadline, playback);
    if (trace) {
        trace->interval(desktop_trace::Event::readback, static_cast<unsigned>(index),
                        read_start, Clock::now(), trace->pending());
    }
    const auto pitch = static_cast<std::size_t>(mapping.data.RowPitch);
    const auto span = (bridge || live_pixels) ? present_reference::nv12_span(pitch, desc.Height) : 0;
    if ((bridge || live_pixels) && (!span || !mapping.data.pData)) {
        throw Failure{"reference-map-layout", Exit::unsupported};
    }
    if (pattern) {
        verify_pixels(mapping.data, desc.Height, *pattern, index, live_pixels != nullptr);
    } else if (!live_pixels) {
        throw Failure{"missing-reference-pattern", Exit::error};
    }
    // D3D11's mapped NV12 layout supplies RowPitch * (Height + Height/2)
    // bytes; DepthPitch isn't used for row addressing on a 2D resource.
    // Never overwrite the HWND backing pixels with a superseded picture.
    if (live_pixels && !stale) {
        const auto start = trace ? Clock::now() : Clock::time_point{};
        if (!present_reference::convert_rows(static_cast<const BYTE*>(mapping.data.pData), span,
                                             pitch, desc.Height, *live_pixels)) {
            throw Failure{"live-conversion", Exit::mismatch};
        }
        if (trace) trace->interval(desktop_trace::Event::convert, static_cast<unsigned>(index),
                                   start, Clock::now());
    }
    if (bridge && (pts < 0 ||
                   !bridge->accept(index + 1, static_cast<std::uint64_t>(pts),
                                   static_cast<const BYTE*>(mapping.data.pData), span,
                                   pitch, desc.Height))) {
        throw Failure{"reference-frame-rejected", Exit::mismatch};
    }
}

// Hardware decoding supplies the same validated array slice in both modes.
// Keep the sample through the sparse read and ordered GPU copy, then release
// it before entering window creation, controls or DXGI presentation.
void verify_gpu_surface(IMFSample& sample, const VideoDevice& graphics, PatternFrame& pattern,
                        std::uint32_t tick, fixture::live::Playback& playback,
                        ComPtr<ID3D11Texture2D>& atlas) {
    namespace sparse = fixture::sparse;
    const auto surface = validated_surface(sample, graphics, tick);
    if (!atlas.Get()) {
        D3D11_TEXTURE2D_DESC desc{};
        desc.Width = sparse::width;
        desc.Height = sparse::height;
        desc.MipLevels = 1;
        desc.ArraySize = 1;
        desc.Format = DXGI_FORMAT_NV12;
        desc.SampleDesc.Count = 1;
        desc.Usage = D3D11_USAGE_STAGING;
        desc.CPUAccessFlags = D3D11_CPU_ACCESS_READ;
        const auto hr = graphics.device->CreateTexture2D(&desc, nullptr, atlas.GetAddressOf());
        if (FAILED(hr)) {
            throw fixture::GpuError{"create-sparse-nv12", hr, graphics.device->GetDeviceRemovedReason()};
        }
    }
    pattern.draw(tick);
    const auto probes = sparse::make_probes(pattern.pixels());
    for (UINT i = 0; i < sparse::points; ++i) {
        const UINT x = probes[i].x & ~1u;
        const UINT y = probes[i].y & ~1u;
        const D3D11_BOX block{x, y, 0, x + 2, y + 2, 1};
        graphics.context->CopySubresourceRegion(atlas.Get(), 0, i * 2, 0, 0,
            surface.texture.Get(), surface.subresource, &block);
    }
    graphics.context->Flush();
    {
        const MappedRead mapping(graphics, *atlas.Get(), playback.deadline, &playback);
        const auto worst = sparse::max_error(probes, static_cast<const BYTE*>(mapping.data.pData),
                                              mapping.data.RowPitch);
        if (worst == 256) {
            throw fixture::GpuError{"sparse-nv12-layout"};
        }
        std::printf("content frame_id=%u sparse_nv12_points=%u max_code_error=%d tolerance=%d\n",
                    tick + 1, sparse::points, worst, fixture::pixel_tolerance);
        if (worst > fixture::pixel_tolerance) {
            throw Failure{"decoded-content-mismatch", Exit::mismatch};
        }
    }
    if (!fixture::live::obsolete(tick, playback.stream.tick)) {
        playback.stage(*surface.texture.Get(), surface.subresource);
    }
}

class Streaming {
public:
    Streaming(IMFTransform& transform, ID3D11Device& device)
        : transform_(transform), device_(device) {}
    Streaming(const Streaming&) = delete;
    Streaming& operator=(const Streaming&) = delete;

    ~Streaming() {
        if (active_) {
            cleanup(MFT_MESSAGE_COMMAND_FLUSH, "flush");
            cleanup(MFT_MESSAGE_NOTIFY_END_STREAMING, "end-streaming");
        }
    }

    void start() {
        message(MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, 0, "begin-streaming");
        active_ = true;
        message(MFT_MESSAGE_NOTIFY_START_OF_STREAM, 0, "start-of-stream");
        std::puts("stream=started");
    }

    void start_drain(DWORD input) {
        message(MFT_MESSAGE_NOTIFY_END_OF_STREAM, input, "end-of-stream");
        message(MFT_MESSAGE_COMMAND_DRAIN, 0, "drain");
        std::puts("stream=draining");
    }

    void finish() {
        message(MFT_MESSAGE_NOTIFY_END_STREAMING, 0, "end-streaming");
        active_ = false;
        std::puts("stream=ended");
    }

private:
    void message(MFT_MESSAGE_TYPE command, ULONG_PTR value, const char* stage) {
        check(transform_.ProcessMessage(command, value), stage, &device_);
    }

    void cleanup(MFT_MESSAGE_TYPE command, const char* stage) {
        const auto hr = transform_.ProcessMessage(command, 0);
        std::fprintf(stderr, "cleanup stage=%s hr=0x%08x\n", stage, static_cast<unsigned>(hr));
    }

    IMFTransform& transform_;
    ID3D11Device& device_;
    bool active_ = false;
};

void reject_inband_events(IMFCollection& events, ID3D11Device& device) {
    DWORD count = 0;
    check(events.GetElementCount(&count), "output-event-count", &device);
    if (count == 0) {
        return;
    }

    // This synchronous fixture path accepts no in-band events. Inspect only the first
    // entry for a diagnostic before rejecting the entire collection.
    ComPtr<IUnknown> element;
    check(events.GetElement(0, element.GetAddressOf()), "output-event-element", &device);
    if (!element.Get()) {
        check(E_POINTER, "output-event-element", &device);
    }
    ComPtr<IMFMediaEvent> event;
    check(element.As(&event), "output-event-interface", &device);
    HRESULT event_status = S_OK;
    check(event->GetStatus(&event_status), "output-event-status", &device);
    check(FAILED(event_status) ? event_status : E_NOTIMPL, "unexpected-output-events", &device);
}

// Common synchronous MFT boundary. Accept at most one initial format
// change, preserve selected-device checks and release every returned object.
struct Outputs {
    IMFTransform& transform;
    Streams streams;
    const VideoDevice& graphics;
    bool changed = false;
    bool seen = false;

    ComPtr<IMFSample> next(Clock::time_point deadline) {
        for (;;) {
            if (Clock::now() >= deadline) {
                throw Failure{"decode-timeout", Exit::error, HRESULT_FROM_WIN32(WAIT_TIMEOUT)};
            }
            MFT_OUTPUT_DATA_BUFFER output{};
            output.dwStreamID = streams.output;
            DWORD status = 0;
            const auto hr = transform.ProcessOutput(0, 1, &output, &status);
            // ProcessOutput transfers any returned sample and event collection to this caller.
            ComPtr<IMFSample> sample;
            ComPtr<IMFCollection> events;
            sample.Attach(output.pSample);
            events.Attach(output.pEvents);
            if (hr != MF_E_TRANSFORM_NEED_MORE_INPUT && hr != MF_E_TRANSFORM_STREAM_CHANGE) {
                check(hr, "process-output", graphics.device.Get());
            }
            if (events.Get()) {
                reject_inband_events(*events.Get(), *graphics.device.Get());
            }
            if (hr == MF_E_TRANSFORM_NEED_MORE_INPUT) {
                if (sample.Get() || status != 0) {
                    throw Failure{"unexpected-need-more-input", Exit::error, hr};
                }
                return {};
            }
            if (hr == MF_E_TRANSFORM_STREAM_CHANGE) {
                std::printf("stream_change hr=0x%08x output_flags=0x%lx status=0x%lx\n",
                            static_cast<unsigned>(hr), output.dwStatus, status);
                if (changed || seen || sample.Get() ||
                    (status & ~static_cast<DWORD>(MFT_PROCESS_OUTPUT_STATUS_NEW_STREAMS)) ||
                    output.dwStatus != MFT_OUTPUT_DATA_BUFFER_FORMAT_CHANGE) {
                    throw Failure{"unexpected-stream-change", Exit::unsupported, hr};
                }
                changed = true;
                events.Reset();
                const auto current = decoder_streams(transform);
                if (current.input != streams.input || current.output != streams.output) {
                    throw Failure{"changed-stream-ids", Exit::unsupported, hr};
                }
                std::printf("stream_ids=retained input=%lu output=%lu\n", streams.input, streams.output);
                set_output_type(transform, streams.output, *graphics.device.Get());
                continue;
            }
            if (!sample.Get() || status != 0 ||
                (output.dwStatus & ~static_cast<DWORD>(MFT_OUTPUT_DATA_BUFFER_INCOMPLETE))) {
                throw Failure{"unexpected-output", Exit::error, hr};
            }
            seen = true;
            return sample;
        }
    }
};

struct Decoder {
    Decoder(IMFTransform& source, Streams ids, const VideoDevice& device, const DecodeInput& data)
        : outputs{source, ids, device}, graphics(device), input(data),
          progress(data.total(), data.continuous) {
        if (input.reference_bridge || input.continuous) {
            bridge.emplace(data.continuous);
        }
    }

    Outputs outputs;
    const VideoDevice& graphics;
    const DecodeInput& input;
    PatternFrame pattern{pattern_width, pattern_height};
    Clock::time_point deadline = std::min(Clock::now() + decode_timeout, input.deadline);
    fixture::ReplayProgress progress;
    std::optional<fixture::PresentationBridge> bridge;
    // Destroy the window before the bridge pixels or progress it borrows.
    std::optional<fixture::ContinuousPlayback> playback;

    void pull() {
        while (auto sample = outputs.next(deadline)) {
            const auto index = frame_index(*sample.Get());
            verify_surface(*sample.Get(), graphics, &pattern, index, input.pts(index),
                           deadline, bridge ? &*bridge : nullptr,
                           (input.received || input.player) ? &*playback : nullptr);
            progress.verified_one(index);
            if (input.require_pre_eos && !progress.draining() && progress.early() == 1) {
                std::printf("first_verified_pre_eos frame_id=%zu pts=%lld after_inputs=%zu\n",
                            index + 1, input.pts(index), progress.first_early_after_inputs());
            }
            if (playback) {
                sample.Reset();
                playback->present(bridge->frame());
            }
        }
    }

private:
    std::size_t frame_index(IMFSample& sample) const {
        LONGLONG pts = 0;
        check(sample.GetSampleTime(&pts), "output-pts");
        const auto first = input.continuous ? progress.verified() : 0;
        for (std::size_t i = first; i < progress.submitted(); ++i) {
            if (progress.eligible(i) && input.pts(i) == pts) {
                std::printf("output frame_id=%zu pts=%lld\n", i + 1, pts);
                return i;
            }
        }
        std::fprintf(stderr, "unexpected_pts=%lld\n", pts);
        throw Failure{"output-pts-mismatch", Exit::mismatch};
    }
};

void decode(IMFTransform& transform, Streams streams, const VideoDevice& graphics,
            const DecodeInput& input, std::vector<std::uint8_t>* final_frame) {
    // MFT references its submitted samples by contract. Keep each sample immutable.
    Streaming streaming(transform, *graphics.device.Get());
    Decoder decoder(transform, streams, graphics, input);
    auto& progress = decoder.progress;
    if (input.continuous) {
        fixture::ContinuousPlayback::describe();
    }
    streaming.start();
    if (input.continuous) {
        if (Clock::now() >= input.deadline) {
            throw Failure{"continuous-preparation-timeout", Exit::error, HRESULT_FROM_WIN32(WAIT_TIMEOUT)};
        }
        decoder.playback.emplace(progress, input.received ? input.received->deadline()
                                                          : Clock::time_point::max(),
                                 input.player);
        decoder.deadline = decoder.playback->deadline();
    }
    for (std::size_t i = 0; i < input.total(); ++i) {
        if (decoder.playback) {
            decoder.playback->pace(i);
        }
        const auto sample = input_sample(input, i, decoder.playback ? &*decoder.playback : nullptr);
        const auto& entry = input.entries[i % input.count];
        check(transform.ProcessInput(streams.input, sample.Get(), 0), "process-input",
              graphics.device.Get());
        progress.submitted_one();
        if (decoder.playback) {
            decoder.playback->submitted();
        }
        std::printf("submitted frame_id=%zu offset=%zu bytes=%lu pts=%lld\n",
                    i + 1, entry.offset, entry.length, input.pts(i));
        decoder.pull();
    }
    if (input.received) {
        // Never drain buffered pictures after a truncated or unclean close.
        auto read = input.received->reader(&*decoder.playback);
        fixture::received_end(read);
    }
    if (input.player) {
        decoder.playback->pump();
    }
    if (input.require_pre_eos) {
        std::printf("pre_eos_summary verified=%zu submitted=%zu eos_sent=0 drain_sent=0\n",
                    progress.early(), progress.submitted());
        std::puts("begin_eos_drain");
    }
    progress.begin_drain();
    streaming.start_drain(streams.input);
    decoder.pull();
    std::printf("stream=drained submitted=%zu output=%zu during_drain=%zu\n",
                progress.submitted(), progress.verified(), progress.verified() - progress.early());
    if (progress.result() == fixture::ReplayResult::incomplete) {
        throw Failure{"incomplete-drain", Exit::mismatch};
    }
    streaming.finish();
    if (input.require_pre_eos && progress.result() == fixture::ReplayResult::drain_only) {
        throw Failure{"no-verified-output-before-eos", Exit::mismatch};
    }
    if (decoder.bridge) {
        if (decoder.bridge->count() != input.total()) {
            throw Failure{"reference-frame-count", Exit::mismatch};
        }
        std::printf("reference_bgra_frames=%zu\n", decoder.bridge->count());
        if (final_frame) {
            *final_frame = std::move(*decoder.bridge).take_frame();
        }
    }
    if (decoder.playback) {
        decoder.playback->finish(input.received != nullptr);
    }
}

void decode_live(IMFTransform& transform, Streams streams, const VideoDevice& graphics,
                 fixture::live::Playback& playback) {
    auto& progress = playback.progress;
    auto& stream = playback.stream;
    Streaming streaming(transform, *graphics.device.Get());
    Outputs outputs{transform, streams, graphics};
    ComPtr<ID3D11Texture2D> atlas;
    std::optional<PatternFrame> pattern;
    if (!fixture::live::is_display(stream.source_kind)) {
        pattern.emplace(pattern_width, pattern_height);
    }
    const auto pull = [&] {
        while (auto output = outputs.next(playback.deadline)) {
            const auto decoded = fixture::live::qpc_us();
            const auto decoded_at = Clock::now();
            LONGLONG pts = 0;
            check(output->GetSampleTime(&pts), "live-output-pts");
            const auto tick = progress.expected(pts);
            playback.trace.output(false, tick, decoded_at);
            if (playback.gpu) {
                verify_gpu_surface(*output.Get(), graphics, *pattern, tick, playback, atlas);
            } else {
                verify_surface(*output.Get(), graphics, pattern ? &*pattern : nullptr, tick, pts,
                               playback.deadline, nullptr, &playback, &playback.pixels,
                               fixture::live::obsolete(tick, stream.tick),
                               playback.trace.enabled() ? &playback.trace : nullptr);
            }
            output.Reset();
            playback.present(tick, decoded, decoded_at);
        }
    };
    streaming.start();
    try {
        // First AU has already passed framing and SPS checks before device selection.
        do {
            playback.pump();
            const auto pts = static_cast<LONGLONG>(fixture::live::pts_100ns(stream.tick));
            const auto end = static_cast<LONGLONG>(fixture::live::pts_100ns(stream.tick + 1));
            const auto sample = make_sample(stream.bytes.data(), static_cast<DWORD>(stream.bytes.size()),
                                            pts, end - pts, stream.idr);
            progress.submit(stream.tick);
            check(transform.ProcessInput(streams.input, sample.Get(), 0), "live-process-input",
                  graphics.device.Get());
            if (playback.trace.enabled()) playback.trace.input(false, stream.tick, Clock::now());
            pull();
        } while (playback.next());
        playback.pump();
        streaming.start_drain(streams.input); // END1 count and EOF both checked
        pull();
        playback.finish();
    } catch (...) {
        playback.interrupt();
        throw;
    }
    streaming.finish();
}

void run(const SelectedAdapter& selected, const DecodeInput* input,
         std::vector<std::uint8_t>* final_frame = nullptr,
         fixture::live::Playback* live = nullptr) {
    const ComApartment apartment;
    const MediaFoundation foundation;
    if (input && input->deadline != Clock::time_point::max() &&
        !present_reference::preparation_open(Clock::now(), input->deadline)) {
        throw Failure{"preview-preparation-timeout", Exit::error, HRESULT_FROM_WIN32(WAIT_TIMEOUT)};
    }
    const auto graphics = create_video_device(selected);
    auto& device = *graphics.device.Get();
    require_decoder_config(device);

    ComPtr<ID3D11Multithread> threading;
    check(graphics.context.As(&threading), "d3d11-multithread", &device);
    threading->SetMultithreadProtected(TRUE);
    if (!threading->GetMultithreadProtected()) {
        throw Failure{"d3d11-multithread-protection", Exit::unsupported};
    }
    ComPtr<IMFDXGIDeviceManager> manager;
    UINT token = 0;
    check(MFCreateDXGIDeviceManager(&token, manager.GetAddressOf()), "create-dxgi-manager", &device);
    check(manager->ResetDevice(&device, token), "set-dxgi-device", &device);

    // Direct activation owns one transform. The device manager and MF outlive its release.
    ComPtr<IMFTransform> transform;
    check(CoCreateInstance(CLSID_CMSH264DecoderMFT, nullptr, CLSCTX_INPROC_SERVER,
                           IID_PPV_ARGS(transform.GetAddressOf())), "activate-inbox-h264-decoder");
    std::puts("mft=inbox_h264 clsid={62CE7E72-4C71-4D20-B15D-452831A87D9D}");
    ComPtr<IMFAttributes> attrs;
    check(transform->GetAttributes(attrs.GetAddressOf()), "mft-attributes");
    UINT32 d3d11_aware = FALSE;
    check(attrs->GetUINT32(MF_SA_D3D11_AWARE, &d3d11_aware), "mft-d3d11-aware");
    UINT32 async = FALSE;
    const auto async_hr = attrs->GetUINT32(MF_TRANSFORM_ASYNC, &async);
    if (async_hr != MF_E_ATTRIBUTENOTFOUND) {
        check(async_hr, "mft-async");
    }
    std::printf("mft_mode=%s d3d11_aware=%u\n", async ? "async" : "sync", d3d11_aware);
    if (!d3d11_aware || async) {
        throw Failure{"inbox-sync-d3d11-mft-required", Exit::unsupported};
    }
    if (live) {
        check(attrs->SetUINT32(MF_LOW_LATENCY, TRUE), "live-request-low-latency", &device);
    }
    attrs.Reset();
    check(transform->ProcessMessage(MFT_MESSAGE_SET_D3D_MANAGER,
                                    reinterpret_cast<ULONG_PTR>(static_cast<IUnknown*>(manager.Get()))),
          "bind-mft-dxgi-manager", &device);
    std::puts("d3d_manager=bound");
    const auto streams = decoder_streams(*transform.Get());
    const auto level = fixture::live::display_level(live && live->stream.override_bitrate());
    set_input_type(*transform.Get(), streams.input, device, level);
    set_output_type(*transform.Get(), streams.output, device);
    if (live) {
        decode_live(*transform.Get(), streams, graphics, *live);
    } else if (input) {
        decode(*transform.Get(), streams, graphics, *input, final_frame);
    }
}

} // namespace

int main(int argc, char** argv) {
    std::setvbuf(stdout, nullptr, _IONBF, 0);
    const bool list = argc == 2 && std::string_view(argv[1]) == "--list-adapters";
    std::uint32_t index = 0;
    const bool probe = argc == 3 && std::string_view(argv[1]) == "--probe" &&
                       parse_adapter_index(argv[2], index);
#ifndef STREAM_IO_DESKTOP_1440
    const bool decode_frames = argc == 3 && std::string_view(argv[1]) == "--adapter" &&
                               parse_adapter_index(argv[2], index);
#endif
    std::uint32_t duration = 0;
    const bool preview = argc == 4 && std::string_view(argv[1]) == "--show-reference-bgra60" &&
                         parse_adapter_index(argv[2], index) &&
                         present_reference::parse_duration(std::string_view(argv[3]), duration);
    const bool reference_bridge = argc == 3 && std::string_view(argv[1]) == "--reference-bgra60" &&
                                  parse_adapter_index(argv[2], index);
    const auto launch = fixture::live::parse_launch(argc, argv);
    const bool live_mode = launch && parse_adapter_index(argv[2], index);
    const bool gpu_mode = live_mode && launch->source == fixture::live::Source::synthetic_d3d11;
    // The window choice changes presentation only. Both received modes
    // require the authenticated receiver's pipe through the final EOF.
    const bool received_window = argc == 3 && std::string_view(argv[1]) == "--show-received-window60" &&
                                 parse_adapter_index(argv[2], index);
    const bool received = received_window ||
                          (argc == 3 && std::string_view(argv[1]) == "--show-received60" &&
                           parse_adapter_index(argv[2], index));
    const bool player = received_window ||
                        (argc == 3 && std::string_view(argv[1]) == "--show-window60" &&
                         parse_adapter_index(argv[2], index));
    const bool continuous = received || player ||
                            (argc == 3 && std::string_view(argv[1]) == "--show-continuous60" &&
                             parse_adapter_index(argv[2], index));
    const bool pre_eos = preview || reference_bridge || continuous ||
                         (argc == 3 && std::string_view(argv[1]) == "--pre-eos60" &&
                          parse_adapter_index(argv[2], index));
#ifdef STREAM_IO_DESKTOP_1440
    // The pinned experimental helper accepts the two approved desktop
    // pipes only. No adapter probes, file playback or synthetic modes.
    if (!live_mode) {
#ifdef STREAM_IO_DESKTOP_120
#define STREAM_IO_DECODE_NAME(height) "video-decode-" #height "-120.exe"
#define STREAM_IO_DECODE_TARGET(height) STREAM_IO_DECODE_NAME(height)
        std::fputs("usage: " STREAM_IO_DECODE_TARGET(STREAM_IO_DESKTOP_120)
                   " --live-display <index> | --live-display-session <index> "
                   "(approved 120 fps display byte pipe)\n", stderr);
#else
        std::fputs("usage: video-decode-1440.exe --live-display <index> | "
                   "--live-display-session <index> (approved 1440p display byte pipe)\n", stderr);
#endif
#else
    if (!list && !probe && !decode_frames && !pre_eos && !live_mode) {
        std::fputs("usage: video-decode --list-adapters | --probe <index> | "
                   "--adapter <index> < pinned-csv-then-h264 | "
                   "--pre-eos60 <index> < pinned-synthetic60-csv-then-h264 | "
                   "--reference-bgra60 <index> < pinned-synthetic60-csv-then-h264 | "
                   "--show-continuous60 <index> < pinned-synthetic60-regular-file | "
                   "--show-window60 <index> < pinned-synthetic60-regular-file | "
                   "--live-synthetic <index> (authenticated live-test byte pipe) | "
                   "--live-synthetic-d3d11 <index> (opt-in GPU live-test byte pipe) | "
#ifndef STREAM_IO_SYNTHETIC_KIT
                   "--live-display <index> (approved shared display byte pipe) | "
                   "--live-display-session <index> (approved session up to 65 minutes) | "
#endif
                   "--show-received60 <index> (setup-test byte pipe) | "
                   "--show-received-window60 <index> (setup-test byte pipe) | "
                   "--show-reference-bgra60 <index> <milliseconds> < pinned-synthetic60-regular-file\n",
                   stderr);
#endif
#ifndef STREAM_IO_SYNTHETIC_KIT
        std::fputs("Additional display modes: --live-display-1m|--live-display-5m|--live-display-15m|--live-display-60m <index>.\n"
                   "Display modes only: append --mbps 120 or --mbps 240 to override the default.\n", stderr);
#endif
        return static_cast<int>(Exit::usage);
    }
    try {
        std::optional<fixture::live::Playback> live;
        if (live_mode) {
            live.emplace(launch->source, launch->target_bitrate);
            if (!live->next()) {
                throw fixture::ReceivedMismatch{"live-empty"};
            }
            fixture::live::Playback::configure_dpi();
        }
        // The separate owner approval wait precedes the preparation budget.
        std::optional<fixture::ReceivedPipe> pipe;
        std::optional<fixture::PreEosInput> early_input;
        if (received) {
            pipe.emplace();
            early_input.emplace(pipe->reference());
        }
        const bool showing = preview || continuous;
        auto prepare_by = showing ? Clock::now() + present_reference::preview_preparation_budget
                                  : Clock::time_point::max();
        if (pipe) {
            prepare_by = std::min(prepare_by, pipe->deadline());
        }
        const auto ensure_preview_budget = [&] {
            if (showing && !present_reference::preparation_open(Clock::now(), prepare_by)) {
                throw Failure{"preview-preparation-timeout", Exit::error,
                              HRESULT_FROM_WIN32(WAIT_TIMEOUT)};
            }
        };
        if (pre_eos && !received) {
            // Complete length/hash/metadata checks before any DXGI or device work.
            early_input.emplace(fixture::read_pre_eos(showing));
        }
        ensure_preview_budget();
        if (continuous && !IsProcessDPIAware() && !SetProcessDPIAware()) {
            throw Failure{"continuous-dpi-awareness", Exit::unsupported};
        }
        std::vector<std::uint8_t> final_frame;
        {
            ComPtr<IDXGIFactory1> factory;
            check(CreateDXGIFactory1(IID_PPV_ARGS(factory.GetAddressOf())), "dxgi-factory");
            if (list) {
                list_adapters(*factory.Get());
                return 0;
            }
            const auto selected = select_adapter(*factory.Get(), index);
            if (!factory->IsCurrent()) {
                throw Failure{"adapter-topology-changed", Exit::unsupported};
            }
            ensure_preview_budget();
            if (live) {
                run(selected, nullptr, nullptr, &*live);
            } else if (probe) {
                run(selected, nullptr);
                std::puts("status=negotiated");
            } else if (early_input) {
                const DecodeInput data{reinterpret_cast<const BYTE*>(early_input->annex_b.data()),
                                       early_input->entries.data(), early_input->entries.size(),
                                       static_cast<LONGLONG>(fixture::pre_eos_end_pts), true,
                                       preview || reference_bridge, prepare_by, continuous,
                                       pipe ? &*pipe : nullptr, player};
                run(selected, &data, preview ? &final_frame : nullptr);
                if (received) {
                    if (Clock::now() >= pipe->deadline()) {
                        throw Failure{"received-timeout", Exit::error, HRESULT_FROM_WIN32(WAIT_TIMEOUT)};
                    }
                    std::printf("status=%s frames=%zu\n",
                                data.player ? "received_window_complete" : "received_complete",
                                data.total());
                } else if (player) {
                    std::printf("status=window_check_complete frames=%zu\n", data.total());
                } else if (continuous) {
                    std::printf("status=continuous_reference_complete frames=%zu\n", data.total());
                } else {
                    std::printf("status=decoded_pre_eos frames=%zu\n", data.count);
                }
            } else {
                const auto bytes = fixture::read();
                const DecodeInput data{bytes.data(), fixture::samples.data(), fixture::samples.size(),
                                       fixture::end_pts, false, false};
                run(selected, &data);
                std::printf("status=decoded frames=%zu\n", fixture::samples.size());
            }
        } // All native decode owners released before the optional final-frame preview.
        if (live) {
            live->pump();
            live->report_done();
        }
        if (preview) {
            ensure_preview_budget();
            if (!present_reference::show_owned_frame(final_frame, duration, prepare_by)) {
                throw Failure{"owned-preview-failed", Exit::error};
            }
            std::puts("preview=one-owned-verified-final-frame");
        }
        return 0;
    } catch (const fixture::ReceivedMismatch& error) {
        std::fprintf(stderr, "category=%s stage=%s\n", category(Exit::mismatch), error.stage);
        return static_cast<int>(Exit::mismatch);
    } catch (const fixture::GpuError& error) {
        std::fprintf(stderr, "category=%s stage=%s hr=0x%08x removed_reason=0x%08x\n",
                     error.device_lost() ? "d3d11-device-lost" : "d3d11-unavailable",
                     error.what(), static_cast<unsigned>(error.result),
                     static_cast<unsigned>(error.removed_reason));
        return error.device_lost() ? 7 : 6;
    } catch (const Failure& error) {
        std::fprintf(stderr, "category=%s stage=%s hr=0x%08x removed_reason=0x%08x\n",
                     category(error.code), error.stage, static_cast<unsigned>(error.result),
                     static_cast<unsigned>(error.removed_reason));
        if (live_mode && std::string_view(error.stage) == "player-cancelled") {
            return 5;
        }
        if (gpu_mode) {
            if (FAILED(error.removed_reason) || fixture::gpu_device_lost(error.result)) {
                return 7;
            }
            if (error.code == Exit::unsupported ||
                std::string_view(error.stage) == "map-staging-nv12" ||
                std::string_view(error.stage) == "create-device") {
                return 6;
            }
        }
        return static_cast<int>(error.code);
    } catch (const std::exception& error) {
        std::fprintf(stderr, "category=error stage=decode-probe detail=%s\n", error.what());
        return static_cast<int>(Exit::error);
    }
}
