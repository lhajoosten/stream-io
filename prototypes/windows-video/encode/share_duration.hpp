#pragma once

#include "../pattern/pattern.hpp"

#include <cstdint>

namespace windows_video {

// Bound at launch on both ends. Neither an AU nor continued traffic can
// select the session budget or extend the original deadline.
enum class ShareDuration { trial, session };

inline constexpr std::uint32_t session_seconds = 65 * 60;
inline constexpr std::uint32_t session_ticks = session_seconds * pattern_rate;
inline constexpr std::uint32_t session_budget_seconds = session_seconds + 15;
static_assert(session_ticks == (pattern_rate == 120 ? 468'000 : 234'000));

// Drain grace never extends the span of image acquisitions. Compare by
// subtraction to keep absolute QPC microseconds safe near the upper limit.
constexpr bool within_session_span(std::uint64_t first_us, std::uint64_t current_us) {
    return current_us >= first_us && current_us - first_us <= session_seconds * 1'000'000ULL;
}

} // namespace windows_video
