#pragma once

#include "display_policy.hpp"

#include <atomic>
#include <cstdio>
#include <string>
#include <utility>

namespace windows_video::display::share {

inline constexpr std::uint32_t inventory_limit = 16;
inline constexpr std::size_t inventory_line_limit = 80;

inline std::optional<std::uint32_t> parse_inventory(int argc, const char* const* argv) {
    std::uint32_t adapter = 0;
    if (argc != 3 || std::string_view(argv[1]) != "--list-share-displays" ||
        !canonical_index(argv[2], adapter) || adapter >= inventory_limit) return std::nullopt;
    return adapter;
}

inline std::string display_label(std::wstring_view local) {
    constexpr std::wstring_view prefix = LR"(\\.\)";
    if (local.substr(0, prefix.size()) != prefix) return {};
    std::string label;
    for (const auto c : local.substr(prefix.size())) {
        if (static_cast<unsigned>(c) > 127) return {};
        label.push_back(static_cast<char>(c));
    }
    return host_routing::valid_display(label) ? label : std::string{};
}

inline std::string inventory_line(const Selection& selection, FrameSize size) {
    const auto& expected = selection.expected;
    const auto label = selection.display;
    if (!host_routing::valid_display(label) || selection.output >= inventory_limit ||
        !expected.device || expected.device > 0xffff || !(expected.luid.high || expected.luid.low)) {
        throw std::runtime_error("invalid display metadata");
    }
    char line[inventory_line_limit + 1]{};
    const auto count = std::snprintf(line, sizeof(line), "%.*s %u 0x%04X %08X:%08X %u %u\n",
        static_cast<int>(label.size()), label.data(), selection.output, expected.device,
        expected.luid.high, expected.luid.low, size.width, size.height);
    if (count <= 0 || static_cast<std::size_t>(count) > inventory_line_limit) {
        throw std::runtime_error("invalid display record");
    }
    return {line, static_cast<std::size_t>(count)};
}

struct Request {
    Selection selection;
    ShareDuration duration;
    EncodePreset preset;
};

inline std::optional<Request> parse(int argc, const char* const* argv) {
    auto preset = share_preset;
    if (argc == 9) {
        if (std::string_view(argv[7]) != "--mbps") return std::nullopt;
        const auto bitrate = display_bitrate(argv[8]);
        if (!bitrate) return std::nullopt;
        preset = {"Desktop override", *bitrate};
        argc -= 2;
    }
    if (const auto once = parse_selection(argc, argv, "--share-display-once")) {
        return Request{*once, ShareDuration::trial, preset};
    }
    if (const auto session = parse_selection(argc, argv, "--share-display-session")) {
        return Request{*session, ShareDuration::session, preset};
    }
    for (const auto& option : {std::pair{"--share-display-1m", ShareDuration::minutes_1},
                               std::pair{"--share-display-5m", ShareDuration::minutes_5},
                               std::pair{"--share-display-15m", ShareDuration::minutes_15},
                               std::pair{"--share-display-60m", ShareDuration::minutes_60}}) {
        if (const auto selection = parse_selection(argc, argv, option.first))
            return Request{*selection, option.second, preset};
    }
    return std::nullopt;
}

inline constexpr const wchar_t* duration_label(ShareDuration duration) {
    switch (duration) {
    case ShareDuration::trial: return L"up to 15 seconds";
    case ShareDuration::session: return L"up to 65 minutes";
    case ShareDuration::minutes_1: return L"up to 1 minute";
    case ShareDuration::minutes_5: return L"up to 5 minutes";
    case ShareDuration::minutes_15: return L"up to 15 minutes";
    case ShareDuration::minutes_60: return L"up to 60 minutes";
    }
    return L"invalid duration";
}

// The trusted local supervisor checks the complete paired certificate over
// mutual TLS. This hint is for the owner's comparison only, never a credential.
inline constexpr std::size_t greeting_size = 6 + 16 + 1;
inline std::string_view peer_hint(std::string_view greeting,
                                  ShareDuration duration = ShareDuration::trial) {
    if (duration != ShareDuration::trial && duration != ShareDuration::session) {
        const char profile = pattern_rate == 120
            ? (pattern_height == 1440 ? 'C' : pattern_height == 1600 ? 'D' : 'E')
            : (pattern_height == 1440 ? 'B' : 'A');
        const auto minutes = duration_seconds(duration) / 60;
        const char marker[] = {'M', profile, char('0' + minutes / 100),
                               char('0' + minutes / 10 % 10), char('0' + minutes % 10), ' '};
        if (greeting.size() != greeting_size || greeting.substr(0, 6) != std::string_view(marker, 6) ||
            greeting.back() != '\n') return {};
        const auto hint = greeting.substr(6, 16);
        return hint.find_first_not_of("0123456789ABCDEF") == hint.npos ? hint : std::string_view{};
    }
#ifdef STREAM_IO_DESKTOP_120
    auto marker = duration == ShareDuration::session
        ? (pattern_height == 1440 ? "H1465 " : pattern_height == 1600 ? "H1665 " : "H1865 ")
        : (pattern_height == 1440 ? "H1415 " : pattern_height == 1600 ? "H1615 " : "H1815 ");
#elif defined(STREAM_IO_DESKTOP_1440)
    auto marker = duration == ShareDuration::session ? "QHD65 " : "QHD15 ";
#else
    auto marker = duration == ShareDuration::session ? "PLAY1 " : "VIEW1 ";
#endif
#if defined(STREAM_IO_DESKTOP_120) && STREAM_IO_DESKTOP_120 == 1440
    if (duration == ShareDuration::trial && greeting.substr(0, 6) == "T1415 ") marker = "T1415 ";
#endif
    if (greeting.size() != greeting_size || greeting.substr(0, 6) != marker ||
        greeting.back() != '\n') return {};
    const auto hint = greeting.substr(6, 16);
    return hint.find_first_not_of("0123456789ABCDEF") == hint.npos ? hint : std::string_view{};
}

enum class State { waiting, sharing, cancelled, failed };

// The window thread alone publishes decisions. The encoder reads the state
// atomically, including while a frame is being written in several chunks.
// A stopped or expired prompt can never restart this process.
class Consent {
public:
    explicit Consent(std::uint64_t started, ShareDuration duration = ShareDuration::trial)
        : started_(started), duration_(duration) {}

    ShareDuration duration() const { return duration_; }

    State status(std::uint64_t now) const {
        const auto state = state_.load();
        if (state == State::waiting && now - started_ >= 30'000) return State::failed;
        const auto limit = extended(duration_) ? duration_seconds(duration_) + 15 : 25u;
        if (state == State::sharing && now >= approved_ && now - approved_ >= 1000ULL * limit) {
            return State::failed;
        }
        return state;
    }

    void approve(std::uint64_t now) {
        if (status(now) != State::waiting) {
            fail();
            return;
        }
        approved_ = now;
        state_ = State::sharing;
    }

    void cancel() { state_ = State::cancelled; }
    void fail() {
        if (state_ != State::cancelled) state_ = State::failed;
    }

private:
    const std::uint64_t started_;
    const ShareDuration duration_;
    std::uint64_t approved_ = 0; // written once, before publishing sharing
    std::atomic<State> state_{State::waiting};
};

} // namespace windows_video::display::share
