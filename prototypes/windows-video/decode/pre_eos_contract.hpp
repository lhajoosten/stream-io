#pragma once

#include "../fixture_index.hpp"

#include <array>
#include <stdexcept>

namespace windows_video::decode_fixture {

inline constexpr std::size_t pre_eos_frame_count = 60;
inline constexpr std::uint64_t pre_eos_end_pts = 10'000'000;

// Bytes have already passed canonical v1 parsing and trusted hash checks.
inline void require_pre_eos_index(const Fixture& fixture) {
    if (fixture.run_id != "synthetic-60" || fixture.stream_epoch != 0 ||
        fixture.qpc_frequency != 60 || fixture.pattern_start_qpc != 1 ||
        fixture.frames.size() != pre_eos_frame_count) {
        throw std::runtime_error("unexpected synthetic pre-EOS fixture identity");
    }
    for (std::size_t i = 0; i < fixture.frames.size(); ++i) {
        const auto& frame = fixture.frames[i];
        const auto id = static_cast<std::uint64_t>(i) + 1;
        const auto pts = (id - 1) * pre_eos_end_pts / pre_eos_frame_count;
        if (frame.id != id || frame.acquire_start_qpc != id ||
            frame.acquire_return_qpc != id || frame.source_update_qpc != id ||
            frame.pts_100ns != pts) {
            throw std::runtime_error("unexpected synthetic pre-EOS frame metadata");
        }
    }
}

enum class ReplayResult { incomplete, drain_only, pre_eos_output };

// Records an output only after the caller validates PTS and the decoded surface.
class ReplayProgress {
public:
    explicit ReplayProgress(std::size_t expected) : expected_(expected) {
        if (expected == 0 || expected > seen_.size()) {
            throw std::logic_error("invalid bounded replay size");
        }
    }

    void submitted_one() {
        if (draining_ || submitted_ == expected_) {
            throw std::logic_error("unexpected input submission");
        }
        ++submitted_;
    }

    bool eligible(std::size_t index) const {
        return index < submitted_ && !seen_[index];
    }

    void verified_one(std::size_t index) {
        if (!eligible(index)) {
            throw std::logic_error("output identity is unsubmitted or already verified");
        }
        seen_[index] = true;
        ++verified_;
        if (!draining_) {
            if (early_ == 0) {
                first_early_after_inputs_ = submitted_;
            }
            ++early_;
        }
    }

    // Invoke immediately before the first EOS or drain command.
    void begin_drain() {
        if (draining_ || submitted_ != expected_) {
            throw std::logic_error("invalid replay phase transition");
        }
        draining_ = true;
    }

    std::size_t submitted() const { return submitted_; }
    std::size_t verified() const { return verified_; }
    std::size_t early() const { return early_; }
    std::size_t first_early_after_inputs() const { return first_early_after_inputs_; }
    bool draining() const { return draining_; }

    ReplayResult result() const {
        if (!draining_ || verified_ != expected_) {
            return ReplayResult::incomplete;
        }
        return early_ ? ReplayResult::pre_eos_output : ReplayResult::drain_only;
    }

private:
    const std::size_t expected_;
    std::array<bool, pre_eos_frame_count> seen_{};
    std::size_t submitted_ = 0;
    std::size_t verified_ = 0;
    std::size_t early_ = 0;
    std::size_t first_early_after_inputs_ = 0;
    bool draining_ = false;
};

} // namespace windows_video::decode_fixture
