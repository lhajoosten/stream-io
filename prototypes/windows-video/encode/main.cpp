#define WIN32_LEAN_AND_MEAN
#define NOMINMAX
#include "annex_b.hpp"
#include "encode_policy.hpp"
#include "live_pipe.hpp"
#include "../conversion/synthetic_nv12.hpp"

#include <d3d11_4.h>
#include <mfapi.h>
#include <mferror.h>
#include <mfidl.h>
#include <mftransform.h>

#include <array>
#include <chrono>
#include <cstdio>
#include <cstring>
#include <exception>
#include <optional>
#include <string>
#include <vector>

namespace {

using Microsoft::WRL::ComPtr;
using namespace windows_video;
using Clock = std::chrono::steady_clock;

constexpr UINT frame_count = 6;
constexpr UINT32 h264_main_profile = 77;
constexpr DWORD max_stream_bytes = 8 * 1024 * 1024;
constexpr auto event_timeout = std::chrono::seconds(10);

// MFTEnum2 and this GUID are missing from the retained MinGW headers. Match the Windows
// SDK ABI and look up only the export in the already imported system Media Foundation DLL.
using EnumAdapterMfts = HRESULT (WINAPI *)(GUID, UINT32, const MFT_REGISTER_TYPE_INFO*,
                                          const MFT_REGISTER_TYPE_INFO*, IMFAttributes*,
                                          IMFActivate***, UINT32*);
constexpr GUID adapter_luid_attribute{
    0x1d39518c, 0xe220, 0x4da8, {0xa0, 0x7f, 0xba, 0x17, 0x25, 0x52, 0xd6, 0xb1}
};

class ComApartment {
public:
    ComApartment() { check(CoInitializeEx(nullptr, COINIT_MULTITHREADED), "com-mta"); }
    ComApartment(const ComApartment&) = delete;
    ComApartment& operator=(const ComApartment&) = delete;
    ~ComApartment() { CoUninitialize(); }
};

class MediaFoundation {
public:
    MediaFoundation() { check(MFStartup(MF_VERSION, MFSTARTUP_NOSOCKET), "mf-startup"); }
    MediaFoundation(const MediaFoundation&) = delete;
    MediaFoundation& operator=(const MediaFoundation&) = delete;
    ~MediaFoundation() { MFShutdown(); }
};

class Activations {
public:
    explicit Activations(const LUID& luid) {
        const auto module = GetModuleHandleW(L"mfplat.dll");
        const auto symbol = module ? GetProcAddress(module, "MFTEnum2") : nullptr;
        if (!symbol) {
            throw Failure{"mft-enum2-export", Exit::unsupported,
                          HRESULT_FROM_WIN32(GetLastError())};
        }
        EnumAdapterMfts enumerate{};
        static_assert(sizeof(enumerate) == sizeof(symbol));
        std::memcpy(&enumerate, &symbol, sizeof(enumerate));
        ComPtr<IMFAttributes> attributes;
        check(MFCreateAttributes(attributes.GetAddressOf(), 1), "mf-enum-attributes");
        static_assert(sizeof(luid) == 8);
        check(attributes->SetBlob(adapter_luid_attribute, reinterpret_cast<const UINT8*>(&luid),
                                  sizeof(luid)), "mf-enum-luid");
        const MFT_REGISTER_TYPE_INFO input{MFMediaType_Video, MFVideoFormat_NV12};
        const MFT_REGISTER_TYPE_INFO output{MFMediaType_Video, MFVideoFormat_H264};
        const auto result = enumerate(MFT_CATEGORY_VIDEO_ENCODER, MFT_ENUM_FLAG_HARDWARE,
                                      &input, &output, attributes.Get(), &entries_, &count_);
        if (FAILED(result)) {
            reset();
            check(result, "mft-enum2");
        }
    }
    Activations(const Activations&) = delete;
    Activations& operator=(const Activations&) = delete;
    ~Activations() { reset(); }

    IMFActivate& first() const {
        std::printf("enumeration=hardware category=video_encoder scope=adapter_luid "
                    "input=NV12 output=H264 count=%u\n", count_);
        if (!count_) {
            throw Failure{"no-hardware-nv12-h264-mft", Exit::unsupported};
        }
        for (UINT32 i = 0; i < count_; ++i) {
            GUID clsid{};
            check(entries_[i]->GetGUID(MFT_TRANSFORM_CLSID_Attribute, &clsid), "mft-clsid");
            wchar_t guid[39]{};
            if (!StringFromGUID2(clsid, guid, ARRAYSIZE(guid))) {
                throw Failure{"mft-format-clsid", Exit::error};
            }
            wchar_t name[256]{};
            const auto named = entries_[i]->GetString(MFT_FRIENDLY_NAME_Attribute, name,
                                                      ARRAYSIZE(name), nullptr);
            char utf8_name[4 * ARRAYSIZE(name)]{};
            const auto converted = SUCCEEDED(named) &&
                                   WideCharToMultiByte(CP_UTF8, 0, name, -1, utf8_name,
                                                       ARRAYSIZE(utf8_name), nullptr, nullptr) > 0;
            std::printf("candidate=%u clsid=%ls name=%s\n", i, guid,
                        converted ? utf8_name : "(unavailable)");
        }
        std::puts("selected_candidate=0");
        return *entries_[0];
    }

private:
    void reset() {
        if (entries_) {
            for (UINT32 i = 0; i < count_; ++i) {
                if (entries_[i]) {
                    entries_[i]->Release();
                }
            }
            CoTaskMemFree(entries_);
        }
    }

