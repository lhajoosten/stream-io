#pragma once

#include "continuous_contract.hpp"
#include "continuous_window.hpp"
#include "player_window.hpp"

#include <chrono>
#include <cinttypes>
#include <cstdio>
#include <optional>

namespace windows_video::decode_fixture {

class ContinuousPlayback {
public:
    using Clock = std::chrono::steady_clock;

    explicit ContinuousPlayback(const ReplayProgress& progress,
                                Clock::time_point cutoff, bool player)
        : progress_(progress), cutoff_(cutoff), player_(player) {}

    static void describe() {
        std::printf("continuous_profile fixture=synthetic-60 rate=60/1 frames=%zu "
                    "seconds=%zu marker=GDI pending_limit=%zu blit_slack_100ns=%" PRIu64
                    " cadence_tolerance_100ns=%" PRIu64 " max_outlier_percent=5 "
                    "stall_gap_100ns=%" PRIu64 " allowed_drops=0 allowed_stalls=0\n",
                    continuous_frames, continuous_seconds, ContinuousStats::pending_limit,
                    ContinuousStats::deadline_slack, ContinuousStats::cadence_tolerance,
                    ContinuousStats::stall_gap);
    }

    ~ContinuousPlayback() {
        // Also report partial work on controlled abort. Frames never submitted
        // are separate from accepted inputs that never reached the GDI marker.
        const auto now = elapsed();
        const auto tail = stats_.unfinished_gap(now);
        std::printf("continuous_summary elapsed_100ns=%" PRIu64 " submitted=%zu unsubmitted=%zu "
                    "verified=%zu pre_eos_verified=%zu drain_verified=%zu "
                    "distinct_gdi_blits=%zu pre_eos_blits=%zu drain_blits=%zu "
                    "pending=%zu peak_pending=%zu drops=%zu late_inputs=%zu "
                    "missed_blit_deadlines=%zu cadence_outliers=%zu stalls=%zu "
                    "max_gap_100ns=%" PRIu64 " since_last_blit_100ns=%" PRIu64 "\n",
                    now, progress_.submitted(), continuous_frames - progress_.submitted(),
                    progress_.verified(), progress_.early(), progress_.verified() - progress_.early(),
                    stats_.blits, stats_.pre_eos_blits, stats_.blits - stats_.pre_eos_blits,
                    stats_.pending(progress_), stats_.peak_pending, progress_.submitted() - stats_.blits,
                    stats_.late_inputs, stats_.missed_deadlines, stats_.cadence_outliers,
                    stats_.stalls + (tail > ContinuousStats::stall_gap ? 1u : 0u),
                    std::max(stats_.max_gap, tail), now - stats_.last_blit);
    }

    Clock::time_point deadline() const {
        return std::min(cutoff_, start_ + std::chrono::seconds(continuous_seconds + 10));
    }

    void pump() {
        if (player_window_) {
            player_window_->pump();
        } else if (window_) {
            window_->pump();
        }
        check_deadline();
    }

    void pace(std::size_t index) {
        if (!ContinuousStats::can_submit(progress_)) {
            throw Failure{"continuous-pending-limit", Exit::error};
        }
        for (;;) {
            pump();
            if (elapsed() >= synthetic_pts(index)) {
                return;
            }
            Sleep(1);
        }
    }

    void submitted() {
        const auto now = elapsed();
        stats_.submitted(progress_, now);
        std::printf("continuous_input frame_id=%zu elapsed_100ns=%" PRIu64 " pending=%zu\n",
                    progress_.submitted(), now, stats_.pending(progress_));
    }

    void present(const std::vector<std::uint8_t>& frame) {
        const auto verified_at = elapsed();
        check_deadline();
        if (player_) {
            if (!player_window_) {
                player_window_.emplace(frame, deadline());
            }
            player_window_->present();
        } else {
            if (!window_) {
                window_.emplace(frame);
            }
            window_->present();
        }
        const auto now = elapsed();
        stats_.presented(progress_, now);
        std::printf("continuous_output frame_id=%zu phase=%s verified_100ns=%" PRIu64
                    " gdi_blit_100ns=%" PRIu64 " pending=%zu\n",
                    progress_.verified(), progress_.draining() ? "drain" : "pre_eos",
                    verified_at, now, stats_.pending(progress_));
    }

    void finish(bool received) {
        if (player_window_) {
            player_window_->finish();
        } else if (window_) {
            window_->finish();
        }
        check_deadline();
        if (received || player_) {
            // Setup and window checks still require every marker. Report timing
            // separately so callers cannot confuse it with qualification.
            if (stats_.blits != continuous_frames || !stats_.pre_eos_blits) {
                throw Failure{received ? "received-incomplete-blits" : "player-incomplete-blits",
                              Exit::mismatch};
            }
            const auto* timing = stats_.within_limits() ? "within_limits" : "outside_limits";
            std::printf("%s_timing=%s\n", received ? "received" : "window", timing);
        } else if (!stats_.within_limits()) {
            throw Failure{"continuous-diagnostic-limits", Exit::mismatch};
        }
    }

private:
    std::uint64_t elapsed() const {
        using Ticks = std::chrono::duration<std::uint64_t, std::ratio<1, 10'000'000>>;
        return std::chrono::duration_cast<Ticks>(Clock::now() - start_).count();
    }

    void check_deadline() const {
        if (Clock::now() >= deadline()) {
            throw Failure{"continuous-timeout", Exit::error, HRESULT_FROM_WIN32(WAIT_TIMEOUT)};
        }
    }

    const ReplayProgress& progress_;
    const Clock::time_point cutoff_;
    const Clock::time_point start_ = Clock::now();
    ContinuousStats stats_;
    const bool player_;
    std::optional<ContinuousWindow> window_;
    std::optional<PlayerWindow> player_window_;
};

} // namespace windows_video::decode_fixture
