#define WIN32_LEAN_AND_MEAN
#define NOMINMAX
#include "display_capture.hpp"
#include "live_pipe.hpp"
#include "share_owner.hpp"
#include "../desktop_trace_pipe.hpp"

namespace {

using namespace windows_video;
using namespace windows_video::display;
using namespace windows_video::encoder;

class ShareSource final : public DisplayCapture<share::Owner, Purpose::share> {
    using Base = DisplayCapture<share::Owner, Purpose::share>;
public:
    ShareSource(const VideoDevice& graphics, const share::Owner& owner, const Route& route,
                live::Pipe& pipe)
        : DisplayCapture(graphics, owner, route), owner_control_(owner), pipe_(pipe) {}

    const char* mode() const { return "share-display"; }
    std::string* payload() { return &payload_; }

    desktop_trace::Recorder trace{desktop_trace::supervisor_sink()};

    std::optional<std::uint64_t> poll(const sustained::Progress& progress, std::uint64_t now,
                                      std::uint64_t epoch) {
        if (!trace.enabled()) return Base::poll(progress, now, epoch);
        const auto start = Clock::now();
        const auto due = Base::poll(progress, now, epoch);
        if (due) {
            poll_start_ = start;
            poll_end_ = Clock::now();
        }
        return due;
    }

    ComPtr<ID3D11Texture2D> texture(UINT tick) {
        if (!trace.enabled()) return Base::texture(tick);
        // The successful poll includes DXGI checks and GPU copy submission.
        // Conversion covers CPU submission, not completion of GPU work.
        trace.acquired(tick, source_qpc(), rejected_updates(), poll_start_, poll_end_);
        const auto start = Clock::now();
        auto output = Base::texture(tick);
        trace.interval(desktop_trace::Event::scale, tick, start, Clock::now());
        return output;
    }

    void frame(UINT tick, std::uint64_t source, std::uint64_t encoded, DWORD bytes,
               const PollTimer& timer) {
        if (trace.enabled()) trace.output(true, tick, Clock::now());
        verify(); // revalidate route after hardware encode, including drain
        if (payload_.size() != bytes) throw Failure{"share-length", Exit::mismatch};
        pipe_.frame(tick, source, encoded, payload_, [&] { timer.wait(); },
                    [&] { owner_control_.verify(); });
        payload_.clear();
    }

private:
    Clock::time_point poll_start_{}, poll_end_{};
    const share::Owner& owner_control_;
    live::Pipe& pipe_;
    std::string payload_; // one bounded, validated access unit
};

ComPtr<IDXGIFactory1> local_factory() {
    share::require_interactive_desktop();
    if (!SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2)) {
        throw Failure{"share-dpi-awareness", Exit::unsupported};
    }
    ComPtr<IDXGIFactory1> factory;
    check(CreateDXGIFactory1(IID_PPV_ARGS(factory.GetAddressOf())), "share-factory");
    return factory;
}

