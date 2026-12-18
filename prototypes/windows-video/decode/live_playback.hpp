#pragma once

#include "live_contract.hpp"
#include "received_pipe.hpp"
#include "../desktop_trace_pipe.hpp"

#include <cinttypes>
#include <fcntl.h>
#include <io.h>

namespace windows_video::decode_fixture::live {

// Preserve the supervisor's metric channel separately. Existing adapter,
// MFT and window diagnostics can continue to use printf without ever
// interleaving with metric records. This process runs exactly one mode.
class Report {
public:
    Report() {
        if (GetFileType(GetStdHandle(STD_OUTPUT_HANDLE)) != FILE_TYPE_PIPE) {
            throw Failure{"live-requires-report-pipe", Exit::usage};
        }
        output_ = _dup(_fileno(stdout));
        if (output_ < 0) {
            throw Failure{"live-report-open", Exit::error};
        }
        if (_setmode(output_, _O_BINARY) < 0 || _dup2(_fileno(stderr), _fileno(stdout)) != 0) {
            _close(output_);
            throw Failure{"live-report-redirect", Exit::error};
        }
    }

    ~Report() { _close(output_); }
    Report(const Report&) = delete;
    Report& operator=(const Report&) = delete;

    template<class... Args>
    void send(const char* format, Args... args) const {
        char line[96];
        const int length = std::snprintf(line, sizeof(line), format, args...);
        if (length <= 0 || static_cast<std::size_t>(length) >= sizeof(line) ||
            _write(output_, line, static_cast<unsigned>(length)) != length) {
            throw Failure{"live-report-write", Exit::error};
        }
    }

private:
    int output_;
};

inline std::uint64_t qpc_us() {
    LARGE_INTEGER counter{}, frequency{};
    if (!QueryPerformanceFrequency(&frequency) || frequency.QuadPart <= 0 ||
        frequency.QuadPart > 1'000'000'000'000LL ||
        !QueryPerformanceCounter(&counter) || counter.QuadPart <= 0) {
        throw Failure{"live-qpc", Exit::error};
    }
    const auto now = static_cast<std::uint64_t>(counter.QuadPart);
    const auto hz = static_cast<std::uint64_t>(frequency.QuadPart);
    const auto seconds = now / hz;
    if (seconds >= UINT64_MAX / 1'000'000) {
        throw Failure{"live-qpc-range", Exit::error};
    }
    return seconds * 1'000'000 + (now % hz) * 1'000'000 / hz;
}

template<class Presenter>
struct PlaybackFor {
    using Clock = std::chrono::steady_clock;
    explicit PlaybackFor(Source source = Source::synthetic, std::uint32_t target = pattern_bitrate)
        : deadline(Clock::now() + std::chrono::seconds(is_display(source) ? 45 : 30)),
          pipe(duration(source)), stream(source, target),
          trace(is_display(source) ? desktop_trace::supervisor_sink() : nullptr) {
        if (source == Source::synthetic_d3d11) gpu.emplace();
    }

    Clock::time_point deadline;
    Report report;
    ReceivedPipe pipe;
    Stream stream;
    Progress progress;
    desktop_trace::Recorder trace;
    std::vector<std::uint8_t> pixels;
    std::optional<Presenter> gpu;
    // Destroy the HWND before its borrowed pixels, presenter and counters.
    std::optional<PlayerWindowFor<Presenter>> window;

    void stage(ID3D11Texture2D& texture, UINT subresource) {
        if (window) window->replacing();
        gpu->stage(texture, subresource);
    }

    static void configure_dpi() {
        if (!SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) &&
            !AreDpiAwarenessContextsEqual(GetThreadDpiAwarenessContext(),
                                          DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2)) {
            throw Failure{"live-dpi-awareness", Exit::unsupported};
        }
    }

    void pump() {
        if (window) {
            window->pump();
        }
        if (Clock::now() >= deadline) {
            throw Failure{"live-timeout", Exit::error, HRESULT_FROM_WIN32(WAIT_TIMEOUT)};
        }
    }