    IMFActivate** entries_ = nullptr;
    UINT32 count_ = 0;
};

struct OpenTransform {
    IMFActivate& activation;
    ComPtr<IMFTransform> transform;

    explicit OpenTransform(IMFActivate& activate) : activation(activate) {
        check(activation.ActivateObject(IID_PPV_ARGS(transform.GetAddressOf())), "activate-mft");
    }
    OpenTransform(const OpenTransform&) = delete;
    OpenTransform& operator=(const OpenTransform&) = delete;
    ~OpenTransform() {
        if (transform.Get()) {
            const auto result = activation.ShutdownObject();
            if (FAILED(result)) {
                std::fprintf(stderr, "cleanup stage=shutdown-mft hr=0x%08x\n",
                             static_cast<unsigned>(result));
            }
        }
    }
    void close() {
        const auto result = activation.ShutdownObject();
        transform.Reset();
        check(result, "shutdown-mft");
        std::puts("shutdown_mft=ok");
    }
};

struct Streams {
    DWORD input = 0;
    DWORD output = 0;
};

Streams get_streams(IMFTransform& transform) {
    DWORD input_count = 0;
    DWORD output_count = 0;
    check(transform.GetStreamCount(&input_count, &output_count), "mft-stream-count");
    if (input_count != 1 || output_count != 1) {
        throw Failure{"mft-stream-topology", Exit::unsupported};
    }
    Streams streams;
    const auto result = transform.GetStreamIDs(1, &streams.input, 1, &streams.output);
    if (result == E_NOTIMPL) {
        return {};
    }
    check(result, "mft-stream-ids");
    return streams;
}

ComPtr<IMFMediaType> video_type(const GUID& subtype) {
    ComPtr<IMFMediaType> type;
    check(MFCreateMediaType(type.GetAddressOf()), "create-media-type");
    check(type->SetGUID(MF_MT_MAJOR_TYPE, MFMediaType_Video), "media-major-type");
    check(type->SetGUID(MF_MT_SUBTYPE, subtype), "media-subtype");
    check(MFSetAttributeSize(type.Get(), MF_MT_FRAME_SIZE, pattern_width, pattern_height),
          "media-size");
    check(MFSetAttributeRatio(type.Get(), MF_MT_FRAME_RATE, pattern_rate, 1), "media-rate");
    check(MFSetAttributeRatio(type.Get(), MF_MT_PIXEL_ASPECT_RATIO, 1, 1), "media-aspect");
    check(type->SetUINT32(MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive), "media-interlace");
    return type;
}

void negotiate(IMFTransform& transform, Streams streams, ID3D11Device& device,
               const EncodeOptions& options) {
    auto output = video_type(MFVideoFormat_H264);
    const auto average_bitrate = options.preset.bitrate_bps;
    check(output->SetUINT32(MF_MT_AVG_BITRATE, average_bitrate), "h264-bitrate");
    check(output->SetUINT32(MF_MT_MPEG2_PROFILE, h264_main_profile), "h264-profile");
    if (options.mode == EncodeMode::paced || options.mode == EncodeMode::live) {
        check(output->SetUINT32(MF_MT_MAX_KEYFRAME_SPACING, sustained::max_idr_interval),
              "h264-keyframe-spacing");
    }
    check(transform.SetOutputType(streams.output, output.Get(), 0), "set-h264-output", &device);

    auto input = video_type(MFVideoFormat_NV12);
    check(input->SetUINT32(MF_MT_YUV_MATRIX, MFVideoTransferMatrix_BT709), "nv12-matrix");
    check(input->SetUINT32(MF_MT_VIDEO_NOMINAL_RANGE, MFNominalRange_16_235), "nv12-range");
    check(input->SetUINT32(MF_MT_VIDEO_PRIMARIES, MFVideoPrimaries_BT709), "nv12-primaries");
    check(input->SetUINT32(MF_MT_TRANSFER_FUNCTION, MFVideoTransFunc_709), "nv12-transfer");
    check(transform.SetInputType(streams.input, input.Get(), 0), "set-nv12-input", &device);
    std::printf("negotiated=ok in_stream=%lu out_stream=%lu width=%d height=%d rate=%u/1 "
                "h264_requested_profile=%u requested_bitrate=%u\n", streams.input, streams.output,
                pattern_width, pattern_height, pattern_rate, h264_main_profile, average_bitrate);
}

bool matches_h264_type(IMFMediaType& media_type) {
    GUID major{};
    GUID subtype{};
    UINT32 width = 0;
    UINT32 height = 0;
    UINT32 rate = 0;
    UINT32 divisor = 0;
    UINT32 interlace = 0;
    UINT32 profile = 0;
    return SUCCEEDED(media_type.GetGUID(MF_MT_MAJOR_TYPE, &major)) &&
           SUCCEEDED(media_type.GetGUID(MF_MT_SUBTYPE, &subtype)) &&
           IsEqualGUID(major, MFMediaType_Video) && IsEqualGUID(subtype, MFVideoFormat_H264) &&
           SUCCEEDED(MFGetAttributeSize(&media_type, MF_MT_FRAME_SIZE, &width, &height)) &&
           width == pattern_width && height == pattern_height &&
           SUCCEEDED(MFGetAttributeRatio(&media_type, MF_MT_FRAME_RATE, &rate, &divisor)) &&
           rate == pattern_rate && divisor == 1 &&
           SUCCEEDED(media_type.GetUINT32(MF_MT_INTERLACE_MODE, &interlace)) &&
           interlace == MFVideoInterlace_Progressive &&
           SUCCEEDED(media_type.GetUINT32(MF_MT_MPEG2_PROFILE, &profile)) &&
           profile == h264_main_profile;
}

void renegotiate_h264(IMFTransform& transform, ID3D11Device& device, DWORD stream) {
    for (DWORD i = 0; i < 32; ++i) {
        ComPtr<IMFMediaType> type;
        const auto result = transform.GetOutputAvailableType(stream, i, type.GetAddressOf());
        if (result == MF_E_NO_MORE_TYPES) {
            break;
        }
        check(result, "get-updated-h264-type", &device);
        if (matches_h264_type(*type.Get())) {
            check(transform.SetOutputType(stream, type.Get(), 0), "set-updated-h264-type", &device);
            UINT32 header_size = 0;
            type->GetBlobSize(MF_MT_MPEG_SEQUENCE_HEADER, &header_size);
            std::printf("output_format_change=accepted width=%d height=%d rate=%u/1 "
                        "sequence_header_bytes=%u\n",
                        pattern_width, pattern_height, pattern_rate, header_size);
            return;
        }
    }
    throw Failure{"no-compatible-updated-h264-type", Exit::unsupported};
}

ComPtr<IMFSample> make_input(SyntheticNv12Converter& converter, ID3D11Device& device, UINT frame) {
    const auto texture = converter.make_output();
    converter.blit(*texture.Get(), frame, frame);
    ComPtr<IMFMediaBuffer> buffer;
    check(MFCreateDXGISurfaceBuffer(__uuidof(ID3D11Texture2D), texture.Get(), 0, FALSE,
                                   buffer.GetAddressOf()), "wrap-nv12-dxgi", &device);
    ComPtr<IMF2DBuffer> buffer_2d;
    check(buffer.As(&buffer_2d), "nv12-2d-buffer", &device);
    DWORD length = 0;
    check(buffer_2d->GetContiguousLength(&length), "nv12-buffer-length", &device);
    check(buffer->SetCurrentLength(length), "nv12-set-length", &device);

    ComPtr<IMFSample> sample;
    check(MFCreateSample(sample.GetAddressOf()), "create-input-sample");
    check(sample->AddBuffer(buffer.Get()), "add-dxgi-buffer");
    check(sample->SetSampleTime(pts(frame)), "input-pts");
    check(sample->SetSampleDuration(pts(frame + 1) - pts(frame)), "input-duration");
    return sample;
}

struct LockedBytes {
    IMFMediaBuffer& buffer;
    BYTE* bytes = nullptr;
    DWORD length = 0;

