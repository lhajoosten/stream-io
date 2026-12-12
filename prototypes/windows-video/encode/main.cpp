#define WIN32_LEAN_AND_MEAN
#define NOMINMAX
#if defined(STREAM_IO_DESKTOP_1440) || defined(STREAM_IO_DESKTOP_120)
#error The experimental desktop encoder requires the supervised share entry point
#endif
#include "encoder.hpp"
#include "live_pipe.hpp"

namespace {

using namespace windows_video;
using namespace windows_video::encoder;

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
                const auto texture = converter.make_output();
                converter.blit(*texture.Get(), submitted, submitted);
                inputs[submitted] = wrap_input(*texture.Get(), device, submitted);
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

class SyntheticSource {
public:
    SyntheticSource(const VideoDevice& graphics, live::Pipe* pipe)
        : converter_(graphics), pipe_(pipe) {}

    bool live_timing() const { return pipe_ != nullptr; }
    const char* mode() const { return "sustained"; }
    std::optional<std::uint64_t> poll(const sustained::Progress& progress, std::uint64_t now,
                                      std::uint64_t) const {
        return live_timing() ? live::due(progress, now) : now;
    }
    std::uint64_t source_qpc() const { return qpc(); }

    ComPtr<ID3D11Texture2D> texture(UINT tick) {
        const auto output = converter_.make_output();
        converter_.blit(*output.Get(), tick, tick);
        return output;
    }

    void before_submit() const {}
    void stop() const noexcept {}
    std::string* payload() { return pipe_ ? &payload_ : nullptr; }

    void frame(UINT tick, std::uint64_t source, std::uint64_t encoded, DWORD, const PollTimer& timer) {
        pipe_->frame(tick, source, encoded, payload_, [&] { timer.wait(); });
    }

private:
    SyntheticNv12Converter converter_;
    live::Pipe* pipe_;
    std::string payload_;
};

std::vector<BYTE> run_synthetic(IDXGIFactory1& factory, const EncodeOptions& options, live::Pipe* pipe) {
    const bool paced = options.mode == EncodeMode::paced || options.mode == EncodeMode::live;
    const auto selected = select_adapter(factory, options.index);
    if (!factory.IsCurrent()) {
        throw Failure{"adapter-topology-changed", Exit::unsupported};
    }
    std::vector<BYTE> fixture;
    run(selected, paced, options.preset, [&](auto& transform, auto& events, Streams streams,
                                            const VideoDevice& graphics, auto& inputs) {
        if (paced) {
            SyntheticSource source(graphics, pipe);
            encode_paced(transform, events, streams, graphics, inputs, source);
        } else if (options.mode == EncodeMode::smoke) {
            fixture = encode(transform, events, streams, graphics, inputs);
        }
    });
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
            const auto fixture = run_synthetic(*factory.Get(), options, pipe ? &*pipe : nullptr);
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
