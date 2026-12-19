#pragma once

#include "../pattern/pattern.hpp"

#include <cstdint>
#include <optional>
#include <string_view>

namespace windows_video {

// Bound at launch on both ends. Neither an AU nor continued traffic can
// select the session budget or extend the original deadline.
enum class ShareDuration { trial, session, minutes_1, minutes_5, minutes_15, minutes_60 };

constexpr std::uint32_t duration_seconds(ShareDuration duration) {
    switch (duration) {
    case ShareDuration::trial: return 15;
    case ShareDuration::session: return 65 * 60;
    case ShareDuration::minutes_1: return 60;
    case ShareDuration::minutes_5: return 5 * 60;
    case ShareDuration::minutes_15: return 15 * 60;
    case ShareDuration::minutes_60: return 60 * 60;
    }
    return 0;
}
constexpr bool extended(ShareDuration duration) { return duration != ShareDuration::trial; }

// Explicit overrides use canonical decimal Mbps. Omitting the option is
// the only way to request a profile's original bitrate.
constexpr std::optional<std::uint32_t> display_bitrate(std::string_view token) {
    if (token == "120") return 120'000'000;
    if (token == "240") return 240'000'000;
    return std::nullopt;
}

constexpr bool valid_display_bitrate(std::uint32_t bps) {
    return bps == pattern_bitrate || bps == 120'000'000 || bps == 240'000'000;
}

inline constexpr std::uint32_t session_seconds = 65 * 60;
inline constexpr std::uint32_t session_ticks = session_seconds * pattern_rate;
inline constexpr std::uint32_t session_budget_seconds = session_seconds + 15;
static_assert(session_ticks == (pattern_rate == 120 ? 468'000 : 234'000));

// Drain grace never extends the span of image acquisitions. Compare by
// subtraction to keep absolute QPC microseconds safe near the upper limit.
constexpr bool within_session_span(std::uint64_t first_us, std::uint64_t current_us,
                                   ShareDuration duration = ShareDuration::session) {
    return current_us >= first_us && current_us - first_us <= duration_seconds(duration) * 1'000'000ULL;
}

} // namespace windows_video
