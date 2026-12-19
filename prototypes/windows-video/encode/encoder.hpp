#pragma once

#include "annex_b.hpp"
#include "../desktop_trace.hpp"
#include "encode_policy.hpp"
#include "live_stream.hpp"
#include "../decode/live_h264.hpp"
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

namespace windows_video::encoder {

using Microsoft::WRL::ComPtr;
using Clock = std::chrono::steady_clock;

constexpr UINT frame_count = 6;
constexpr UINT32 h264_main_profile = 77;
#ifdef STREAM_IO_DESKTOP_1440
// At 120 Hz, 160 x 90 needs level 5.2. Both 180-wide pictures
// exceed the 2,073,600 macroblocks/s limit and need level 6.
constexpr UINT32 h264_desktop_level = decode_fixture::live::h264_level;
static_assert(h264_desktop_level == (pattern_rate == 60 ? 51 : pattern_height == 1440 ? 52 : 60));
#endif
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
    EncodePreset preset;

    // 1080p defaults leave level selection to the MFT. Both overrides
    // require level 5.1 to allow up to 240 Mbps at Main profile.
    bool fixed_level() const {
        return pattern_height != 1080 || preset.overrides_display_bitrate();
    }

    UINT32 level() const {
        return decode_fixture::live::display_level(preset.overrides_display_bitrate());
    }

    bool verify_bitrate() const {
        return pattern_rate == 120 || preset.overrides_display_bitrate();
    }
};

inline Streams get_streams(IMFTransform& transform, EncodePreset preset) {
    DWORD input_count = 0;
    DWORD output_count = 0;
    check(transform.GetStreamCount(&input_count, &output_count), "mft-stream-count");
    if (input_count != 1 || output_count != 1) {
        throw Failure{"mft-stream-topology", Exit::unsupported};
    }
    Streams streams{0, 0, preset};
    const auto result = transform.GetStreamIDs(1, &streams.input, 1, &streams.output);
    if (result == E_NOTIMPL) {
        return {0, 0, preset};
    }
    check(result, "mft-stream-ids");
    return streams;
}

