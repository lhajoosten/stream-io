#pragma once

#include "live_h264.hpp"
#include "received_contract.hpp"

#include <algorithm>
#include <optional>
#include <vector>

namespace windows_video::decode_fixture::live {

// Only the explicit local launch selects a shared display. Wire data cannot
// relax the synthetic color and counter checks.
enum class Source { synthetic, synthetic_d3d11, display, display_session, display_1m, display_5m, display_15m, display_60m };
enum class Presentation { accepted, hidden, superseded, skipped };

constexpr std::optional<Source> parse_source(std::string_view command) {
#ifndef STREAM_IO_DESKTOP_1440
    if (command == "--live-synthetic") return Source::synthetic;
    if (command == "--live-synthetic-d3d11") return Source::synthetic_d3d11;
#endif
#ifndef STREAM_IO_SYNTHETIC_KIT
    if (command == "--live-display") return Source::display;
    if (command == "--live-display-session") return Source::display_session;
    if (command == "--live-display-1m") return Source::display_1m;
    if (command == "--live-display-5m") return Source::display_5m;
    if (command == "--live-display-15m") return Source::display_15m;
    if (command == "--live-display-60m") return Source::display_60m;
#endif
    return std::nullopt;
}

constexpr bool is_display(Source source) {
#ifdef STREAM_IO_SYNTHETIC_KIT
    (void)source;
    return false;
#else
    return source == Source::display || source == Source::display_session ||
           source == Source::display_1m || source == Source::display_5m ||
           source == Source::display_15m || source == Source::display_60m;
#endif
}

struct Launch {
    Source source;
    std::uint32_t target_bitrate;
};

// Adapter parsing is shared with the other decoder commands in main.
// Extra arguments are permitted only on the two explicit display commands.
inline std::optional<Launch> parse_launch(int argc, const char* const* argv) {
    if (argc != 3 && argc != 5) return std::nullopt;
    const auto source = parse_source(argv[1]);
    if (!source) return std::nullopt;
    if (argc == 3) return Launch{*source, pattern_bitrate};
    if (!is_display(*source) || std::string_view(argv[3]) != "--mbps") return std::nullopt;
    const auto rate = display_bitrate(argv[4]);
    if (!rate) return std::nullopt;
    return Launch{*source, *rate};
}

constexpr ShareDuration duration(Source source) {
    if (!is_display(source)) return ShareDuration::trial;
    switch (source) {
    case Source::display_session: return ShareDuration::session;
    case Source::display_1m: return ShareDuration::minutes_1;
    case Source::display_5m: return ShareDuration::minutes_5;
    case Source::display_15m: return ShareDuration::minutes_15;
    case Source::display_60m: return ShareDuration::minutes_60;
    default: return ShareDuration::trial;
    }
}

constexpr const wchar_t* window_title(Source source) {
    if (source == Source::synthetic_d3d11) return L"Stream I/O synthetic player (D3D11)";
    if (!is_display(source)) return L"Stream I/O synthetic player";
#ifdef STREAM_IO_DESKTOP_120
#define STREAM_IO_DISPLAY_TITLE L"Stream I/O shared display (experimental 120 fps requested, "
#elif defined(STREAM_IO_DESKTOP_1440)
#define STREAM_IO_DISPLAY_TITLE L"Stream I/O shared display (experimental 1440p, "
#else
#define STREAM_IO_DISPLAY_TITLE L"Stream I/O shared display ("
#endif
    switch (duration(source)) {
    case ShareDuration::minutes_1: return STREAM_IO_DISPLAY_TITLE L"up to 1 minute)";
    case ShareDuration::minutes_5: return STREAM_IO_DISPLAY_TITLE L"up to 5 minutes)";
    case ShareDuration::minutes_15: return STREAM_IO_DISPLAY_TITLE L"up to 15 minutes)";
    case ShareDuration::minutes_60: return STREAM_IO_DISPLAY_TITLE L"up to 60 minutes)";
    default: break;
    }
#undef STREAM_IO_DISPLAY_TITLE
#ifdef STREAM_IO_DESKTOP_120
    return duration(source) == ShareDuration::session
        ? L"Stream I/O shared display (experimental 120 fps requested, up to 65 minutes)"
        : L"Stream I/O shared display (experimental 120 fps requested)";
#elif defined(STREAM_IO_DESKTOP_1440)
    return duration(source) == ShareDuration::session
        ? L"Stream I/O shared display (experimental 1440p, up to 65 minutes)"
        : L"Stream I/O shared display (experimental 1440p)";
#else
    return duration(source) == ShareDuration::session
        ? L"Stream I/O shared display (up to 65 minutes)" : L"Stream I/O shared display";
#endif
}

constexpr std::size_t tick_limit = 15 * pattern_rate;
constexpr std::size_t byte_limit = 1u << 20;
constexpr std::size_t pending_limit = 16;

// A newer submission more than 100 ms ahead supersedes the older picture.
// Both IDs have already passed the selected source-tick bound.
constexpr bool obsolete(std::uint32_t tick, std::uint32_t latest) {
    return latest > tick + pattern_rate / 10;
}

constexpr const wchar_t* preset(std::uint32_t rate) {
#ifdef STREAM_IO_DESKTOP_120
    return rate == pattern_bitrate ? L"120 fps requested" : nullptr;
#else
    switch (rate) {
    case 5'000'000: return L"Low Latency";
    case 8'000'000: return L"Balanced";
    case 12'000'000: return L"High Quality";
    default: return nullptr;
    }
#endif
}

// One reusable compressed AU. Nothing in this layer accepts a file name or
// network address. The supervisor owns authentication and session lifetime.
struct Stream {
    explicit Stream(Source mode = Source::synthetic, std::uint32_t target = pattern_bitrate)
        : source_kind(mode), target_bitrate(target) {}
    const Source source_kind;
    const std::uint32_t target_bitrate;