    bool next() {
        auto read = pipe.reader(this);
        if (!is_display(stream.source_kind) || stream.count) return stream.next(read);
        // Allow for the host's fresh local confirmation. ReceivedPipe starts
        // the selected absolute and unchanged 5 s idle budgets at the first byte.
        const auto first = [&](BYTE* output, std::size_t size) {
            const auto result = read(output, size);
            if (result) deadline = pipe.deadline();
            return result;
        };
        return stream.next(first);
    }

    void present(std::uint32_t tick, std::uint64_t decoded, Clock::time_point decoded_at) {
        pump();
        // Catch up without replaying obsolete drain/backlog frames. Keep
        // verifying reference pictures and reporting all identities.
        auto result = PresentOutcome::superseded;
        std::uint64_t presented = 0;
        if (!obsolete(tick, stream.tick)) {
            if (!window) {
                window.emplace(pixels, deadline, &stream, &progress, gpu ? &*gpu : nullptr,
                               trace.enabled() ? &trace : nullptr);
            }
            result = window->present(tick, decoded_at);
            if (result == PresentOutcome::accepted) {
                presented = qpc_us();
                if (!presented || presented < decoded) {
                    throw Failure{"live-clock-regression", Exit::error};
                }
            }
        }
        const auto status = result == PresentOutcome::accepted ? Presentation::accepted :
                            result == PresentOutcome::hidden ? Presentation::hidden :
                            result == PresentOutcome::superseded ? Presentation::superseded :
                            Presentation::skipped;
        progress.verified(status, stream.ended);
        if (trace.enabled() && status != Presentation::accepted) {
            const auto reason = status == Presentation::superseded ? 1u :
                                status == Presentation::hidden ? 2u : 3u;
            trace.emit(desktop_trace::Event::withheld, tick, 0, reason);
        }
        if (gpu) {
            report.send("GPU %u %" PRIu64 " %" PRIu64 " %s\n", static_cast<unsigned>(tick),
                        decoded, presented, gpu_reason(result));
        } else {
            report.send("FRAME %u %" PRIu64 " %" PRIu64 "\n", static_cast<unsigned>(tick),
                        decoded, presented);
        }
    }

    void report_done() {
        if (gpu) {
            auto& stats = gpu->statistics;
            report.send("STATS %" PRIu64 " %zu %zu %zu %zu %" PRIu32 "\n",
                        stats.waits.p95(), stats.expired, stats.wake_limit, stats.observed,
                        stats.refresh_gaps.count, stats.refresh_gaps.p95());
        }
        report.send("DONE %zu\n", progress.decoded);
    }

    void interrupt() {
        if (window) {
            window->interrupt(); // clear and check closure before slow MFT cleanup
            window.reset();
        } else if (gpu) {
            gpu->close();
        }
    }

    void finish() {
        if (window) {
            window->finish();
            window.reset();
        }
        pump();
        std::fprintf(stderr, "live_summary units=%zu gaps=%zu bytes=%zu verified=%zu peak_pending=%zu "
                     "%s=%zu %s=%zu hidden=%zu superseded=%zu skipped=%zu\n",
                     stream.count, stream.gaps, stream.payload_bytes, progress.decoded, progress.peak,
                     gpu ? "distinct_dxgi_accepts" : "gdi_blits", progress.accepted,
                     gpu ? "pre_eos_dxgi_accepts" : "pre_eos_blits", progress.early_accepted,
                     progress.hidden, progress.superseded, progress.skipped);
        if (gpu && progress.decoded == stream.count && !progress.early_accepted) {
            // A fully verified run with no pre-drain accept may have been
            // hidden or busy throughout. It does not imply malformed media.
            throw Failure{"live-no-dxgi-submit", Exit::error};
        }
        if (!progress.complete(stream)) {
            throw ReceivedMismatch{"live-incomplete"};
        }
    }
};

using Playback = PlaybackFor<GpuPresenter>;

} // namespace windows_video::decode_fixture::live
