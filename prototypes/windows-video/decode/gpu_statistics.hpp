#pragma once

#include "gpu_pacing.hpp"
#include "live_contract.hpp"

#include <array>

namespace windows_video::decode_fixture {

// Fixed storage for the synthetic trial. No allocation in the paint path
// and no retained frame, surface or swap-chain references.
template<class T>
struct TrialSamples {
    std::array<T, live::tick_limit> data{};
    std::size_t count = 0;

    void add(T value) noexcept {
        if (count < data.size()) data[count++] = value;
    }

    // Finalize once after the chain closes. Nearest rank, including zeros.
    T p95() noexcept {
        if (!count) return 0;
        std::sort(data.data(), data.data() + count);
        return data[(count * 95 - 1) / 100];
    }
};

struct GpuStatistics {
    TrialSamples<std::uint64_t> waits;
    TrialSamples<std::uint32_t> refresh_gaps;
    std::size_t expired = 0, wake_limit = 0, observed = 0;

    void slot(SlotAttempt attempt) noexcept {
        waits.add(attempt.elapsed_us);
        if (attempt.result == SlotResult::expired) ++expired;
        if (attempt.result == SlotResult::wake_limit) ++wake_limit;
    }

    // Invalidate pending associations as well as the previous gap endpoint.
    // Keep already-measured evidence across redraws, resizes and disjoints.
    void discontinuity() noexcept {
        next_ = end_ = 0;
        previous_refresh_ = 0;
    }

    // Query the ID on *every* successful submission so that a redraw can
    // never be mistaken for video. Zero also represents a failed query.
    // Return a candidate for the player to confirm only after its final
    // validity checks. IDs cannot reasonably wrap in this bounded trial.
    std::uint32_t submitted(std::uint32_t id) noexcept {
        if (id <= last_submission_) {
            discontinuity();
            return 0;
        }
        last_submission_ = id;
        return id;
    }

    void accepted_video(std::uint32_t id) noexcept {
        if (!id || id != last_submission_ || id <= last_video_ || end_ == pending_.size()) {
            discontinuity();
            return;
        }
        pending_[end_++] = id;
        last_video_ = id;
    }

    bool pending() const noexcept { return next_ < end_; }

    // DXGI reports the most recently displayed present. A query may
    // repeat or jump over IDs. Never infer observations for skipped IDs.
    void observe(std::uint32_t id, std::uint32_t refresh) noexcept {
        if (!id || !refresh || id > last_submission_ || id < last_observation_) {
            discontinuity();
            return;
        }
        if (id == last_observation_) return;
        last_observation_ = id;
        while (pending() && pending_[next_] < id) ++next_;
        if (!pending() || pending_[next_] != id) {
            previous_refresh_ = 0;
            return;
        }
        ++next_;
        ++observed;
        if (previous_refresh_ && refresh > previous_refresh_) {
            refresh_gaps.add(refresh - previous_refresh_);
        }
        previous_refresh_ = refresh;
    }

private:
    // At most one ID per verified video tick, irrespective of how many
    // incidental paints the window performs.
    std::array<std::uint32_t, live::tick_limit> pending_{};
    std::size_t next_ = 0, end_ = 0;
    std::uint32_t last_submission_ = 0, last_video_ = 0, last_observation_ = 0;
    std::uint32_t previous_refresh_ = 0;
};

} // namespace windows_video::decode_fixture
