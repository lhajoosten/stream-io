#pragma once

#include <chrono>
#include <cstdint>
#include <string_view>

namespace present_reference {

using PreviewClock = std::chrono::steady_clock;
constexpr auto preview_preparation_budget = std::chrono::seconds(12);

inline bool valid_duration(std::uint32_t value) { return value >= 100 && value <= 5000; }

template <class Char>
bool parse_duration(std::basic_string_view<Char> text, std::uint32_t& value) {
    if (text.empty() || text.size() > 4 || text.front() == '0') {
        return false;
    }
    std::uint32_t candidate = 0;
    for (const auto digit : text) {
        if (digit < '0' || digit > '9') {
            return false;
        }
        candidate = candidate * 10 + static_cast<std::uint32_t>(digit - '0');
    }
    if (!valid_duration(candidate)) {
        return false;
    }
    value = candidate;
    return true;
}

inline bool preparation_open(PreviewClock::time_point now, PreviewClock::time_point deadline) {
    return now < deadline;
}

} // namespace present_reference
