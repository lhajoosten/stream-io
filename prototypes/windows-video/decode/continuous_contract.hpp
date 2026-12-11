#pragma once

#include "pre_eos_contract.hpp"

#include <algorithm>

namespace windows_video::decode_fixture {

// All times are elapsed steady-clock 100 ns units since stream start. Deadlines
// are absolute so a slow frame can't silently move the remaining targets.
struct ContinuousStats {
    static constexpr std::size_t pending_limit = pre_eos_frame_count;
    static constexpr std::uint64_t deadline_slack = 1'000'000; // 100 ms
    static constexpr std::uint64_t cadence_tolerance = 80'000; // 8 ms
    static constexpr std::uint64_t stall_gap = 1'000'000;      // 100 ms

    std::size_t peak_pending = 0;
    std::size_t late_inputs = 0;
    std::size_t blits = 0;
    std::size_t pre_eos_blits = 0;
    std::size_t missed_deadlines = 0;
    std::size_t cadence_outliers = 0;
    std::size_t stalls = 0;
    std::uint64_t last_blit = 0;
    std::uint64_t max_gap = 0;

    static std::size_t pending(const ReplayProgress& progress) {
        return progress.submitted() - progress.verified();
    }

    static bool can_submit(const ReplayProgress& progress) {
        return !progress.draining() && progress.submitted() < continuous_frames &&
               pending(progress) < pending_limit;
    }

    void submitted(const ReplayProgress& progress, std::uint64_t now) {
        peak_pending = std::max(peak_pending, pending(progress));
        // ProcessInput must return before the next nominal submission.
        if (now >= synthetic_pts(progress.submitted())) {
            ++late_inputs;
        }
    }

    // Only the first successful synchronous GDI paint for a verified global
    // frame ID counts. Repaints of an already accepted frame are not samples.
    void presented(const ReplayProgress& progress, std::uint64_t now) {
        if (progress.verified() != blits + 1 || now < last_blit) {
            throw std::logic_error("unexpected continuous presentation");
        }
        const auto due = synthetic_pts(blits);
        if (now > due + deadline_slack) {
            ++missed_deadlines;
        }
        const auto gap = now - last_blit;
        if (blits) {
            const auto nominal = due - synthetic_pts(blits - 1);
            if (gap + cadence_tolerance < nominal || gap > nominal + cadence_tolerance) {
                ++cadence_outliers;
            }
        }
        if (gap > stall_gap) {
            ++stalls;
        }
        max_gap = std::max(max_gap, gap);
        last_blit = now;
        ++blits;
        if (!progress.draining()) {
            ++pre_eos_blits;
        }
    }

    bool within_limits() const {
        return blits == continuous_frames && pre_eos_blits != 0 &&
               late_inputs == 0 && missed_deadlines == 0 && stalls == 0 &&
               cadence_outliers * 20 <= blits - 1;
    }

    // On abort there may be no subsequent paint to close the last gap.
    std::uint64_t unfinished_gap(std::uint64_t now) const {
        return blits < continuous_frames ? now - last_blit : 0;
    }
};

} // namespace windows_video::decode_fixture