    explicit LockedBytes(IMFMediaBuffer& source) : buffer(source) {
        check(buffer.Lock(&bytes, nullptr, &length), "lock-compressed-buffer");
    }
    LockedBytes(const LockedBytes&) = delete;
    LockedBytes& operator=(const LockedBytes&) = delete;
    ~LockedBytes() { buffer.Unlock(); }
};

struct EncodedSample {
    LONGLONG timestamp;
    DWORD size;
    bool idr;
};

std::optional<EncodedSample> read_output(IMFTransform& transform, ID3D11Device& device, DWORD stream,
                                         UINT frame, bool first, bool& renegotiated,
                                         std::vector<BYTE>* fixture = nullptr,
                                         std::string* live_sample = nullptr) {
    MFT_OUTPUT_STREAM_INFO info{};
    check(transform.GetOutputStreamInfo(stream, &info), "get-output-stream-info", &device);
    ComPtr<IMFSample> supplied;
    if (!(info.dwFlags & (MFT_OUTPUT_STREAM_PROVIDES_SAMPLES |
                         MFT_OUTPUT_STREAM_CAN_PROVIDE_SAMPLES))) {
        if (!info.cbSize || info.cbSize > max_stream_bytes) {
            throw Failure{"output-buffer-capacity", Exit::unsupported};
        }
        ComPtr<IMFMediaBuffer> bytes;
        check(MFCreateAlignedMemoryBuffer(info.cbSize, info.cbAlignment ? info.cbAlignment - 1 : 0,
                                         bytes.GetAddressOf()), "allocate-compressed-buffer");
        check(MFCreateSample(supplied.GetAddressOf()), "create-output-sample");
        check(supplied->AddBuffer(bytes.Get()), "add-output-buffer");
    }
    MFT_OUTPUT_DATA_BUFFER output{};
    output.dwStreamID = stream;
    output.pSample = supplied.Get();
    DWORD status = 0;
    const auto result = transform.ProcessOutput(0, 1, &output, &status);
    ComPtr<IMFSample> provided;
    if (output.pSample != supplied.Get()) {
        provided.Attach(output.pSample);
    }
    ComPtr<IMFCollection> output_events;
    output_events.Attach(output.pEvents);
    if (result == MF_E_TRANSFORM_STREAM_CHANGE) {
        std::printf("output_format_change=requested status=0x%lx buffer_status=0x%lx\n",
                    status, output.dwStatus);
        if (!first || renegotiated || status != 0 ||
            output.dwStatus != MFT_OUTPUT_DATA_BUFFER_FORMAT_CHANGE) {
            throw Failure{"unexpected-h264-stream-change", Exit::unsupported, result};
        }
        renegotiate_h264(transform, device, stream);
        renegotiated = true;
        return std::nullopt;
    }
    check(result, "process-output", &device);
    if (!output.pSample || status != 0 ||
        (output.dwStatus & MFT_OUTPUT_DATA_BUFFER_NO_SAMPLE) != 0) {
        throw Failure{"h264-missing-sample", Exit::mismatch};
    }
    auto& sample = *output.pSample;
    LONGLONG timestamp = 0;
    check(sample.GetSampleTime(&timestamp), "output-pts");
    if (timestamp != pts(frame)) {
        std::fprintf(stderr, "expected_frame=%u expected_pts=%lld actual_pts=%lld\n",
                     frame, pts(frame), timestamp);
        throw Failure{"output-sequence", Exit::mismatch};
    }
    DWORD size = 0;
    check(sample.GetTotalLength(&size), "compressed-length");
    if (!size || size > max_stream_bytes - (fixture ? fixture->size() : 0) ||
        (live_sample && size > live::max_payload)) {
        throw Failure{"compressed-size", Exit::mismatch};
    }
    ComPtr<IMFMediaBuffer> bytes;
    check(sample.ConvertToContiguousBuffer(bytes.GetAddressOf()), "compress-contiguous-buffer");
    const LockedBytes data(*bytes.Get());
    if (!data.bytes || data.length != size) {
        throw Failure{"compressed-buffer-layout", Exit::mismatch};
    }
    const std::string_view payload(reinterpret_cast<const char*>(data.bytes), data.length);
    AnnexBMarkers markers;
    if (!check_annex_b_sample(payload, first, markers, live_sample != nullptr)) {
        std::fprintf(stderr, "frame=%u sample_bytes=%lu sps=%d pps=%d idr=%d non_idr=%d\n",
                     frame, size, markers.sps, markers.pps, markers.idr, markers.non_idr);
        throw Failure{"h264-annex-b-markers", Exit::mismatch};
    }
    if (live_sample) live_sample->assign(payload); // Unlock the MFT buffer before pipe I/O.
    if (fixture) {
        const auto offset = fixture->size();
        fixture->insert(fixture->end(), data.bytes, data.bytes + data.length);
        std::printf("output frame=%u pts=%lld offset=%zu bytes=%lu sps=%d pps=%d idr=%d non_idr=%d\n",
                    frame, timestamp, offset, data.length, markers.sps, markers.pps, markers.idr,
                    markers.non_idr);
    }
    return EncodedSample{timestamp, size, markers.idr};
}

class Streaming {
public:
    Streaming(IMFTransform& transform, ID3D11Device& device) : mft_(transform), device_(device) {
        check(mft_.ProcessMessage(MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, 0), "begin-streaming",
              &device_);
    }
    Streaming(const Streaming&) = delete;
    Streaming& operator=(const Streaming&) = delete;
    ~Streaming() {
        if (active_) {
            mft_.ProcessMessage(MFT_MESSAGE_COMMAND_FLUSH, 0);
            mft_.ProcessMessage(MFT_MESSAGE_NOTIFY_END_STREAMING, 0);
        }
    }
    void finish() {
        check(mft_.ProcessMessage(MFT_MESSAGE_NOTIFY_END_STREAMING, 0), "end-streaming", &device_);
        active_ = false;
    }

private:
    IMFTransform& mft_;
    ID3D11Device& device_;
    bool active_ = true;
};

std::optional<MediaEventType> poll_event(IMFMediaEventGenerator& events, ID3D11Device& device,
                                         DWORD input_stream) {
    ComPtr<IMFMediaEvent> event;
    const auto result = events.GetEvent(MF_EVENT_FLAG_NO_WAIT, event.GetAddressOf());
    if (result == MF_E_NO_EVENTS_AVAILABLE) {
        return std::nullopt;
    }
    check(result, "get-mft-event", &device);
    HRESULT status = S_OK;
    check(event->GetStatus(&status), "get-mft-event-status", &device);
    MediaEventType type{};
    check(event->GetType(&type), "get-mft-event-type", &device);
    if (FAILED(status)) {
        std::fprintf(stderr, "mft_event_type=%u\n", static_cast<unsigned>(type));
        check(status, "mft-event-status", &device);
    }
    if (type == METransformNeedInput) {
        UINT32 id = 0;
        check(event->GetUINT32(MF_EVENT_MFT_INPUT_STREAM_ID, &id), "need-input-stream-id");
        if (id != input_stream) {
            throw Failure{"unexpected-input-stream", Exit::mismatch};
        }
    }
    return type;
}

std::vector<BYTE> encode(IMFTransform& transform, IMFMediaEventGenerator& events, Streams streams,
                         const VideoDevice& graphics,
                         std::array<ComPtr<IMFSample>, frame_count>& inputs) {
    SyntheticNv12Converter converter(graphics);
    auto& device = *graphics.device.Get();
    Streaming streaming(transform, device);
    check(transform.ProcessMessage(MFT_MESSAGE_NOTIFY_START_OF_STREAM, 0), "start-of-stream",
          &device);
    std::puts("stream=started");
    UINT submitted = 0;
    UINT received = 0;
    UINT need_input_events = 0;
    UINT have_output_events = 0;
    bool renegotiated = false;
    std::vector<BYTE> fixture;
    const auto deadline = Clock::now() + event_timeout;
    for (;;) {
        if (Clock::now() >= deadline) {
            std::fprintf(stderr, "submitted=%u received=%u\n", submitted, received);
            check(device.GetDeviceRemovedReason(), "device-removed", &device);
            throw Failure{"mft-event-timeout", Exit::error};
        }
        const auto event = poll_event(events, device, streams.input);
        if (!event) {
            Sleep(1);
            continue;
        }
        const auto type = *event;
        switch (type) {
            case METransformNeedInput: {
                ++need_input_events;
                if (submitted == frame_count) {
                    // Requests already queued before END_OF_STREAM no longer authorize input.
                    break;
                }
                inputs[submitted] = make_input(converter, device, submitted);
                check(transform.ProcessInput(streams.input, inputs[submitted].Get(), 0),
                      "process-dxgi-input", &device);
                std::printf("input frame=%u tick=%u pts=%lld duration=%lld surface=dxgi_nv12\n",
                            submitted, submitted, pts(submitted), pts(submitted + 1) - pts(submitted));
                if (++submitted == frame_count) {
                    check(transform.ProcessMessage(MFT_MESSAGE_NOTIFY_END_OF_STREAM, streams.input),
                          "end-of-stream", &device);
                    check(transform.ProcessMessage(MFT_MESSAGE_COMMAND_DRAIN, 0), "command-drain",
                          &device);
                    std::puts("stream=draining");
                }
                break;
            }
            case METransformHaveOutput:
                ++have_output_events;
                if (received >= submitted) {
                    throw Failure{"unmatched-output", Exit::mismatch};
                }
                if (read_output(transform, device, streams.output, received, received == 0,
                                renegotiated, &fixture)) {
                    ++received;
                }
                break;
            case METransformDrainComplete:
                if (submitted != frame_count || received != frame_count) {
                    std::fprintf(stderr, "submitted=%u received=%u\n", submitted, received);
                    throw Failure{"incomplete-drain", Exit::mismatch};
                }
                std::printf("stream=drained need_input=%u have_output=%u\n", need_input_events,
                            have_output_events);
                check(device.GetDeviceRemovedReason(), "device-removed", &device);
                streaming.finish();
                return fixture;
            default:
                std::printf("mft_event_type=%u\n", static_cast<unsigned>(type));
                if (type == MEError) {
                    throw Failure{"mft-error-event", Exit::error};
                }
        }
    }
}

std::uint64_t qpc() {
    LARGE_INTEGER value{};
    if (!QueryPerformanceCounter(&value)) {
        throw Failure{"qpc-counter", Exit::error};
    }
    return static_cast<std::uint64_t>(value.QuadPart);
}

// A normal Sleep(1) can cost most of a 60 Hz frame on Windows. Keep polling
// HaveOutput while holding early NeedInput credits until the next deadline.
class PollTimer {
public:
    PollTimer()
        : timer_(CreateWaitableTimerExW(nullptr, nullptr, CREATE_WAITABLE_TIMER_HIGH_RESOLUTION,
                                        SYNCHRONIZE | TIMER_MODIFY_STATE)) {
        if (!timer_) {
            throw Failure{"poll-timer", Exit::unsupported, HRESULT_FROM_WIN32(GetLastError())};
        }
    }
    PollTimer(const PollTimer&) = delete;
    PollTimer& operator=(const PollTimer&) = delete;
    ~PollTimer() { CloseHandle(timer_); }

