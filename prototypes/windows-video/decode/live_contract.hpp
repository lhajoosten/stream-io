#pragma once

#include "live_h264.hpp"
#include "received_contract.hpp"

#include <algorithm>
#include <optional>
#include <vector>

namespace windows_video::decode_fixture::live {

// Only the explicit local launch selects a shared display. Wire data cannot
// relax the synthetic color and counter checks.
enum class Source { synthetic, synthetic_d3d11, display, display_session };
enum class Presentation { accepted, hidden, superseded, skipped };

constexpr std::optional<Source> parse_source(std::string_view command) {
#ifndef STREAM_IO_DESKTOP_1440
    if (command == "--live-synthetic") return Source::synthetic;
    if (command == "--live-synthetic-d3d11") return Source::synthetic_d3d11;
#endif
#ifndef STREAM_IO_SYNTHETIC_KIT
    if (command == "--live-display") return Source::display;
    if (command == "--live-display-session") return Source::display_session;
#endif
    return std::nullopt;
}

constexpr bool is_display(Source source) {
#ifdef STREAM_IO_SYNTHETIC_KIT
    (void)source;
    return false;
#else
    return source == Source::display || source == Source::display_session;
#endif
}

constexpr ShareDuration duration(Source source) {
    return is_display(source) && source == Source::display_session
        ? ShareDuration::session : ShareDuration::trial;
}

constexpr const wchar_t* window_title(Source source) {
    if (source == Source::synthetic_d3d11) return L"Stream I/O synthetic player (D3D11)";
    if (!is_display(source)) return L"Stream I/O synthetic player";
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
    explicit Stream(Source mode = Source::synthetic) : source_kind(mode) {}
    const Source source_kind;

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
        const auto limit = duration(source_kind) == ShareDuration::session ? session_ticks : tick_limit;
        if (ended || std::memcmp(header.data(), "SIO1", 4) != 0 ||
            id >= limit || (count ? id <= tick : id != 0)) {
            throw ReceivedMismatch{"live-sequence"};
        }
        received_exact(read, header.data() + 8, header.size() - 8);
        const auto rate = static_cast<std::uint32_t>(received_be(header.data() + 8, 4));
        const auto start = received_be(header.data() + 12, 8);
        const auto finish = received_be(header.data() + 20, 8);
        const auto size = received_be(header.data() + 28, 4);
        if (!preset(rate) || (is_display(source_kind) && rate != pattern_bitrate) ||
            finish < start || !size || size > byte_limit ||
            (count && duration(source_kind) == ShareDuration::session &&
             !within_session_span(first_source, start)) ||
            (count && (rate != bitrate || start < source || finish < encoded))) {
            throw ReceivedMismatch{"live-header"};
        }
        bytes.resize(static_cast<std::size_t>(size));
        received_exact(read, bytes.data(), bytes.size());
        AnnexBMarkers markers;
        if (!check_picture({reinterpret_cast<const char*>(bytes.data()), bytes.size()},
                           !count, markers)) {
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
