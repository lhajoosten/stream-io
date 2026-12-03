// Fixed memory-only probe of Microsoft's synchronous software H.264 transforms.
#include "../pattern/pattern.hpp"

#include <windows.h>
#include <mfapi.h>
#include <mferror.h>
#include <mfidl.h>
#include <mftransform.h>
#include <wmcodecdsp.h>
#include <wrl/client.h>
#include <algorithm>
#include <atomic>
#include <cstdint>
#include <array>
#include <cstdio>
#include <cstring>
#include <utility>
#include <vector>

using Microsoft::WRL::ComPtr;

namespace {
constexpr UINT32 width = 320, height = 192, rate = 30;
constexpr DWORD image_size = width * height * 3 / 2;
constexpr DWORD max_buffer = 4 * 1024 * 1024;
constexpr DWORD max_unit = 512 * 1024;
constexpr std::array<UINT32, 4> ticks{0, 1, 7, 8};
constexpr LONGLONG pts(std::size_t n) { return static_cast<LONGLONG>(n) * 10'000'000 / rate; }

struct Failure { const char* stage; HRESULT hr; int exit; };
void check(HRESULT hr, const char* stage) {
    if (FAILED(hr)) throw Failure{stage, hr, 1};
}
void expect(bool ok, const char* stage) {
    if (!ok) throw Failure{stage, E_UNEXPECTED, 1};
}
struct Apartment {
    Apartment() { check(CoInitializeEx(nullptr, COINIT_MULTITHREADED), "com"); }
    ~Apartment() { CoUninitialize(); }
};
struct Foundation {
    Foundation() { check(MFStartup(MF_VERSION, MFSTARTUP_NOSOCKET), "mf-startup"); }
    ~Foundation() { MFShutdown(); }
};
struct Activations {
    IMFActivate** values = nullptr;
    UINT32 count = 0;
    ~Activations() {
        for (UINT32 i = 0; i < count; ++i) values[i]->Release();
        CoTaskMemFree(values);
    }
};
ComPtr<IMFTransform> software_transform(const GUID& category, const GUID& clsid,
                                       const char* stage) {
    Activations entries;
    check(MFTEnumEx(category, MFT_ENUM_FLAG_SYNCMFT, nullptr, nullptr,
                    &entries.values, &entries.count), "enumerate-software-transforms");
    bool found = false;
    for (UINT32 i = 0; i < entries.count; ++i) {
        GUID current{};
        if (SUCCEEDED(entries.values[i]->GetGUID(MFT_TRANSFORM_CLSID_Attribute, &current)) &&
            IsEqualGUID(current, clsid)) {
            MF_ATTRIBUTE_TYPE type{};
            expect(entries.values[i]->GetItemType(MFT_ENUM_HARDWARE_URL_Attribute, &type) ==
                       MF_E_ATTRIBUTENOTFOUND, "hardware-activation-not-allowed");
            found = true;
            break;
        }
    }
    if (!found) throw Failure{stage, REGDB_E_CLASSNOTREG, 77};
    ComPtr<IMFTransform> transform;
    const auto hr = CoCreateInstance(clsid, nullptr, CLSCTX_INPROC_SERVER,
                                    IID_PPV_ARGS(transform.GetAddressOf()));
    if (hr == REGDB_E_CLASSNOTREG || hr == HRESULT_FROM_WIN32(ERROR_MOD_NOT_FOUND)) {
        throw Failure{stage, hr, 77};
    }
    check(hr, stage);
    ComPtr<IMFAttributes> attrs;
    const auto attributes_hr = transform->GetAttributes(attrs.GetAddressOf());
    if (attributes_hr != E_NOTIMPL) {
        check(attributes_hr, "transform-attributes");
        UINT32 async_value = 0;
        const auto async_hr = attrs->GetUINT32(MF_TRANSFORM_ASYNC, &async_value);
        expect(async_hr == MF_E_ATTRIBUTENOTFOUND ||
                   (async_hr == S_OK && async_value == 0), "synchronous-only");
    }
    DWORD inputs = 0, outputs = 0, input_id = 0, output_id = 0;
    check(transform->GetStreamCount(&inputs, &outputs), "stream-count");
    expect(inputs == 1 && outputs == 1, "one-input-one-output");
    const auto stream_hr = transform->GetStreamIDs(1, &input_id, 1, &output_id);
    if (stream_hr != E_NOTIMPL) {
        check(stream_hr, "stream-ids");
        expect(input_id == 0 && output_id == 0, "fixed-stream-ids");
    }
    return transform;
}

ComPtr<IMFMediaType> video(const GUID& subtype) {
    ComPtr<IMFMediaType> type;
    check(MFCreateMediaType(type.GetAddressOf()), "create-type");
    check(type->SetGUID(MF_MT_MAJOR_TYPE, MFMediaType_Video), "major-type");
    check(type->SetGUID(MF_MT_SUBTYPE, subtype), "subtype");
    check(MFSetAttributeSize(type.Get(), MF_MT_FRAME_SIZE, width, height), "size");
    check(MFSetAttributeRatio(type.Get(), MF_MT_FRAME_RATE, rate, 1), "rate");
    check(MFSetAttributeRatio(type.Get(), MF_MT_PIXEL_ASPECT_RATIO, 1, 1), "aspect");
    check(type->SetUINT32(MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive), "interlace");
    return type;
}
void decoder_output(IMFTransform& transform) {
    for (DWORD i = 0; i < 32; ++i) {
        ComPtr<IMFMediaType> type;
        const auto hr = transform.GetOutputAvailableType(0, i, type.GetAddressOf());
        if (hr == MF_E_NO_MORE_TYPES) break;
        check(hr, "decoder-available-type");
        GUID subtype{};
        UINT32 w = 0, h = 0;
        if (SUCCEEDED(type->GetGUID(MF_MT_SUBTYPE, &subtype)) &&
            IsEqualGUID(subtype, MFVideoFormat_NV12) &&
            SUCCEEDED(MFGetAttributeSize(type.Get(), MF_MT_FRAME_SIZE, &w, &h)) &&
            w == width && h == height) {
            check(transform.SetOutputType(0, type.Get(), 0), "decoder-set-nv12");
            return;
        }
    }
    throw Failure{"expected-nv12-type", MF_E_INVALIDMEDIATYPE, 1};
}
struct Locked {
    IMFMediaBuffer& buffer;
    BYTE* bytes = nullptr;
    explicit Locked(IMFMediaBuffer& b) : buffer(b) {
        check(buffer.Lock(&bytes, nullptr, nullptr), "buffer-lock");
    }
    ~Locked() { buffer.Unlock(); }
};
struct Sample {
    ComPtr<IMFSample> sample;
    ComPtr<IMFMediaBuffer> buffer;
};
Sample allocate(DWORD length, DWORD alignment = 0) {
    expect(length > 0 && length <= max_buffer, "buffer-limit");
    Sample out;
    check(MFCreateSample(out.sample.GetAddressOf()), "create-sample");
    check(MFCreateAlignedMemoryBuffer(length, alignment, out.buffer.GetAddressOf()),
          "allocate-memory-buffer");
    check(out.sample->AddBuffer(out.buffer.Get()), "add-buffer");
    return out;
}
ComPtr<IMFSample> copy_in(const std::vector<BYTE>& bytes, std::size_t index) {
    expect(!bytes.empty() && bytes.size() <= max_buffer, "input-size");
    const auto length = static_cast<DWORD>(bytes.size());
    auto out = allocate(length);
    {
        const Locked lock(*out.buffer.Get());
        std::memcpy(lock.bytes, bytes.data(), length);
    }
    check(out.buffer->SetCurrentLength(length), "length");
    check(out.sample->SetSampleTime(pts(index)), "input-pts");
    check(out.sample->SetSampleDuration(pts(index + 1) - pts(index)), "input-duration");
    return out.sample;
}
std::vector<BYTE> copy_out(IMFSample& sample, bool raw) {
    DWORD count = 0;
    check(sample.GetBufferCount(&count), "buffer-count");
    expect(count == 1, "one-buffer");
    ComPtr<IMFMediaBuffer> buffer;
    check(sample.GetBufferByIndex(0, buffer.GetAddressOf()), "output-buffer");
    ComPtr<IMFDXGIBuffer> dxgi;
    expect(buffer.As(&dxgi) == E_NOINTERFACE, "dxgi-buffer-not-allowed");

    ComPtr<IMF2DBuffer> two_d;
    const auto hr = buffer.As(&two_d);
    if (SUCCEEDED(hr)) {
        expect(raw, "compressed-2d-buffer");
        DWORD length = 0;
        check(two_d->GetContiguousLength(&length), "2d-size");
        expect(length == image_size, "2d-nv12-size");
        std::vector<BYTE> bytes(length);
        check(two_d->ContiguousCopyTo(bytes.data(), length), "copy-2d-memory");
        return bytes;
    }
    expect(hr == E_NOINTERFACE, "buffer-kind");
    DWORD length = 0;
    check(buffer->GetCurrentLength(&length), "output-length");
    expect(raw ? length == image_size : length > 0 && length <= max_unit, "output-size");
    const Locked lock(*buffer.Get());
    return {lock.bytes, lock.bytes + length};
}

struct Stream {
    IMFTransform& transform;
    bool started = false;
    explicit Stream(IMFTransform& mft) : transform(mft) {
        check(transform.ProcessMessage(MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, 0), "begin-stream");
        started = true;
        const auto hr = transform.ProcessMessage(MFT_MESSAGE_NOTIFY_START_OF_STREAM, 0);
        if (FAILED(hr)) {
            transform.ProcessMessage(MFT_MESSAGE_NOTIFY_END_STREAMING, 0);
            started = false;
            check(hr, "start-stream");
        }
    }
    ~Stream() {
        if (started) {
            transform.ProcessMessage(MFT_MESSAGE_COMMAND_FLUSH, 0);
            transform.ProcessMessage(MFT_MESSAGE_NOTIFY_END_STREAMING, 0);
        }
    }
    void drain() const {
        check(transform.ProcessMessage(MFT_MESSAGE_NOTIFY_END_OF_STREAM, 0), "end-input");
        check(transform.ProcessMessage(MFT_MESSAGE_COMMAND_DRAIN, 0), "drain");
    }
    void finish() {
        check(transform.ProcessMessage(MFT_MESSAGE_NOTIFY_END_STREAMING, 0), "end-stream");
        started = false;
    }
};

template <typename Sink>
void convert(IMFTransform& mft, bool decoded,
             const std::array<std::vector<BYTE>, ticks.size()>& inputs, Sink sink) {
    Stream stream(mft);
    unsigned changes = 0;
    std::size_t count = 0;
    auto pump = [&] {
        for (unsigned attempt = 0; attempt < 8; ++attempt) {
            MFT_OUTPUT_STREAM_INFO info{};
            check(mft.GetOutputStreamInfo(0, &info), "output-allocation-info");
            ComPtr<IMFSample> caller;
            if (!(info.dwFlags & MFT_OUTPUT_STREAM_PROVIDES_SAMPLES)) {
                const auto fallback = decoded ? image_size : max_unit;
                caller = allocate(info.cbSize ? info.cbSize : fallback, info.cbAlignment).sample;
            }
            MFT_OUTPUT_DATA_BUFFER output{};
            output.pSample = caller.Get();
            DWORD status = 0;
            const auto hr = mft.ProcessOutput(0, 1, &output, &status);
            ComPtr<IMFCollection> events;
            events.Attach(output.pEvents);
            ComPtr<IMFSample> sample;
            if (output.pSample == caller.Get()) sample = caller;
            else sample.Attach(output.pSample);
            if (hr == MF_E_TRANSFORM_NEED_MORE_INPUT) return;
            if (hr == MF_E_TRANSFORM_STREAM_CHANGE && decoded && changes++ == 0) {
                decoder_output(mft);
                continue;
            }
            check(hr, "process-output");
            expect(status == 0 && sample.Get() && count < ticks.size(), "unexpected-output");
            LONGLONG time = 0;
            check(sample->GetSampleTime(&time), "output-pts");
            expect(time == pts(count), "ordered-output-pts");
            sink(count++, time, copy_out(*sample.Get(), decoded));
        }
        throw Failure{"output-iteration-limit", E_UNEXPECTED, 1};
    };
    for (std::size_t i = 0; i < inputs.size(); ++i) {
        const auto sample = copy_in(inputs[i], i);
        check(mft.ProcessInput(0, sample.Get(), 0), "process-input");
        pump();
    }
    stream.drain();
    pump();
    expect(count == inputs.size(), "output-count");
    stream.finish();
}

BYTE luma(UINT32 rgb) {
    const auto r = (rgb >> 16) & 255U, g = (rgb >> 8) & 255U, b = rgb & 255U;
    const auto gray = (77 * r + 150 * g + 29 * b + 128) / 256;
    return static_cast<BYTE>(16 + (219 * gray + 127) / 255);
}
std::array<std::vector<BYTE>, ticks.size()> make_clip() {
    std::array<std::vector<BYTE>, ticks.size()> clip;
    windows_video::PatternFrame pattern(width, height);
    for (std::size_t i = 0; i < ticks.size(); ++i) {
        pattern.draw(ticks[i]);
        clip[i].assign(image_size, 128); // Neutral 4:2:0 chroma for this luma-only probe.
        std::transform(pattern.pixels(), pattern.pixels() + width * height, clip[i].begin(), luma);
    }
    return clip;
}
void compare_counter(const std::vector<BYTE>& expected, const std::vector<BYTE>& decoded) {
    constexpr UINT32 unit = 6, origin_x = (width - 35 * unit) / 2 + 30 * unit;
    constexpr UINT32 origin_y = height / 3;
    constexpr std::array<UINT32, 7> xs{2, 4, 4, 2, 0, 0, 2};
    constexpr std::array<UINT32, 7> ys{0, 1, 4, 6, 4, 1, 3};
    for (std::size_t i = 0; i < xs.size(); ++i) {
        const auto index = (origin_y + ys[i] * unit + unit / 2) * width +
                           origin_x + xs[i] * unit + unit / 2;
        const auto original = expected[index];
        const auto measured = decoded[index];
        expect((original == 16 && measured <= 48) ||
                   (original == 235 && measured >= 203), "counter-luma");
    }
}
bool has_nal(const std::vector<BYTE>& bytes, BYTE type) {
    for (std::size_t i = 0; i + 3 < bytes.size(); ++i) {
        if (bytes[i] == 0 && bytes[i + 1] == 0 && bytes[i + 2] == 1 &&
            (bytes[i + 3] & 31U) == type) return true;
    }
    return false;
}

constexpr std::size_t plane_bytes = width * height;
struct VerifiedClip {
    std::array<BYTE, plane_bytes * ticks.size()> luma{};
    std::array<LONGLONG, ticks.size()> times{};
};

void run(VerifiedClip* verified) {
    const Apartment apartment;
    const Foundation foundation;
    const auto encoder = software_transform(MFT_CATEGORY_VIDEO_ENCODER,
                                             __uuidof(CMSH264EncoderMFT), "inbox-encoder");
    const auto decoder = software_transform(MFT_CATEGORY_VIDEO_DECODER,
                                             __uuidof(CMSH264DecoderMFT), "inbox-decoder");
    const auto clip = make_clip();
    auto compressed = video(MFVideoFormat_H264);
    check(compressed->SetUINT32(MF_MT_AVG_BITRATE, 800'000), "encoder-bitrate");
    check(compressed->SetUINT32(MF_MT_MPEG2_PROFILE, 66), "baseline-profile");
    check(encoder->SetOutputType(0, compressed.Get(), 0), "encoder-output");
    check(encoder->SetInputType(0, video(MFVideoFormat_NV12).Get(), 0), "encoder-input");

    std::array<std::vector<BYTE>, ticks.size()> encoded;
    convert(*encoder.Get(), false, clip, [&](std::size_t i, LONGLONG, std::vector<BYTE> bytes) {
        encoded[i] = std::move(bytes);
    });

    if (!has_nal(encoded.front(), 7) || !has_nal(encoded.front(), 8)) {
        ComPtr<IMFMediaType> current;
        check(encoder->GetOutputCurrentType(0, current.GetAddressOf()), "encoded-type");
        UINT32 length = 0;
        check(current->GetBlobSize(MF_MT_MPEG_SEQUENCE_HEADER, &length), "sequence-header-size");
        expect(length > 0 && length <= max_unit, "header-limit");
        std::vector<BYTE> header(length);
        check(current->GetBlob(MF_MT_MPEG_SEQUENCE_HEADER, header.data(), length, nullptr),
              "sequence-header-copy");
        expect(has_nal(header, 7) && has_nal(header, 8), "annex-b-sequence-header");
        header.insert(header.end(), encoded.front().begin(), encoded.front().end());
        encoded.front() = std::move(header);
    }
    expect(has_nal(encoded.front(), 5), "first-access-unit-idr");
    const auto decoder_input = video(MFVideoFormat_H264);
    // No Source Reader, codec fallback, manager, device, or GPU-backed input.
    check(decoder->SetInputType(0, decoder_input.Get(), 0), "decoder-input");
    decoder_output(*decoder.Get());
    convert(*decoder.Get(), true, encoded, [&](std::size_t i, LONGLONG time, const auto& decoded_frame) {
        compare_counter(clip[i], decoded_frame);
        if (verified) {
            verified->times[i] = time;
            std::copy_n(decoded_frame.data(), plane_bytes, verified->luma.data() + i * plane_bytes);
        }
    });
}
} // namespace

#ifdef STREAM_IO_TEST_PANE_ABI
// Private static-library seam. Never compiled into the headless executable.
extern "C" int stream_io_verified_luma(BYTE* pixels, std::size_t bytes,
                                       LONGLONG* times, std::size_t count) noexcept {
    constexpr auto frames_bytes = plane_bytes * ticks.size();
    constexpr auto times_bytes = sizeof(LONGLONG) * ticks.size();
    const auto p = reinterpret_cast<std::uintptr_t>(pixels);
    const auto t = reinterpret_cast<std::uintptr_t>(times);
    if (!pixels || !times || bytes != frames_bytes || count != ticks.size() ||
        t % alignof(LONGLONG) != 0 ||
        (p <= t ? t - p < frames_bytes : p - t < times_bytes)) return 2;

    static std::atomic_flag issued = ATOMIC_FLAG_INIT;
    if (issued.test_and_set()) return 3;

    try {
        VerifiedClip staged;
        run(&staged); // Transform and apartment owners are released before copying.
        std::memcpy(pixels, staged.luma.data(), frames_bytes);
        std::memcpy(times, staged.times.data(), times_bytes);
        return 0;
    } catch (const Failure& error) {
        return error.exit;
    } catch (...) {
        return 1;
    }
}
#else
int main(int argc, char**) {
    if (argc != 1) return 2;
    try {
        run(nullptr);
        std::puts("PASS clip=pattern-mf-software-four encoded=4 decoded=4 ordered_pts=4 counter_probes=28");
        return 0;
    } catch (const Failure& error) {
        std::fprintf(stderr, "%s stage=%s hr=0x%08lX\n",
                     error.exit == 77 ? "UNAVAILABLE" : "FAIL", error.stage,
                     static_cast<unsigned long>(error.hr));
        return error.exit;
    } catch (...) {
        std::fputs("FAIL stage=exception\n", stderr);
        return 1;
    }
}
#endif
