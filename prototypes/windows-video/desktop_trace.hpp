#pragma once

#include <array>
#include <chrono>
#include <cstdint>
#include <cstdio>
#include <optional>

namespace windows_video::desktop_trace {

// Local supervisor only. No raw timestamps, process data or pixels.
enum class Event : unsigned {
    acquire = 1, scale = 2, encoded = 3, skipped = 4,
    readback = 5, convert = 6, paint = 7, withheld = 8,
    waiting = 9, resumed = 10, rejected = 18, decoded = 19,
    encoder_input = 20, decoder_input = 21,
};

using Clock = std::chrono::steady_clock;
using Sink = bool (*)(const char*, unsigned) noexcept;

class Recorder {
public:
    explicit Recorder(Sink sink = nullptr) noexcept : sink_(sink) {}

    bool enabled() const noexcept { return sink_ != nullptr; }
    unsigned pending() const noexcept { return pending_; }

    void emit(Event event, unsigned tick, unsigned us, unsigned value = 0) noexcept {
        if (!sink_) return;
        char line[64];
        const int size = std::snprintf(line, sizeof(line), "SIO1 %u %u %u %u\n",
                                       static_cast<unsigned>(event), tick, us, value);
        if (size <= 0 || static_cast<unsigned>(size) >= sizeof(line) ||
            !sink_(line, static_cast<unsigned>(size))) {
            // A partial row must never be joined to another observation.
            sink_ = nullptr;
        }
    }

    void interval(Event event, unsigned tick, Clock::time_point begin, Clock::time_point end,
                  unsigned value = 0) noexcept {
        if (end < begin) return;
        const auto us = std::chrono::duration_cast<std::chrono::microseconds>(end - begin).count();
        if (us <= UINT32_MAX) emit(event, tick, static_cast<unsigned>(us), value);
    }

    // Missing scheduled ticks and rejected duplication updates are different
    // populations. Neither counter establishes a transport loss.
    void acquired(unsigned tick, std::uint64_t source, unsigned rejected,
                  Clock::time_point begin, Clock::time_point end) noexcept {
        interval(Event::acquire, tick, begin, end, source == previous_source_);
        if (tick > next_tick_) emit(Event::skipped, tick, 0, tick - next_tick_);
        if (rejected > rejected_) emit(Event::rejected, tick, 0, rejected - rejected_);
        previous_source_ = source;
        next_tick_ = tick + 1;
        rejected_ = rejected;
    }

    // One recorder per helper. Both MFTs validate output in submitted
    // order. Mirror that FIFO, including gaps in the scheduled ticks.
    void input(bool encoder, unsigned tick, Clock::time_point at) noexcept {
        if (!enabled()) return;
        if (pending_ == queue_.size()) {
            sink_ = nullptr;
            return;
        }
        queue_[(head_ + pending_) % queue_.size()] = {tick, at};
        ++pending_;
        emit(encoder ? Event::encoder_input : Event::decoder_input, tick, 0, pending_);
    }

    void output(bool encoder, unsigned tick, Clock::time_point at) noexcept {
        if (!enabled()) return;
        const auto& oldest = queue_[head_];
        if (!pending_ || oldest.tick != tick) {
            sink_ = nullptr;
            return;
        }
        --pending_;
        head_ = (head_ + 1) % queue_.size();
        interval(encoder ? Event::encoded : Event::decoded, tick, oldest.at, at,
                 encoder ? pending_ : 0);
    }

    void waiting(bool visible, unsigned tick, Clock::time_point at) noexcept {
        if (!enabled() || visible == wait_.has_value()) return;
        if (visible) {
            wait_ = Mark{tick, at};
            emit(Event::waiting, tick, 0);
        } else {
            interval(Event::resumed, wait_->tick, wait_->at, at);
            wait_.reset();
        }
    }

private:
    struct Mark { unsigned tick; Clock::time_point at; };
    Sink sink_;
    std::array<Mark, 16> queue_{};
    std::size_t head_ = 0;
    unsigned pending_ = 0;
    std::optional<Mark> wait_;
    std::optional<std::uint64_t> previous_source_;
    unsigned next_tick_ = 0, rejected_ = 0;
};

} // namespace windows_video::desktop_trace