    void wait() const {
        LARGE_INTEGER delay{};
        delay.QuadPart = -10'000; // Relative 1 ms in 100 ns units.
        if (!SetWaitableTimer(timer_, &delay, 0, nullptr, nullptr, FALSE)) {
            throw Failure{"set-poll-timer", Exit::error, HRESULT_FROM_WIN32(GetLastError())};
        }
        if (WaitForSingleObject(timer_, 250) != WAIT_OBJECT_0) {
            throw Failure{"wait-poll-timer", Exit::error};
        }
    }

private:
    HANDLE timer_;
};

struct SustainedReport {
    sustained::Progress progress;
    const std::uint64_t epoch = qpc();
    std::uint64_t elapsed = 0;
    bool drained = false;

    explicit SustainedReport(std::uint64_t frequency) : progress(frequency) {
        std::printf("stream=started mode=sustained pid=%lu epoch_qpc=%llu qpc_frequency=%llu "
                    "warmup_s=%u measured_s=%u timeout_s=%u slots=%u max_drops=%u max_gap_ms=%u "
                    "max_idr_interval=%u engine=unverified\n",
                    GetCurrentProcessId(), epoch, frequency, sustained::warmup_seconds,
                    sustained::measured_seconds, sustained::timeout_seconds, sustained::slots,
                    sustained::max_drops, sustained::max_gap_ms, sustained::max_idr_interval);
    }

