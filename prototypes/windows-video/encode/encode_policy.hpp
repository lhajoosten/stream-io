#pragma once

#include "../conversion/probe.hpp"
#include "share_duration.hpp"

#include <algorithm>
#include <array>
#include <cstdint>
#include <optional>
#include <string_view>

namespace windows_video {

enum class EncodeMode { invalid, list, probe, smoke, paced, live };

struct EncodePreset {
    const char* name;
    std::uint32_t bitrate_bps;

    constexpr bool overrides_display_bitrate() const {
        return bitrate_bps != pattern_bitrate && valid_display_bitrate(bitrate_bps);
    }
};

inline constexpr EncodePreset balanced{"Balanced", 8'000'000};
inline constexpr EncodePreset share_preset =
    pattern_rate == 120 ? EncodePreset{"Desktop 120", pattern_bitrate} : balanced;
inline constexpr EncodePreset encode_presets[] = {
    balanced, {"Low Latency", 5'000'000}, {"High Quality", 12'000'000}
};

struct EncodeOptions {
    EncodeMode mode = EncodeMode::invalid;
    std::uint32_t index = 0;
    EncodePreset preset = balanced;
};

inline EncodeOptions parse_encode_options(int argc, const char* const* argv) {
    if (argc == 2 && std::string_view(argv[1]) == "--list-adapters") {
        return {EncodeMode::list};
    }
    std::uint32_t index = 0;
    if ((argc != 3 && argc != 5) || !parse_adapter_index(argv[2], index)) {
        return {};
    }
    const std::string_view mode(argv[1]);
    if (argc == 3 && mode == "--probe") return {EncodeMode::probe, index};
    if (mode == "--sustained" && argc == 3) return {EncodeMode::paced, index};
    if ((mode == "--sustained" || mode == "--live-synthetic") &&
        argc == 5 && std::string_view(argv[3]) == "--preset") {
        for (const auto& preset : encode_presets) {
            if (std::string_view(argv[4]) == preset.name) {
                return {mode == "--sustained" ? EncodeMode::paced : EncodeMode::live, index, preset};
            }
        }
    }
    if (mode == "--adapter" &&
        (argc == 3 || (std::string_view(argv[3]) == "--output" && *argv[4]))) {
        return {EncodeMode::smoke, index};
    }
    return {};
}

inline constexpr std::int64_t pts(std::uint32_t tick) {
    return static_cast<std::int64_t>(tick) * 10'000'000 / pattern_rate;
}

namespace sustained {

inline constexpr unsigned warmup_seconds = 5;
inline constexpr unsigned measured_seconds = 10;
inline constexpr unsigned timeout_seconds = 20;
inline constexpr unsigned measured_ticks = measured_seconds * pattern_rate;
inline constexpr unsigned max_drops = 12;
inline constexpr unsigned max_gap_ms = 100;
inline constexpr unsigned max_idr_interval = 60;
inline constexpr unsigned slots = 4;
inline constexpr unsigned max_credits = 64;
#ifdef STREAM_IO_DESKTOP_120
static_assert(pattern_rate == 120 && share_preset.bitrate_bps == 60'000'000);
#elif defined(STREAM_IO_DESKTOP_1440)
static_assert(pattern_rate == 60 && pattern_width == 2560 && pattern_height == 1440);
#else
static_assert(pattern_rate == 60 && pattern_width == 1920 && pattern_height == 1080);
#endif

struct Cadence {
    std::array<unsigned, measured_seconds> bins{};
    unsigned count = 0;
    std::uint64_t last = 0;
    std::uint64_t largest_gap = 0;

    // Relative to the start of measurement. Include both edges of the window.
    void add(std::uint64_t relative, std::uint64_t frequency) {
        ++bins[relative / frequency];
        ++count;
        // A backwards clock still fails the gap limit, without unsigned wrap.
        const auto delta = relative >= last ? relative - last : measured_seconds * frequency;
        largest_gap = std::max(largest_gap, delta);
        last = relative;
    }

    std::uint64_t gap(std::uint64_t window) const {
        return std::max(largest_gap, window - last);
    }
};

struct TurnaroundTicks {
    std::uint64_t p50;
    std::uint64_t p95;
    std::uint64_t maximum;
};

struct Turnaround {
    unsigned eligible;
    unsigned count;
    std::optional<TurnaroundTicks> ticks;

