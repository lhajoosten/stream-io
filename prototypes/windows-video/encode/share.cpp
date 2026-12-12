#define WIN32_LEAN_AND_MEAN
#define NOMINMAX
#include "display_capture.hpp"
#include "live_pipe.hpp"
#include "share_owner.hpp"

namespace {

using namespace windows_video;
using namespace windows_video::display;
using namespace windows_video::encoder;

class ShareSource final : public DisplayCapture<share::Owner> {
public:
    ShareSource(const VideoDevice& graphics, const share::Owner& owner, const Route& route,
                live::Pipe& pipe)
        : DisplayCapture(graphics, owner, route), owner_control_(owner), pipe_(pipe) {}

    const char* mode() const { return "share-display"; }
    std::uint64_t source_qpc() const { return acquisition_qpc(); }
    std::string* payload() { return &payload_; }

    void frame(UINT tick, std::uint64_t source, std::uint64_t encoded, DWORD bytes,
               const PollTimer& timer) {
        verify(); // revalidate route after hardware encode, including drain
        if (payload_.size() != bytes) throw Failure{"share-length", Exit::mismatch};
        pipe_.frame(tick, source, encoded, payload_, [&] { timer.wait(); },
                    [&] { owner_control_.verify(); });
        payload_.clear();
    }

private:
    const share::Owner& owner_control_;
    live::Pipe& pipe_;
    std::string payload_; // one bounded, validated access unit
};

void trial(const share::Request& request) {
    const auto& selection = request.selection;
    const share::Supervisor supervisor(request.duration);
    live::Pipe pipe(balanced, request.duration);
    share::require_interactive_desktop();
    if (!SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2)) {
        throw Failure{"share-dpi-awareness", Exit::unsupported};
    }
    ComPtr<IDXGIFactory1> factory;
    check(CreateDXGIFactory1(IID_PPV_ARGS(factory.GetAddressOf())), "share-factory");
    const Route route(*factory.Get(), selection);
    route.verify();
    const share::Owner owner(selection, supervisor);
    owner.wait();
    route.verify();
    owner.verify();
    run(route.selected(), true, balanced, [&](auto& transform, auto& events, Streams streams,
                                             const VideoDevice& graphics, auto& inputs) {
        owner.verify();
        route.verify();
        ShareSource source(graphics, owner, route, pipe);
        encode_paced(transform, events, streams, graphics, inputs, source, request.duration);
    });
    route.verify();
    pipe.finish([&] { owner.verify(); }); // only after successful drain and shutdown
}

} // namespace

int main(int argc, char** argv) {
    const auto request = share::parse(argc, argv);
    if (!request) {
        std::fputs("usage: video-share --share-display-once|--share-display-session "
                   "<adapter> <output> "
                   "<0xDEVICE> <HIGH8:LOW8> <DISPLAYn> (approved supervisor only)\n", stderr);
        return static_cast<int>(Exit::usage);
    }
    try {
        trial(*request);
        return 0;
    } catch (const share::Cancelled&) {
        return 5; // explicit local Cancel, Stop, Esc or close only
    } catch (const Failure& error) {
        std::fprintf(stderr, "category=%s stage=%s\n", category(error.code), error.stage);
        return static_cast<int>(error.code);
    } catch (...) {
        std::fputs("category=error stage=share\n", stderr);
        return static_cast<int>(Exit::error);
    }
}
