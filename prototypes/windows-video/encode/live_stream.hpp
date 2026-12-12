#pragma once

#include "encode_policy.hpp"

#include <limits>
#include <stdexcept>

namespace windows_video::live {

inline constexpr std::uint32_t max_payload = 1u << 20;
inline constexpr unsigned tick_limit =
    (sustained::warmup_seconds + sustained::measured_seconds) * pattern_rate;
static_assert(tick_limit == (pattern_rate == 120 ? 1800 : 900));

// A late first credit still starts at tick zero. Resume latest-due
// scheduling immediately afterwards and never postpone the EOS deadline.
inline std::uint64_t due(const sustained::Progress& progress, std::uint64_t now) {
    return !progress.submitted() && now < progress.duration() ? 0 : now;
}

// A completed live trial does not qualify the sustained cadence thresholds.
inline bool drained(const sustained::Progress& progress) {
    return progress.draining() && !progress.pending() && progress.received();
}

// Absolute QPC, not a stream-relative timestamp. Separate the whole seconds
// before scaling so converting a long-running host cannot wrap the product.
inline std::uint64_t microseconds(std::uint64_t counter, std::uint64_t frequency) {
    if (frequency < pattern_rate || frequency > max_qpc_frequency) {
        throw std::invalid_argument("live QPC frequency");
    }
    const auto seconds = counter / frequency;
    const auto tail = counter % frequency * 1'000'000 / frequency;
    if (seconds > (std::numeric_limits<std::uint64_t>::max() - tail) / 1'000'000) {
        throw std::overflow_error("live QPC time");
    }
    return seconds * 1'000'000 + tail;
}

template <typename UInt>
void big_endian(char* to, UInt value) {
    for (auto i = sizeof(value); i; --i) {
        to[i - 1] = static_cast<char>(value & 0xff);
        value >>= 8;
    }
}

// Framing invariants shared with local-only sources. Contains no payload
// or transport capability. Only the Stream below writes SIO1.
struct Frame {
    std::uint32_t tick;
    std::uint64_t source;
    std::uint64_t encoded;
    std::size_t size;

    bool valid_after(const std::optional<Frame>& previous,
                     ShareDuration length = ShareDuration::trial) const {
        const auto limit = length == ShareDuration::session ? session_ticks : tick_limit;
        if (tick >= limit || encoded < source || !size || size > max_payload) return false;
        if (!previous) return tick == 0;
        return tick > previous->tick && source >= previous->source && encoded >= previous->encoded;
    }
};

// One owner, no queue. Invoke write with borrowed views that remain valid
// through the call only. Any write failure aborts the trial.
class Stream {
public:
    explicit Stream(EncodePreset preset, ShareDuration length = ShareDuration::trial)
        : bitrate_(preset.bitrate_bps), length_(length) {
        if ((length_ == ShareDuration::session || pattern_rate == 120) &&
            bitrate_ != share_preset.bitrate_bps) {
            throw std::invalid_argument("display bitrate");
        }
    }

    template <typename Write>
    void frame(std::uint32_t tick, std::uint64_t source, std::uint64_t encoded,
               std::string_view payload, Write write) {
        const Frame next{tick, source, encoded, payload.size()};
        if (!next.valid_after(previous_, length_) ||
            (length_ == ShareDuration::session && previous_ &&
             !within_session_span(first_source_, source))) {
            throw std::invalid_argument("live frame");
        }
        char header[32] = {'S', 'I', 'O', '1'};
        big_endian(header + 4, tick);
        big_endian(header + 8, bitrate_);
        big_endian(header + 12, source);
        big_endian(header + 20, encoded);
        big_endian(header + 28, static_cast<std::uint32_t>(payload.size()));
        write(std::string_view(header, sizeof header));
        write(payload);
        if (!count_) first_source_ = source;
        ++count_;
        previous_ = next;
    }

    template <typename Write>
    void finish(Write write) const {
        if (!count_) throw std::invalid_argument("empty live stream");
        char trailer[8] = {'E', 'N', 'D', '1'};
        big_endian(trailer + 4, count_);
        write(std::string_view(trailer, sizeof trailer));
    }

private:
    const std::uint32_t bitrate_;
    const ShareDuration length_;
    std::uint32_t count_ = 0;
    std::uint64_t first_source_ = 0;
    std::optional<Frame> previous_;
};

struct Noop {
    void operator()() const noexcept {}
};

// A single deadline covers the entire record, even on trickle progress.
// write must be nonblocking and throw on disconnect.
template <typename Deadline, typename Now, typename Write, typename Wait, typename Check = Noop>
void write_all(std::string_view data, Deadline deadline, Now now, Write write, Wait wait,
               Check before_write = {}) {
    while (!data.empty()) {
        before_write(); // Stop also applies to short and backpressured writes.
        if (now() >= deadline) throw std::runtime_error("live pipe timeout");
        const auto written = write(data);
        if (written > data.size()) throw std::runtime_error("live pipe count");
        if (written) {
            data.remove_prefix(written);
        } else {
            wait();
        }
    }
}

} // namespace windows_video::live
