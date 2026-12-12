#pragma once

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

// No queue or replay. First try the usual poll. Only a busy video tick
// spends a budget, shared by every wake and clipped to both lease limits.
// Limit message turns too, e.g. for input queued for an unrelated HWND.
template<class Wait, class Pump, class Now>
bool wait_for_gpu(std::chrono::steady_clock::time_point lease, Wait wait, Pump pump, Now now) {
    using namespace std::chrono;
    if (wait(milliseconds::zero()) == GpuSlot::ready) return true;
    auto start = now();
    const auto until = std::min(lease, start + milliseconds(4));
    for (int turn = 0; turn < 4; ++turn) {
        const auto remaining = duration_cast<milliseconds>(until - start);
        if (remaining <= milliseconds::zero()) break;
        const auto result = wait(remaining);
        // Dispatch queued cancellation even if the slot signalled at the
        // same time. The owner checks visibility and freshness after waking.
        if (!pump()) return false;
        if (result != GpuSlot::messages) return result == GpuSlot::ready;
        start = now();
    }
    return wait(milliseconds::zero()) == GpuSlot::ready;
}

} // namespace windows_video::decode_fixture
