#define WIN32_LEAN_AND_MEAN
#define NOMINMAX
#if defined(STREAM_IO_DESKTOP_1440) || defined(STREAM_IO_DESKTOP_120)
#error The experimental desktop encoder requires the supervised share entry point
#endif
#include "display_capture.hpp"

namespace {

using namespace windows_video;
using namespace windows_video::encoder;
using namespace windows_video::display;

class DisplaySource final : public DisplayCapture<OwnerWindow> {
public:
    using DisplayCapture::DisplayCapture;

    const char* mode() const { return "local-display"; }

    // Only numeric metadata reaches this sink. No compressed copy, pipe,
    // serialized header, network endpoint or fixture destination exists here.
    std::string* payload() const { return nullptr; }
    void frame(UINT tick, std::uint64_t source, std::uint64_t encoded, DWORD bytes,
               const PollTimer&) {
        const live::Frame next{tick, source, encoded, bytes};
        if (!next.valid_after(previous_)) throw Failure{"display-frame-order", Exit::mismatch};
        previous_ = next;
        std::printf("source=selected-display tick=%u source_us=%llu encoded_us=%llu\n",
                    tick, source, encoded);
    }

private:
    std::optional<live::Frame> previous_;
};

void trial(const Selection& selection) {
    require_local_console();
    if (!SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2)) {
        throw Failure{"display-dpi-awareness", Exit::unsupported};
    }
    ComPtr<IDXGIFactory1> factory;
    check(CreateDXGIFactory1(IID_PPV_ARGS(factory.GetAddressOf())), "display-factory");
    const Route route(*factory.Get(), selection);
    OwnerWindow owner;
    const auto verify = [&] {
        owner.verify();
        route.verify();
    };
    approved_run(verify, [&] { return owner.prompt(selection); }, [&] {
        std::puts("source=selected-display scope=local-only target_fps=60");
        run(route.selected(), true, balanced, [&](auto& transform, auto& events, Streams streams,
                                                 const VideoDevice& graphics, auto& inputs) {
            verify();
            DisplaySource source(graphics, owner, route);
            encode_paced(transform, events, streams, graphics, inputs, source);
            verify();
            source.report();
        });
        verify();
    });
}

} // namespace

int main(int argc, char** argv) {
    const auto selection = windows_video::display::parse(argc, argv);
    if (!selection) {
        std::fputs("usage: video-display --local-display-once <adapter> <output> "
                   "<0xDEVICE> <HIGH8:LOW8> <DISPLAYn>\n", stderr);
        return static_cast<int>(Exit::usage);
    }
    try {
        trial(*selection);
        std::puts("status=local-display-drained engine=unverified");
        return 0;
    } catch (const Failure& error) {
        std::fprintf(stderr, "category=%s stage=%s hr=0x%08x removed_reason=0x%08x\n",
                     category(error.code), error.stage, static_cast<unsigned>(error.result),
                     static_cast<unsigned>(error.removed_reason));
        return static_cast<int>(error.code);
    } catch (const std::exception& error) {
        std::fprintf(stderr, "category=error stage=local-display detail=%s\n", error.what());
        return static_cast<int>(Exit::error);
    }
}
