// Simulated DXGI observations, including delayed and disjoint counters.
#include "gpu_statistics.hpp"

#include <cassert>
#include <cstdio>

using namespace windows_video::decode_fixture;

int main() {
    GpuStatistics stats;
    const auto submit = [&](std::uint32_t id) { stats.accepted_video(stats.submitted(id)); };
    submit(1);
    stats.discontinuity(); // unsupported or first query disjoint
    stats.observe(1, 100);
    assert(!stats.observed && !stats.refresh_gaps.p95());
    submit(2);
    submit(3);
    stats.observe(2, 101);
    stats.observe(2, 101); // repeat
    assert(stats.observed == 1 && stats.pending());
    submit(4);
    stats.observe(4, 104); // no evidence for 3
    assert(!stats.pending() && stats.observed == 2 &&
           stats.refresh_gaps.count == 1 && stats.refresh_gaps.p95() == 3);

    submit(5);
    assert(stats.submitted(6) == 6);
    stats.discontinuity(); // accepted redraw, no video credit
    stats.observe(5, 105);
    stats.observe(6, 106);
    submit(7);
    stats.observe(7, 107);
    assert(stats.observed == 3 && stats.refresh_gaps.count == 1);
    submit(8);
    stats.discontinuity(); // resize
    submit(9);
    stats.observe(9, 120);
    submit(10);
    stats.observe(10, 120); // same refresh
    submit(11);
    stats.observe(11, 12); // refresh counter regressed
    submit(12);
    stats.observe(12, 14);
    assert(stats.observed == 7 && stats.refresh_gaps.count == 2 && stats.refresh_gaps.p95() == 3);

    submit(12); // duplicate submission count
    submit(0); // failed GetLastPresentCount
    submit(13);
    stats.observe(13, 0); // invalid refresh counter
    submit(14);
    stats.observe(13, 17); // no longer pending
    stats.observe(14, 18);
    submit(15);
    stats.observe(12, 19); // observation counter regressed
    stats.observe(15, 20);
    assert(stats.observed == 8 && stats.refresh_gaps.count == 2);

    GpuStatistics trial;
    for (std::uint32_t id = 1; id <= live::tick_limit; ++id) {
        trial.accepted_video(trial.submitted(id));
        trial.observe(id, id * 2);
    }
    assert(trial.observed == live::tick_limit && trial.refresh_gaps.count == live::tick_limit - 1 &&
           trial.refresh_gaps.p95() == 2);
    std::puts("DXGI ID correlation, disjoint, redraw, missing, duplicate and rollover guards passed");
}
