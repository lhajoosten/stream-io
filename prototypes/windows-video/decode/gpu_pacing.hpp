#pragma once

#include "../pattern/pattern.hpp"

#include <algorithm>
#include <chrono>

namespace windows_video::decode_fixture {

// Per-call result. A timer or control repaint has no access to the result
// carried from a distinct video draw to the decoder's report pipe.
enum class PresentOutcome { accepted, readiness, busy, occluded, hidden, superseded, other };

constexpr const char* gpu_reason(PresentOutcome outcome) noexcept {
    switch (outcome) {
    case PresentOutcome::accepted: return "accepted";
    case PresentOutcome::readiness: return "readiness";
    case PresentOutcome::busy: return "busy";
    case PresentOutcome::occluded: return "occluded";
    case PresentOutcome::hidden: return "hidden";
    case PresentOutcome::superseded: return "superseded";
    case PresentOutcome::other: return "other";
    }
    return "other";
}

enum class GpuSlot { ready, timeout, messages };

// A slot is useful immediately. When busy, wait only until the next
// nominal source tick on the local clock. The absolute schedule prevents
// accumulating extra wait during catch-up. Early/bunched output never
// gets more than one period, including validation and staging.
class SlotSchedule {
    using Clock = std::chrono::steady_clock;
    using Time = Clock::time_point;
    using Frames = std::chrono::duration<std::int64_t, std::ratio<1, pattern_rate>>;

    static constexpr Clock::duration span(std::int64_t frames) noexcept {
        return std::chrono::duration_cast<Clock::duration>(Frames{frames});
    }

public:
    Time deadline(std::uint32_t tick, Time decoded, Time lease) noexcept {
        if (!started_) {
            origin_ = decoded - span(tick);
            started_ = true;
        }
        return std::min({lease, decoded + span(1), origin_ + span(tick + 1)});
    }

private:
    Time origin_{};
    bool started_ = false;
};

enum class SlotResult { ready, expired, wake_limit, interrupted };
struct SlotAttempt {
    SlotResult result;
    std::uint64_t elapsed_us;
};

// Never sleep when ready. Each wake dispatches cancellation and rechecks
// the picture before the next wait. Also bound message turns for input
// queued for unrelated windows that the player's pump cannot consume.
template<class Wait, class Pump, class Now>
SlotAttempt wait_for_gpu(std::chrono::steady_clock::time_point until, Wait wait, Pump pump, Now now) {
    using namespace std::chrono;
    if (wait(milliseconds::zero()) == GpuSlot::ready) return {SlotResult::ready, 0};
    const auto start = now();
    const auto finish = [&](SlotResult result) {
        const auto elapsed = duration_cast<microseconds>(now() - start);
        return SlotAttempt{result, static_cast<std::uint64_t>(elapsed.count())};
    };
    for (int turn = 0; ; ++turn) {
        const auto remaining = duration_cast<milliseconds>(until - now());
        if (remaining <= milliseconds::zero()) {
            if (!turn) return {SlotResult::expired, 0};
            return finish(SlotResult::expired);
        }
        if (turn == 4) return finish(SlotResult::wake_limit);
        const auto result = wait(remaining);
        if (!pump()) return finish(SlotResult::interrupted);
        if (result == GpuSlot::timeout) return finish(SlotResult::expired);
        // A message may coincide with the event. Poll the permit again
        // before waiting, including on the last allowed message wake.
        if (result == GpuSlot::ready || wait(milliseconds::zero()) == GpuSlot::ready) {
            return finish(SlotResult::ready);
        }
    }
}

} // namespace windows_video::decode_fixture
