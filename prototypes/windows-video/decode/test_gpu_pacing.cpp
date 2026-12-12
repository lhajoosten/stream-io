// Portable synthetic clock and frame-latency slot. No sleep or DXGI needed.
#include "gpu_statistics.hpp"

#include <cassert>
#include <cstdio>

namespace {

using namespace windows_video::decode_fixture;
using namespace std::chrono_literals;
using Clock = std::chrono::steady_clock;
using Milliseconds = std::chrono::milliseconds;

struct Fixture {
    Clock::time_point now{};
    Clock::time_point wake{};
    Clock::time_point lease = now + 500ms;
    Clock::time_point signal = now + 2ms;
    Milliseconds message_cost{1};
    unsigned messages = 0;
    unsigned polls = 0;
    unsigned waits = 0;
    unsigned pumps = 0;
    bool cancel = false;

    SlotAttempt attempt(Clock::time_point deadline = Clock::time_point{} + 16ms) {
        return wait_for_gpu(std::min(deadline, lease), [&](Milliseconds timeout) {
            assert(timeout >= 0ms && timeout <= 16ms);
            if (timeout == 0ms) {
                ++polls;
            } else {
                ++waits;
                assert(now + timeout <= lease && now + timeout <= deadline);
                if (messages && signal > now) {
                    --messages;
                    return GpuSlot::messages;
                }
            }
            now = std::max(now, std::min(signal, now + timeout));
            return now >= signal ? GpuSlot::ready : GpuSlot::timeout;
        }, [&] {
            ++pumps;
            wake = now;
            now += message_cost;
            return !cancel && now < lease;
        }, [&] { return now; });
    }
};

void waits() {
    Fixture ready;
    ready.signal = ready.now;
    const auto instant = ready.attempt();
    assert(instant.result == SlotResult::ready && !instant.elapsed_us);
    assert(ready.polls == 1 && !ready.waits && !ready.pumps);

    Fixture jitter;
    jitter.messages = 1;
    const auto late = jitter.attempt();
    assert(late.result == SlotResult::ready && late.elapsed_us == 3000);
    assert(jitter.polls == 2 && jitter.waits == 2 && jitter.pumps == 2);

    Fixture timeout;
    timeout.signal = timeout.now + 17ms;
    timeout.messages = 3;
    assert(timeout.attempt().result == SlotResult::expired && timeout.waits == 4 &&
           timeout.wake == Clock::time_point{} + 16ms);

    Fixture flood;
    flood.message_cost = 0ms;
    flood.messages = 100;
    const auto limited = flood.attempt();
    assert(limited.result == SlotResult::wake_limit && flood.polls == 5 &&
           flood.waits == 4 && flood.pumps == 4);

    Fixture last;
    last.signal += 2ms;
    last.messages = 100;
    assert(last.attempt().result == SlotResult::ready && last.polls == 5 && last.waits == 4);

    Fixture cancel;
    cancel.messages = 1;
    cancel.cancel = true;
    assert(cancel.attempt().result == SlotResult::interrupted && cancel.waits == 1 && cancel.pumps == 1);

    Fixture simultaneous;
    simultaneous.cancel = true;
    assert(simultaneous.attempt().result == SlotResult::interrupted &&
           simultaneous.waits == 1 && simultaneous.pumps == 1);

    Fixture stale;
    stale.lease = stale.now + 3ms;
    assert(stale.attempt().result == SlotResult::interrupted && stale.now == stale.lease);

    Fixture deadline;
    deadline.lease = deadline.now + 1500us;
    deadline.message_cost = 0ms;
    assert(deadline.attempt().result == SlotResult::expired && deadline.now == Clock::time_point{} + 1ms);

    Fixture partial;
    partial.lease = partial.now + 500us;
    const auto fraction = partial.attempt();
    assert(fraction.result == SlotResult::expired && !fraction.elapsed_us && !partial.waits && !partial.pumps);

    GpuStatistics stats;
    for (unsigned i = 0; i < 17; ++i) stats.slot(instant);
    stats.slot(fraction);
    stats.slot(limited);
    stats.slot(late);
    assert(stats.waits.count == 20 && stats.waits.p95() == 0 && stats.expired == 1 && stats.wake_limit == 1);
    stats.slot(late);
    assert(stats.waits.p95() == 3000);
}

void schedule() {
    SlotSchedule slots;
    const Clock::time_point start{};
    const auto lease = start + 500ms;
    const auto first = slots.deadline(0, start, lease);
    assert(first > start + 16666us && first < start + 16667us);
    // A prior delay cannot restart a full slot at each late output.
    Fixture behind;
    behind.now += 49ms;
    behind.signal = behind.now + 1ms;
    const auto overdue = slots.deadline(1, behind.now, lease);
    assert(behind.attempt(overdue).result == SlotResult::expired && !behind.waits);
    behind.signal = behind.now;
    assert(behind.attempt(overdue).result == SlotResult::ready && !behind.waits);
    assert(slots.deadline(2, behind.now, lease) == start + 50ms);
    // Tick gaps cannot buy a longer wait. Player and lease still win.
    assert(slots.deadline(10, behind.now, lease) == behind.now + (first - start));
    assert(slots.deadline(11, behind.now, start + 51ms) == start + 51ms);

    // Every event starves and validation always takes 3ms. Despite 900
    // attempts the original nominal schedule never drifts beyond 15s.
    SlotSchedule starved;
    Fixture stalled;
    stalled.signal = stalled.lease = start + 30s;
    stalled.message_cost = 0ms;
    for (std::uint32_t tick = 0; tick < live::tick_limit; ++tick) {
        const auto limit = starved.deadline(tick, stalled.now, stalled.lease);
        stalled.now += 3ms;
        assert(stalled.attempt(limit).result == SlotResult::expired);
    }
    assert(stalled.now <= start + 15s && stalled.waits == live::tick_limit);
}

void compare() {
    // Independent slots, fixed 2ms verification, no messages. RC.5
    // polled then waited at most 4ms. Neither model includes OS overshoot.
    constexpr Milliseconds delays[]{0ms, 1ms, 4ms, 5ms, 7ms, 10ms, 12ms, 14ms, 15ms, 30ms};
    unsigned previous = 0, current = 0;
    GpuStatistics baseline, events;
    SlotSchedule slots;
    for (std::uint32_t i = 0; i < live::tick_limit; ++i) {
        Fixture tick;
        const auto decoded = tick.now + std::chrono::nanoseconds(i * 1'000'000'000LL / 60);
        tick.now = decoded + 2ms;
        tick.signal = tick.now + delays[i % std::size(delays)];
        tick.lease = decoded + 500ms;
        tick.message_cost = 0ms;
        auto old = tick;
        const auto before = old.attempt(old.now + 4ms);
        const auto after = tick.attempt(slots.deadline(i, decoded, tick.lease));
        previous += before.result == SlotResult::ready;
        current += after.result == SlotResult::ready;
        baseline.slot(before);
        events.slot(after);
    }
    assert(previous == 270 && current == 720 && baseline.waits.p95() == 4000 &&
           events.waits.p95() == 14000 && events.expired == 180);
    std::printf("Simulated 900-slot jitter: RC.5 ready=%u wait p95=4ms, cadence ready=%u wait p95=14ms\n",
                previous, current);
}

} // namespace

int main() {
    waits();
    schedule();
    compare();
    std::puts("GPU poll, jitter, timeout, message flood, cancel, expiry and cadence passed");
}
