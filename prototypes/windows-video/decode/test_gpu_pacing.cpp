// Portable synthetic clock and frame-latency slot. No sleep or DXGI needed.
#include "gpu_pacing.hpp"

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

    bool attempt() {
        return wait_for_gpu(lease, [&](Milliseconds timeout) {
            assert(timeout >= 0ms && timeout <= 4ms);
            if (timeout == 0ms) {
                ++polls;
            } else {
                ++waits;
                assert(now + timeout <= lease);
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

} // namespace

int main() {
    Fixture ready;
    ready.signal = ready.now;
    assert(ready.attempt() && ready.polls == 1 && !ready.waits && !ready.pumps);

    Fixture jitter;
    jitter.messages = 1;
    assert(jitter.attempt() && jitter.polls == 1 && jitter.waits == 2 && jitter.pumps == 2);

    Fixture timeout;
    timeout.signal = timeout.now + 5ms;
    timeout.messages = 3;
    assert(!timeout.attempt() && timeout.waits == 4 && timeout.wake == Clock::time_point{} + 4ms);

    Fixture flood;
    flood.message_cost = 0ms;
    flood.messages = 100;
    assert(!flood.attempt() && flood.polls == 2 && flood.waits == 4 && flood.pumps == 4);

    Fixture cancel;
    cancel.messages = 1;
    cancel.cancel = true;
    assert(!cancel.attempt() && cancel.waits == 1 && cancel.pumps == 1);

    Fixture simultaneous;
    simultaneous.cancel = true;
    assert(!simultaneous.attempt() && simultaneous.waits == 1 && simultaneous.pumps == 1);

    Fixture stale;
    stale.lease = stale.now + 3ms;
    assert(!stale.attempt() && stale.now == stale.lease);

    Fixture deadline;
    deadline.lease = deadline.now + 1500us;
    deadline.message_cost = 0ms;
    assert(!deadline.attempt() && deadline.now == Clock::time_point{} + 1ms);

    Fixture partial;
    partial.lease = partial.now + 500us;
    assert(!partial.attempt() && !partial.waits && !partial.pumps);

    std::puts("GPU poll, jitter, timeout, message flood, cancel, expiry and deadline passed");
}