    unsigned missing() const { return eligible - count; }
};

// A separate latest-due schedule for the explicitly authorized session.
// The benchmark's 15-second pattern, cadence bins and turnaround samples
// are never extended or recycled. No memory accrues with session length.
class SessionSchedule {
public:
    explicit SessionSchedule(std::uint32_t seconds = session_seconds) : seconds_(seconds) {}
    bool due(std::uint64_t elapsed, std::uint64_t frequency) const {
        return elapsed < seconds_ * frequency &&
               elapsed * pattern_rate >= next_tick_ * frequency;
    }

    template<class Draw>
    void advance(std::uint64_t elapsed, std::uint64_t frequency, Draw draw) {
        if (!due(elapsed, frequency)) return;
        const auto tick = static_cast<std::uint32_t>(elapsed * pattern_rate / frequency);
        draw(tick);
        ++submitted_;
        next_tick_ = tick + 1;
    }

    unsigned submitted() const { return submitted_; }

private:
    static_assert(session_ticks <= UINT64_MAX / max_qpc_frequency);
    const std::uint32_t seconds_;
    std::uint32_t next_tick_ = 0;
    unsigned submitted_ = 0;
};

// Only an approved display share may withdraw an unsubmitted sample at EOS.
struct ShareDeadline {};

// One event-loop owner. All times are monotonic QPC ticks from stream start.
// A credit is a NeedInput event, not an allocated sample or a scheduled frame.
class Progress {
public:
    explicit Progress(std::uint64_t frequency, ShareDuration length = ShareDuration::trial)
        : frequency_(frequency), schedule_(frequency, warmup_seconds, measured_seconds), length_(length) {
        if (extended(length)) session_.emplace(duration_seconds(length));
    }

    bool session() const { return session_.has_value(); }
    std::uint64_t duration() const {
        return session_ ? duration_seconds(length_) * frequency_ : schedule_.duration();
    }

    bool request() {
        if (draining()) {
            return true; // Ignore outstanding requests after EOS.
        }
        if (credits_ == max_credits) {
            return false;
        }
        peak_credits_ = std::max(peak_credits_, ++credits_);
        return true;
    }

    bool can_submit(std::uint64_t now) const {
        if (draining() || !credits_ || pending() >= slots) return false;
        if (session_) return session_->due(now, frequency_);
        return now >= schedule_.next_deadline() && now < schedule_.duration();
    }

    // Submit only the newest due tick, waiting for both a credit and a free slot.
    // The callback returns the time ProcessInput succeeded. Only ShareDeadline
    // can end input normally before ProcessInput. All failures propagate.
    // Return true exactly once, immediately before sending EOS.
    template <typename Submit>
    bool advance(std::uint64_t now, Submit submit) {
        observe(now);
        if (draining()) {
            return false;
        }
        if (now < duration() && (!credits_ || pending() >= slots)) {
            return false;
        }
        const auto submit_due = [&](std::uint32_t tick) {
            const unsigned slot = submitted() % slots;
            const auto accepted = submit(tick, slot);
            --credits_;
            in_flight_[slot] = {tick, std::nullopt};
            if (!session_ && observe(accepted) && tick >= warmup_seconds * pattern_rate) {
                in_flight_[slot].accepted = accepted;
            }
            peak_pending_ = std::max(peak_pending_, pending() + 1);
            record(inputs_, tick, accepted);
        };
        try {
            if (session_) {
                session_->advance(now, frequency_, submit_due);
            } else {
                schedule_.advance(now, submit_due);
            }
        } catch (const ShareDeadline&) {
            // Both schedules count only completed callbacks. Account for the
            // remaining trial ticks without consuming a credit or a FIFO slot.
            now = duration();
            if (!session_) schedule_.advance(now, submit_due);
        }
        if (now >= duration()) {
            eos_ = now;
            return true;
        }
        return false;
    }

    // Only the oldest outstanding PTS is eligible. A duplicate, reordered or
    // unsubmitted output cannot consume a slot or contribute to the numerator.
    bool matches(std::int64_t timestamp) const {
        return pending() && timestamp == pts(expected_id());
    }

    bool output(std::int64_t timestamp, bool idr, std::uint64_t now, std::uint32_t bytes) {
        if (!matches(timestamp)) {
            return false;
        }
        const auto accepted = in_flight_[output_slot()].accepted;
        if (!session_ && observe(now) && accepted && now >= *accepted) {
            // Each measured ID can consume its slot only once, including drain.
            turnaround_[sample_count_++] = now - *accepted;
        }
        if (idr) {
            last_idr_ = received_;
        } else if (received_ == 0 || received_ - last_idr_ >= max_idr_interval) {
            ++overdue_idrs_;
        }
        if (draining()) {
            ++drain_outputs_;
        } else if (record(outputs_, expected_id(), now)) {
            measured_payload_bytes_ += bytes;
        }
        ++received_;
        return true;
    }