inline ComPtr<IMFMediaType> video_type(const GUID& subtype) {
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

inline bool matches_h264_type(IMFMediaType& media_type, Streams streams);

inline void verify_desktop_profile(IMFTransform& transform, Streams streams) {
    if (!streams.verify_bitrate()) return;
    ComPtr<IMFMediaType> current;
    check(transform.GetOutputCurrentType(streams.output, current.GetAddressOf()), "get-desktop-h264-type");
    if (!current || !matches_h264_type(*current.Get(), streams)) {
        throw Failure{"unsupported-desktop-h264-profile", Exit::unsupported};
    }
}

inline void negotiate(IMFTransform& transform, Streams streams, ID3D11Device& device,
                      bool paced) {
    auto output = video_type(MFVideoFormat_H264);
    const auto average_bitrate = streams.preset.bitrate_bps;
    check(output->SetUINT32(MF_MT_AVG_BITRATE, average_bitrate), "h264-bitrate");
    check(output->SetUINT32(MF_MT_MPEG2_PROFILE, h264_main_profile), "h264-profile");
    if (streams.fixed_level()) {
        check(output->SetUINT32(MF_MT_MPEG2_LEVEL, streams.level()), "h264-level");
    }
    if (paced) {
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
    verify_desktop_profile(transform, streams);
    std::printf("negotiated=ok in_stream=%lu out_stream=%lu width=%d height=%d rate=%u/1 "
                "h264_requested_profile=%u requested_bitrate=%u\n", streams.input, streams.output,
                pattern_width, pattern_height, pattern_rate, h264_main_profile, average_bitrate);
}

inline bool matches_h264_type(IMFMediaType& media_type, Streams streams) {
    if (streams.verify_bitrate()) {
        UINT32 bitrate = 0;
        UINT32 aspect_x = 0;
        UINT32 aspect_y = 0;
        if (FAILED(media_type.GetUINT32(MF_MT_AVG_BITRATE, &bitrate)) ||
            bitrate != streams.preset.bitrate_bps ||
            FAILED(MFGetAttributeRatio(&media_type, MF_MT_PIXEL_ASPECT_RATIO, &aspect_x, &aspect_y)) ||
            !aspect_x || aspect_x != aspect_y) return false;
    }
    if (streams.fixed_level()) {
        UINT32 level = 0;
        if (FAILED(media_type.GetUINT32(MF_MT_MPEG2_LEVEL, &level)) ||
            level != streams.level()) return false;
    }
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

inline void renegotiate_h264(IMFTransform& transform, ID3D11Device& device, Streams streams) {
    const auto stream = streams.output;
    for (DWORD i = 0; i < 32; ++i) {
        ComPtr<IMFMediaType> type;
        const auto result = transform.GetOutputAvailableType(stream, i, type.GetAddressOf());
        if (result == MF_E_NO_MORE_TYPES) {
            break;
        }
        check(result, "get-updated-h264-type", &device);
        if (matches_h264_type(*type.Get(), streams)) {
            check(transform.SetOutputType(stream, type.Get(), 0), "set-updated-h264-type", &device);
            verify_desktop_profile(transform, streams);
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

inline ComPtr<IMFSample> wrap_input(ID3D11Texture2D& texture, ID3D11Device& device, UINT frame) {
    ComPtr<IMFMediaBuffer> buffer;
    check(MFCreateDXGISurfaceBuffer(__uuidof(ID3D11Texture2D), &texture, 0, FALSE,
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

inline std::optional<EncodedSample> read_output(IMFTransform& transform, ID3D11Device& device, Streams streams,
                                         UINT frame, bool first, bool& renegotiated,
                                         std::vector<BYTE>* fixture = nullptr,
                                         bool live_checks = false, std::string* live_sample = nullptr) {
    const auto stream = streams.output;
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
        renegotiate_h264(transform, device, streams);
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
        (live_checks && size > live::max_payload)) {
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
    // Fixed-level shares validate the actual SPS with the viewer's bounded
    // parser before IPC, including the 1080p bitrate overrides.
    const bool valid = streams.fixed_level()
        ? live_checks && decode_fixture::live::check_picture(
            payload, first, markers, streams.preset.overrides_display_bitrate())
        : check_annex_b_sample(payload, first, markers, live_checks);
    if (!valid) {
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

inline std::optional<MediaEventType> poll_event(IMFMediaEventGenerator& events, ID3D11Device& device,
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

inline std::uint64_t qpc() {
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

    SustainedReport(std::uint64_t frequency, const char* mode, ShareDuration length)
        : progress(frequency, length) {
        if (progress.session()) {
            std::printf("stream=started mode=%s session_seconds=%u slots=%u engine=unverified\n",
                        mode, duration_seconds(length), sustained::slots);
            return;
        }
        std::printf("stream=started mode=%s pid=%lu epoch_qpc=%llu qpc_frequency=%llu "
                    "warmup_s=%u measured_s=%u timeout_s=%u slots=%u max_drops=%u max_gap_ms=%u "
                    "max_idr_interval=%u engine=unverified\n",
                    mode, GetCurrentProcessId(), epoch, frequency, sustained::warmup_seconds,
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
        if (p.session()) return;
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

// Called on the encoder thread. Only poll a new image with a due tick,
// credit and free slot. Keep pumping MFT events if no image has arrived.
template <typename Source>
void encode_paced(IMFTransform& transform, IMFMediaEventGenerator& events, Streams streams,
                  const VideoDevice& graphics,
                  std::array<ComPtr<IMFSample>, frame_count>& inputs, Source& source,
                  ShareDuration length = ShareDuration::trial,
                  desktop_trace::Recorder* trace = nullptr) {
    static_assert(sustained::slots <= frame_count);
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
    SustainedReport report(static_cast<std::uint64_t>(frequency.QuadPart), source.mode(), length);
    auto& progress = report.progress;
    // On failure drop duplication before diagnostics, flush or shutdown.
    // The normal EOS path stops it even earlier, before drain.
    struct StopSource {
        Source& source;
        ~StopSource() { source.stop(); }
    } stop_on_exit{source};
    std::array<std::uint64_t, sustained::slots> source_us{};
    for (;;) {
        const auto now = report.now();
        if (progress.expired(now)) {
            check(device.GetDeviceRemovedReason(), "device-removed", &device);
            throw Failure{"sustained-timeout", Exit::error};
        }
        const auto due = source.poll(progress, now, report.epoch);
        const bool send_eos = due && progress.advance(*due, [&](UINT tick, unsigned slot) {
            if (source.live_timing()) {
                source_us[slot] = live::microseconds(source.source_qpc(), progress.frequency());
            }
            const auto texture = source.texture(tick);
            inputs[slot] = wrap_input(*texture.Get(), device, tick);
            source.before_submit();
            check(transform.ProcessInput(streams.input, inputs[slot].Get(), 0),
                  "process-dxgi-input", &device);
            const auto accepted = report.now();
            if (trace) trace->input(true, tick, Clock::now());
            std::printf("input frame=%u pts=%lld elapsed_qpc=%llu in_flight=%u\n",
                        tick, pts(tick), accepted, progress.pending() + 1);
            return accepted;
        });
        if (send_eos) {
            source.stop();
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
                const auto sample = read_output(transform, device, streams, tick,
                                                !progress.received(), renegotiated, nullptr,
                                                source.live_timing(), source.payload());
                if (sample) {
                    const auto validated = report.now();
                    if (!progress.output(sample->timestamp, sample->idr, validated, sample->size)) {
                        throw Failure{"unmatched-output", Exit::mismatch};
                    }
                    // Release our reference only. Never write into a texture again,
                    // even if the MFT retains references after producing its output.
                    inputs[slot].Reset();
                    if (source.live_timing()) {
                        const auto encoded = live::microseconds(report.epoch + validated,
                                                                progress.frequency());
                        source.frame(tick, source_us[slot], encoded, sample->size, timer);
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
                if (source.live_timing()) {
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

// Source selection and consent belong to each executable. Share only device
// setup, codec negotiation and the scoped MFT lifetime.
template <typename Encode>
void run(const SelectedAdapter& selected, bool paced, EncodePreset preset, Encode encode) {
    if (paced) {
        std::printf("requested_preset=\"%s\" requested_bitrate_bps=%u\n",
                    preset.name, preset.bitrate_bps);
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
    const auto streams = get_streams(transform, preset);
    negotiate(transform, streams, device, paced);
    encode(transform, *events.Get(), streams, graphics, inputs);
    events.Reset();
    attributes.Reset();
    encoder.close();
}

} // namespace windows_video::encoder