#ifndef STREAM_IO_DESKTOP_1440
// Metadata only. Collect the bounded response before writing to the local
// supervisor. A snapshot grants no permission and no object survives listing.
void list_displays(std::uint32_t index) {
    const auto pipe = GetStdHandle(STD_OUTPUT_HANDLE);
    if (!pipe || pipe == INVALID_HANDLE_VALUE || GetFileType(pipe) != FILE_TYPE_PIPE) {
        throw Failure{"inventory-pipe", Exit::usage};
    }
    const auto factory = local_factory();
    ComPtr<IDXGIAdapter1> adapter;
    check(factory->EnumAdapters1(index, adapter.GetAddressOf()), "inventory-adapter");
    DXGI_ADAPTER_DESC1 desc{};
    check(adapter->GetDesc1(&desc), "inventory-adapter-desc");
    const auto actual = adapter_identity(desc);
    const host_routing::Expected expected{actual.device, actual.luid};
    if (host_routing::adapter_rejection(actual, expected)) return;

    std::string records;
    for (std::uint32_t i = 0; i < share::inventory_limit; ++i) {
        ComPtr<IDXGIOutput> output;
        const auto result = adapter->EnumOutputs(i, output.GetAddressOf());
        if (result == DXGI_ERROR_NOT_FOUND) break;
        check(result, "inventory-output");
        ComPtr<IDXGIOutput6> current;
        check(output.As(&current), "inventory-output6");
        DXGI_OUTPUT_DESC1 screen{};
        check(current->GetDesc1(&screen), "inventory-output-desc");
        const auto label = share::display_label(local_name(screen.DeviceName));
        const auto bounds = identity(screen);
        const Selection selection{index, i, expected, label};
        if (reject_output(selection, screen.AttachedToDesktop != FALSE, factory->IsCurrent() != FALSE,
                          upright_sdr(screen), local_name(screen.DeviceName), bounds, bounds,
                          Purpose::share) || !physical_path(selection)) continue;
        verify_monitor(screen);
        records += share::inventory_line(selection, source_size(bounds, Purpose::share).value());
    }
    share::require_interactive_desktop();
    if (!factory->IsCurrent()) throw Failure{"inventory-topology", Exit::unsupported};
    DWORD written = 0;
    if (!records.empty() &&
        (!WriteFile(pipe, records.data(), static_cast<DWORD>(records.size()), &written, nullptr) ||
         written != records.size())) {
        throw Failure{"inventory-write", Exit::error};
    }
}

#endif

void trial(const share::Request& request) {
    const auto& selection = request.selection;
    const share::Supervisor supervisor(request.duration);
    live::Pipe pipe(request.preset, request.duration);
    const auto factory = local_factory();
    const Route route(*factory.Get(), selection, Purpose::share);
    route.verify();
    const share::Owner owner(request, route.monitor(), route.size(), supervisor);
    owner.wait();
    route.verify();
    owner.verify();
    run(route.selected(), true, request.preset, [&](auto& transform, auto& events, Streams streams,
                                                 const VideoDevice& graphics, auto& inputs) {
        owner.verify();
        route.verify();
        ShareSource source(graphics, owner, route, pipe);
        encode_paced(transform, events, streams, graphics, inputs, source, request.duration,
                     source.trace.enabled() ? &source.trace : nullptr);
    });
    route.verify();
    pipe.finish([&] { owner.verify(); }); // only after successful drain and shutdown
}

} // namespace

int main(int argc, char** argv) {
#ifndef STREAM_IO_DESKTOP_1440
    if (const auto adapter = share::parse_inventory(argc, argv)) {
        try {
            list_displays(*adapter);
            return 0;
        } catch (const Failure& error) {
            return static_cast<int>(error.code);
        } catch (...) {
            return static_cast<int>(Exit::error);
        }
    }
#endif
    const auto request = share::parse(argc, argv);
    if (!request) {
#ifdef STREAM_IO_DESKTOP_120
#define STREAM_IO_SHARE_NAME(height) "video-share-" #height "-120.exe"
#define STREAM_IO_SHARE_EXE(height) STREAM_IO_SHARE_NAME(height)
        std::fputs("usage: " STREAM_IO_SHARE_EXE(STREAM_IO_DESKTOP_120)
                   " --share-display-once|--share-display-session "
#elif defined(STREAM_IO_DESKTOP_1440)
        std::fputs("usage: video-share-1440.exe --share-display-once|--share-display-session "
#else
        std::fputs("usage: video-share --list-share-displays <adapter> (supervisor pipe)\n"
                   "       video-share --share-display-once|--share-display-session "
#endif
                   "[or --share-display-1m|--share-display-5m|--share-display-15m|--share-display-60m] <adapter> <output> "
                   "<0xDEVICE> <HIGH8:LOW8> <DISPLAYn> [--mbps 120|240] (approved supervisor only)\n", stderr);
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
