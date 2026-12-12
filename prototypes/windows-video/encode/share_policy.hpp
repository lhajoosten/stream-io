#pragma once

#include "display_policy.hpp"

#include <atomic>

namespace windows_video::display::share {

inline std::optional<Selection> parse(int argc, const char* const* argv) {
    return parse_selection(argc, argv, "--share-display-once");
}

// The trusted local supervisor checks the complete paired certificate over
// mutual TLS. This hint is for the owner's comparison only, never a credential.
inline constexpr std::size_t greeting_size = 6 + 16 + 1;
inline std::string_view peer_hint(std::string_view greeting) {
    if (greeting.size() != greeting_size || greeting.substr(0, 6) != "VIEW1 " ||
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
    explicit Consent(std::uint64_t started) : started_(started) {}

    State status(std::uint64_t now) const {
        const auto state = state_.load();
        if (state == State::waiting && now - started_ >= 30'000) return State::failed;
        if (state == State::sharing && now >= approved_ && now - approved_ >= 25'000) return State::failed;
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
    std::uint64_t approved_ = 0; // written once, before publishing sharing
    std::atomic<State> state_{State::waiting};
};

} // namespace windows_video::display::share