    std::uint64_t now() {
        const auto counter = qpc();
        if (counter < epoch) {
            throw Failure{"qpc-counter", Exit::error};
        }
        elapsed = counter - epoch;
        return elapsed;
    }

    ~SustainedReport() {
        const auto& p = progress;
        std::printf("drained=%d last_elapsed_qpc=%llu eos_elapsed_qpc=%llu submitted=%u "
                    "distinct_outputs=%u pre_eos=%u drain_outputs=%u unmatched_inputs=%u "
                    "peak_in_flight=%u peak_credits=%u overdue_idr_frames=%u\n",
                    drained, elapsed, p.eos(), p.submitted(), p.received(),
                    p.received() - p.drain_outputs(), p.drain_outputs(), p.pending(),
                    p.peak_pending(), p.peak_credits(), p.overdue_idrs());
        std::printf("warmup_submitted=%u warmup_skipped=%u measured_ticks=%u "
                    "measured_skipped=%u measured_submitted=%u measured_pre_eos=%u\n",
                    p.warmup().drawn, p.warmup().skipped, sustained::measured_ticks,
                    p.measured().skipped, p.inputs().count, p.outputs().count);
        const auto turnaround = p.turnaround();
        std::printf("turnaround_eligible=%u turnaround_count=%u turnaround_missing=%u "
                    "turnaround_unit=qpc_ticks turnaround_resolution_ticks=1 "
                    "turnaround_frequency_hz=%llu width=%d height=%d",
                    turnaround.eligible, turnaround.count, turnaround.missing(),
                    p.frequency(), pattern_width, pattern_height);
        if (turnaround.ticks) {
            std::printf(" turnaround_p50_qpc=%llu turnaround_p95_qpc=%llu turnaround_max_qpc=%llu",
                        turnaround.ticks->p50, turnaround.ticks->p95, turnaround.ticks->maximum);
        }
        std::putchar('\n');
        if (p.draining()) {
            std::printf("measured_payload_bytes=%llu measured_payload_bps=%llu\n",
                        p.measured_payload_bytes(), p.measured_payload_bps());
            std::printf("max_submission_gap_qpc=%llu max_output_gap_qpc=%llu\n",
                        p.inputs().gap(p.window()), p.outputs().gap(p.window()));
        }
        for (unsigned i = 0; i < sustained::measured_seconds; ++i) {
            std::printf("measured_second=%u submitted=%u validated_pre_eos=%u\n", i,
                        p.inputs().bins[i], p.outputs().bins[i]);
        }
    }
};

void encode_paced(IMFTransform& transform, IMFMediaEventGenerator& events, Streams streams,
                  const VideoDevice& graphics,
                  std::array<ComPtr<IMFSample>, frame_count>& inputs, live::Pipe* pipe) {
    static_assert(sustained::slots <= frame_count);
    SyntheticNv12Converter converter(graphics);
    auto& device = *graphics.device.Get();
    const PollTimer timer;
    LARGE_INTEGER frequency{};
    if (!QueryPerformanceFrequency(&frequency) || frequency.QuadPart <= 0) {
        throw Failure{"qpc-frequency", Exit::error};
    }
    bool renegotiated = false;
    Streaming streaming(transform, device);
    check(transform.ProcessMessage(MFT_MESSAGE_NOTIFY_START_OF_STREAM, 0), "start-of-stream",
          &device);
    SustainedReport report(static_cast<std::uint64_t>(frequency.QuadPart));
    auto& progress = report.progress;
    std::array<std::uint64_t, sustained::slots> source_us{};
    std::string payload;
    for (;;) {
        const auto now = report.now();
        if (progress.expired(now)) {
            check(device.GetDeviceRemovedReason(), "device-removed", &device);
            throw Failure{"sustained-timeout", Exit::error};
        }
        const auto due = pipe ? live::due(progress, now) : now;
        const bool send_eos = progress.advance(due, [&](UINT tick, unsigned slot) {
            if (pipe) source_us[slot] = live::microseconds(qpc(), progress.frequency());
            inputs[slot] = make_input(converter, device, tick);
            check(transform.ProcessInput(streams.input, inputs[slot].Get(), 0),
                  "process-dxgi-input", &device);
            const auto accepted = report.now();
            std::printf("input frame=%u pts=%lld elapsed_qpc=%llu in_flight=%u\n",
                        tick, pts(tick), accepted, progress.pending() + 1);
            return accepted;
        });
        if (send_eos) {
            check(transform.ProcessMessage(MFT_MESSAGE_NOTIFY_END_OF_STREAM, streams.input),
                  "end-of-stream", &device);
            check(transform.ProcessMessage(MFT_MESSAGE_COMMAND_DRAIN, 0), "command-drain", &device);
            std::printf("stream=draining elapsed_qpc=%llu pre_eos=%u pending=%u\n",
                        progress.eos(), progress.received(), progress.pending());
        }

        const auto event = poll_event(events, device, streams.input);
        if (!event) {
            timer.wait();
            continue;
        }
        switch (*event) {
            case METransformNeedInput:
                if (!progress.request()) {
                    throw Failure{"input-credit-overflow", Exit::mismatch};
                }
                break;
            case METransformHaveOutput: {
                if (!progress.pending()) {
                    throw Failure{"unmatched-output", Exit::mismatch};
                }
                const auto tick = progress.expected_id();
                const auto slot = progress.output_slot();
                const auto sample = read_output(transform, device, streams.output, tick,
                                                !progress.received(), renegotiated, nullptr,
                                                pipe ? &payload : nullptr);
                if (sample) {
                    const auto validated = report.now();
                    if (!progress.output(sample->timestamp, sample->idr, validated, sample->size)) {
                        throw Failure{"unmatched-output", Exit::mismatch};
                    }
                    // Release our reference only. Never write into a texture again,
                    // even if the MFT retains references after producing its output.
                    inputs[slot].Reset();
                    if (pipe) {
                        const auto encoded = live::microseconds(report.epoch + validated,
                                                                progress.frequency());
                        pipe->frame(tick, source_us[slot], encoded, payload, [&] { timer.wait(); });
                    }
                    std::printf("output frame=%u pts=%lld elapsed_qpc=%llu phase=%s "
                                "bytes=%lu idr=%d in_flight=%u\n",
                                tick, sample->timestamp, validated,
                                progress.draining() ? "drain" : "pre_eos",
                                sample->size, sample->idr, progress.pending());
                }
                break;
            }
            case METransformDrainComplete: {
                report.drained = true;
                const auto completed = report.now();
                check(device.GetDeviceRemovedReason(), "device-removed", &device);
                streaming.finish();
                if (pipe) {
                    if (progress.expired(completed)) throw Failure{"live-timeout", Exit::error};
                    if (!live::drained(progress)) {
                        throw Failure{"incomplete-live-drain", Exit::mismatch};
                    }
                } else if (const auto failure = progress.failure(completed)) {
                    const auto code = progress.expired(completed) ? Exit::error : Exit::mismatch;
                    throw Failure{failure, code};
                }
                return;
            }
            default:
                std::printf("mft_event_type=%u\n", static_cast<unsigned>(*event));
                if (*event == MEError) {
                    throw Failure{"mft-error-event", Exit::error};
                }
        }
    }
}

std::vector<BYTE> run(IDXGIFactory1& factory, const EncodeOptions& options, live::Pipe* pipe) {
    const bool paced = options.mode == EncodeMode::paced || options.mode == EncodeMode::live;
    const auto selected = select_adapter(factory, options.index);
    if (!factory.IsCurrent()) {
        throw Failure{"adapter-topology-changed", Exit::unsupported};
    }
    if (paced) {
        std::printf("requested_preset=\"%s\" requested_bitrate_bps=%u\n",
                    options.preset.name, options.preset.bitrate_bps);
        LARGE_INTEGER version{};
        const auto result = selected.adapter->CheckInterfaceSupport(__uuidof(IDXGIDevice), &version);
        std::printf("dxgi_driver_hr=0x%08x dxgi_driver_version=0x%016llx\n",
                    static_cast<unsigned>(result), static_cast<unsigned long long>(version.QuadPart));
    }
    ComApartment apartment;
    MediaFoundation mf;
    const Activations candidates(selected.luid);
    auto& activation = candidates.first();

    const auto graphics = create_video_device(selected);
    auto& device = *graphics.device.Get();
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

    // Unique surfaces outlive shutdown unless released after matching sustained output.
    std::array<ComPtr<IMFSample>, frame_count> inputs;
    OpenTransform encoder(activation);
    auto& transform = *encoder.transform.Get();
    ComPtr<IMFAttributes> attributes;
    check(transform.GetAttributes(attributes.GetAddressOf()), "mft-attributes");
    UINT32 async = 0;
    UINT32 aware = 0;
    attributes->GetUINT32(MF_TRANSFORM_ASYNC, &async);
    attributes->GetUINT32(MF_SA_D3D11_AWARE, &aware);
    UINT32 url_length = 0;
    const bool hardware_attribute =
        SUCCEEDED(attributes->GetStringLength(MFT_ENUM_HARDWARE_URL_Attribute, &url_length)) &&
        url_length != 0;
    std::printf("mft_async=%u d3d11_aware=%u hardware_attribute=%d\n", async, aware,
                hardware_attribute);
    if (!hardware_attribute || async != TRUE || aware != TRUE) {
        throw Failure{"hardware-async-d3d11-mft-required", Exit::unsupported};
    }
    check(attributes->SetUINT32(MF_TRANSFORM_ASYNC_UNLOCK, TRUE), "unlock-async-mft");
    if (paced) {
        check(attributes->SetUINT32(MF_LOW_LATENCY, TRUE), "request-low-latency");
    }
    ComPtr<IMFMediaEventGenerator> events;
    check(encoder.transform.As(&events), "mft-event-generator");
    check(transform.ProcessMessage(MFT_MESSAGE_SET_D3D_MANAGER,
                                   reinterpret_cast<ULONG_PTR>(manager.Get())),
          "bind-mft-dxgi-manager", &device);
    std::puts("d3d_manager=bound");
    const auto streams = get_streams(transform);
    negotiate(transform, streams, device, options);

    std::vector<BYTE> fixture;
    if (paced) {
        encode_paced(transform, *events.Get(), streams, graphics, inputs, pipe);
    } else if (options.mode == EncodeMode::smoke) {
        fixture = encode(transform, *events.Get(), streams, graphics, inputs);
    }
    events.Reset();
    attributes.Reset();
    encoder.close();
    return fixture;
}

void save_fixture(const char* path, const std::vector<BYTE>& fixture) {
    // The smoke harness publishes only a validated stream, into a new local file.
    const auto file = CreateFileA(path, GENERIC_WRITE | DELETE, 0, nullptr, CREATE_NEW,
                                  FILE_ATTRIBUTE_NORMAL, nullptr);
    if (file == INVALID_HANDLE_VALUE) {
        check(HRESULT_FROM_WIN32(GetLastError()), "create-fixture");
    }
    DWORD written = 0;
    const auto size = static_cast<DWORD>(fixture.size());
    const auto wrote = WriteFile(file, fixture.data(), size, &written, nullptr);
    if (!wrote || written != size) {
        const auto error = wrote ? ERROR_WRITE_FAULT : GetLastError();
        FILE_DISPOSITION_INFO discard{TRUE};
        if (!SetFileInformationByHandle(file, FileDispositionInfo, &discard, sizeof(discard))) {
            std::fprintf(stderr, "cleanup stage=discard-partial-fixture win32=%lu\n", GetLastError());
        }
        CloseHandle(file);
        throw Failure{"write-fixture", Exit::error, HRESULT_FROM_WIN32(error)};
    }
    if (!CloseHandle(file)) {
        check(HRESULT_FROM_WIN32(GetLastError()), "close-fixture");
    }
}

} // namespace