    bool override_bitrate() const {
        return is_display(source_kind) && target_bitrate != pattern_bitrate;
    }

    const wchar_t* accepted_preset(std::uint32_t rate) const {
        if (is_display(source_kind)) {
            if (!valid_display_bitrate(rate) || rate != target_bitrate) return nullptr;
            if (override_bitrate()) {
                return pattern_rate == 120 ? L"120 fps requested" : L"60 fps requested";
            }
        }
        return preset(rate);
    }

    std::vector<std::uint8_t> bytes;
    std::uint32_t tick = 0;
    std::uint32_t bitrate = 0;
    std::uint64_t first_source = 0;
    std::uint64_t source = 0;
    std::uint64_t encoded = 0;
    std::size_t count = 0;
    std::size_t refreshes = 0;
    std::size_t gaps = 0;
    std::size_t payload_bytes = 0;
    bool idr = false;
    bool ended = false;

    template<class Read>
    bool next(Read& read) {
        std::array<std::uint8_t, 32> header;
        received_exact(read, header.data(), 8);
        const auto id = static_cast<std::uint32_t>(received_be(header.data() + 4, 4));
        if (std::memcmp(header.data(), "END1", 4) == 0) {
            std::uint8_t extra;
            if (ended || !count || id != count || read(&extra, 1)) {
                throw ReceivedMismatch{"live-end"};
            }
            ended = true;
            return false;
        }
        const auto limit = extended(duration(source_kind)) ? duration_seconds(duration(source_kind)) * pattern_rate : tick_limit;
        if (ended || std::memcmp(header.data(), "SIO1", 4) != 0 ||
            id >= limit || (count ? id <= tick : id != 0)) {
            throw ReceivedMismatch{"live-sequence"};
        }
        received_exact(read, header.data() + 8, header.size() - 8);
        const auto rate = static_cast<std::uint32_t>(received_be(header.data() + 8, 4));
        const auto start = received_be(header.data() + 12, 8);
        const auto finish = received_be(header.data() + 20, 8);
        const auto size = received_be(header.data() + 28, 4);
        if (!accepted_preset(rate) ||
            finish < start || !size || size > byte_limit ||
            (count && extended(duration(source_kind)) &&
             !within_session_span(first_source, start, duration(source_kind))) ||
            (count && (rate != bitrate || start < source || finish < encoded))) {
            throw ReceivedMismatch{"live-header"};
        }
        bytes.resize(static_cast<std::size_t>(size));
        received_exact(read, bytes.data(), bytes.size());
        AnnexBMarkers markers;
        if (!check_picture({reinterpret_cast<const char*>(bytes.data()), bytes.size()},
                           !count, markers, override_bitrate())) {
            throw ReceivedMismatch{"live-h264"};
        }
        idr = markers.idr;
        tick = id;
        bitrate = rate;
        if (!count) first_source = start;
        // A refresh has a new picture tick but keeps the acquisition stamp.
        if (is_display(source_kind) && count && start == source) ++refreshes;
        source = start;
        encoded = finish;
        gaps = tick - count;
        ++count;
        payload_bytes += bytes.size();
        return true;
    }
};

// A source tick is a nominal frame interval. Keep the synthetic fixture
// clock independent, and calculate both sample endpoints without drift.
constexpr std::uint64_t pts_100ns(std::uint32_t tick) {
    return tick * 10'000'000ULL / pattern_rate;
}

// The decoder may retain references to submitted samples, so fail closed
// before unbounded accumulation. Never skip a reference picture on input.
struct Progress {
    std::array<std::uint32_t, pending_limit> ticks{};
    std::size_t submitted = 0;
    std::size_t decoded = 0;
    std::size_t skipped = 0;
    std::size_t accepted = 0;
    std::size_t early_accepted = 0;
    std::size_t hidden = 0;
    std::size_t superseded = 0;
    std::size_t peak = 0;

    void submit(std::uint32_t tick) {
        if (submitted - decoded >= ticks.size()) {
            throw ReceivedMismatch{"live-pending-limit"};
        }
        ticks[submitted++ % ticks.size()] = tick;
        peak = std::max(peak, submitted - decoded);
    }

    std::uint32_t expected(std::int64_t pts) const {
        const auto tick = ticks[decoded % ticks.size()];
        if (decoded == submitted || pts < 0 || static_cast<std::uint64_t>(pts) != pts_100ns(tick)) {
            throw ReceivedMismatch{"live-output-identity"};
        }
        return tick;
    }

    void verified(Presentation result, bool draining) {
        if (decoded >= submitted) {
            throw ReceivedMismatch{"live-unexpected-output"};
        }
        ++decoded;
        if (result == Presentation::accepted) {
            ++accepted;
            if (!draining) {
                ++early_accepted;
            }
        } else if (result == Presentation::skipped) {
            ++skipped;
        } else if (result == Presentation::superseded) {
            ++superseded;
        } else {
            ++hidden;
        }
    }

    bool complete(const Stream& stream) const {
        return stream.ended && stream.count == submitted && submitted == decoded && early_accepted;
    }
};

} // namespace windows_video::decode_fixture::live
