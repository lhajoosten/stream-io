#pragma once

#include "live_contract.hpp"
#include "received_pipe.hpp"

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

struct Playback {
    using Clock = std::chrono::steady_clock;
    explicit Playback(Source source = Source::synthetic)
        : deadline(Clock::now() + std::chrono::seconds(is_display(source) ? 45 : 30)),
          pipe(duration(source)), stream(source) {}

    Clock::time_point deadline;
    Report report;
    ReceivedPipe pipe;
    Stream stream;
    Progress progress;
    std::vector<std::uint8_t> pixels;
    std::optional<PlayerWindow> window; // destroyed before its borrowed pixels and counters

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
        bool stale = obsolete(tick, stream.tick);
        std::uint64_t paint = 0;
        if (!stale) {
            if (!window) {
                window.emplace(pixels, deadline, &stream, &progress);
            }
            const auto result = window->present(tick, decoded_at);
            stale = result == Presentation::superseded;
            if (result == Presentation::painted) {
                paint = qpc_us();
                if (paint < decoded) {
                    throw Failure{"live-clock-regression", Exit::error};
                }
            }
        }
        progress.verified(paint != 0, stale, stream.ended);
        report.send("FRAME %u %" PRIu64 " %" PRIu64 "\n", static_cast<unsigned>(tick),
                    decoded, paint);
    }

    void interrupt() {
        if (window) {
            window->interrupt(); // clear and check closure before slow MFT cleanup
            window.reset();
        }
    }

    void finish() {
        if (window) {
            window->finish();
            window.reset();
        }
        pump();
        std::fprintf(stderr, "live_summary units=%zu gaps=%zu bytes=%zu verified=%zu peak_pending=%zu "
                     "gdi_blits=%zu pre_eos_blits=%zu hidden=%zu superseded=%zu\n",
                     stream.count, stream.gaps, stream.payload_bytes, progress.decoded, progress.peak,
                     progress.paints, progress.early_paints, progress.hidden, progress.superseded);
        if (!progress.complete(stream)) {
            throw ReceivedMismatch{"live-incomplete"};
        }
    }
};

} // namespace windows_video::decode_fixture::live