    // Evaluate only on DrainComplete. Drain can close outstanding IDs, never
    // repair a cadence miss or substitute for measured output before EOS.
    const char* failure(std::uint64_t now) const {
        if (session_) return "session-outside-benchmark";
        if (expired(now)) return "sustained-timeout";
        if (!draining() || pending()) return "incomplete-drain";
        if (overdue_idrs_) return "sustained-idr-interval";
        if (inputs_.count < measured_ticks - max_drops) return "sustained-submission-count";
        if (outputs_.count < measured_ticks - max_drops) return "sustained-output-count";
        const auto limit = max_gap_ms * frequency_ / 1000;
        if (inputs_.gap(window()) > limit) return "sustained-submission-stall";
        if (outputs_.gap(window()) > limit) return "sustained-output-stall";
        return nullptr;
    }

    bool expired(std::uint64_t now) const {
        return now >= (session_ ? duration_seconds(length_) + 5 : timeout_seconds) * frequency_;
    }
    bool draining() const { return eos_ != 0; }
    std::uint64_t eos() const { return eos_; }
    std::uint64_t window() const { return measured_seconds * frequency_; }
    PatternCounts warmup() const { return schedule_.warmup(); }
    PatternCounts measured() const { return schedule_.measured(); }
    unsigned submitted() const {
        return session_ ? session_->submitted() : warmup().drawn + measured().drawn;
    }
    unsigned received() const { return received_; }
    unsigned pending() const { return submitted() - received_; }
    unsigned peak_pending() const { return peak_pending_; }
    unsigned peak_credits() const { return peak_credits_; }
    unsigned drain_outputs() const { return drain_outputs_; }
    unsigned overdue_idrs() const { return overdue_idrs_; }
    unsigned output_slot() const { return received_ % slots; }
    std::uint32_t expected_id() const { return in_flight_[output_slot()].id; }
    const Cadence& inputs() const { return inputs_; }
    const Cadence& outputs() const { return outputs_; }
    std::uint64_t measured_payload_bytes() const { return measured_payload_bytes_; }
    std::uint64_t measured_payload_bps() const {
        return measured_payload_bytes_ * 8 / measured_seconds;
    }

    std::uint64_t frequency() const { return frequency_; }

    Turnaround turnaround() const {
        Turnaround result{measured().drawn, sample_count_, std::nullopt};
        if (!sample_count_) return result;
        auto sorted = turnaround_;
        std::sort(sorted.begin(), sorted.begin() + sample_count_);
        const auto nearest_rank = [&](unsigned percent) {
            return sorted[(percent * sample_count_ + 99) / 100 - 1];
        };
        result.ticks = TurnaroundTicks{nearest_rank(50), nearest_rank(95), sorted[sample_count_ - 1]};
        return result;
    }

private:
    struct InFlight {
        std::uint32_t id;
        std::optional<std::uint64_t> accepted;
    };

    // Keep clock regressions out of turnaround without rejecting a matched ID.
    bool observe(std::uint64_t now) {
        if (now < latest_) return false;
        latest_ = now;
        return true;
    }

    bool record(Cadence& cadence, std::uint32_t tick, std::uint64_t now) const {
        if (!session_ && tick >= warmup_seconds * pattern_rate && now >= warmup_seconds * frequency_ &&
            now < schedule_.duration()) {
            cadence.add(now - warmup_seconds * frequency_, frequency_);
            return true;
        }
        return false;
    }

    const std::uint64_t frequency_;
    PatternSchedule schedule_;
    const ShareDuration length_;
    std::optional<SessionSchedule> session_;
    std::array<InFlight, slots> in_flight_{};
    std::uint64_t latest_ = 0;
    std::array<std::uint64_t, measured_ticks> turnaround_{};
    unsigned sample_count_ = 0;
    Cadence inputs_;
    Cadence outputs_;
    unsigned credits_ = 0;
    unsigned peak_credits_ = 0;
    unsigned peak_pending_ = 0;
    unsigned received_ = 0;
    unsigned drain_outputs_ = 0;
    unsigned last_idr_ = 0;
    unsigned overdue_idrs_ = 0;
    std::uint64_t eos_ = 0;
    std::uint64_t measured_payload_bytes_ = 0;
};

} // namespace sustained
} // namespace windows_video