int main(int argc, char** argv) {
    std::setvbuf(stdout, nullptr, _IONBF, 0);
    const auto options = parse_encode_options(argc, argv);
    const auto mode = options.mode;
    if (mode == EncodeMode::invalid) {
        std::fputs("usage: video-encode --list-adapters | --probe <index> | "
                   "--sustained <index> [--preset \"Balanced\"|\"Low Latency\"|\"High Quality\"] "
                   "| --live-synthetic <index> --preset <name> "
                   "| --adapter <index> [--output <new-file>]\n", stderr);
        return static_cast<int>(Exit::usage);
    }
    try {
        std::optional<live::Pipe> pipe;
        if (mode == EncodeMode::live) pipe.emplace(options.preset);
        ComPtr<IDXGIFactory1> factory;
        check(CreateDXGIFactory1(IID_PPV_ARGS(factory.GetAddressOf())), "dxgi-factory");
        if (mode == EncodeMode::list) {
            list_adapters(*factory.Get());
        } else {
            const auto fixture = run(*factory.Get(), options, pipe ? &*pipe : nullptr);
            if (pipe) {
                pipe->finish(); // Only after drain and successful transform shutdown.
            } else if (mode == EncodeMode::paced) {
                std::puts("status=sustained engine=unverified");
            } else if (mode == EncodeMode::probe) {
                std::puts("status=negotiated");
            } else {
                if (argc == 5) {
                    save_fixture(argv[4], fixture);
                }
                std::printf("status=encoded frames=%u bytes=%zu\n", frame_count, fixture.size());
            }
        }
        return 0;
    } catch (const Failure& error) {
        std::fprintf(stderr, "category=%s stage=%s hr=0x%08x removed_reason=0x%08x\n",
                     category(error.code), error.stage, static_cast<unsigned>(error.result),
                     static_cast<unsigned>(error.removed_reason));
        return static_cast<int>(error.code);
    } catch (const std::exception& error) {
        std::fprintf(stderr, "category=error stage=encode-probe detail=%s\n", error.what());
        return static_cast<int>(Exit::error);
    }
}
