#pragma once

#include "../conversion/probe.hpp"

#include <algorithm>
#include <array>
#include <cstdint>
#include <string_view>

namespace windows_video {

enum class EncodeMode { invalid, list, probe, smoke, paced };

struct EncodePreset {
    const char* name;
    std::uint32_t bitrate_bps;
};

inline constexpr EncodePreset balanced{"Balanced", 8'000'000};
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
    if (mode == "--sustained") {
        if (argc == 3) return {EncodeMode::paced, index};
        if (std::string_view(argv[3]) == "--preset") {
            for (const auto& preset : encode_presets) {
                if (std::string_view(argv[4]) == preset.name) {
                    return {EncodeMode::paced, index, preset};
                }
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
static_assert(pattern_rate == 60 && pattern_width == 1920 && pattern_height == 1080);

struct Cadence {
    std::array<unsigned, measured_seconds> bins{};
    unsigned count = 0;
    std::uint64_t last = 0;
    std::uint64_t largest_gap = 0;

    // Relative to the start of measurement. Include both edges of the window.
    void add(std::uint64_t relative, std::uint64_t frequency) {
        ++bins[relative / frequency];
        ++count;
        largest_gap = std::max(largest_gap, relative - last);
        last = relative;
    }

    std::uint64_t gap(std::uint64_t window) const {
        return std::max(largest_gap, window - last);
    }
};

// One event-loop owner. All times are monotonic QPC ticks from stream start.
// A credit is a NeedInput event, not an allocated sample or a scheduled frame.
class Progress {
public:
    explicit Progress(std::uint64_t frequency)
        : frequency_(frequency), schedule_(frequency, warmup_seconds, measured_seconds) {}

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

    // Submit only the newest due tick, waiting for both a credit and a free slot.
    // The callback returns the time ProcessInput succeeded. A throw stops the run.
    // Return true exactly once, immediately before sending EOS.
    template <typename Submit>
    bool advance(std::uint64_t now, Submit submit) {
        if (draining()) {
            return false;
        }
        if (now < schedule_.duration() && (!credits_ || pending() == slots)) {
            return false;
        }
        schedule_.advance(now, [&](std::uint32_t tick) {
            const unsigned slot = submitted() % slots;
            const auto accepted = submit(tick, slot);
            --credits_;
            ids_[slot] = tick;
            peak_pending_ = std::max(peak_pending_, pending() + 1);
            record(inputs_, tick, accepted);
        });
        if (now >= schedule_.duration()) {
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

    bool expired(std::uint64_t now) const { return now >= timeout_seconds * frequency_; }
    bool draining() const { return eos_ != 0; }
    std::uint64_t eos() const { return eos_; }
    std::uint64_t window() const { return measured_seconds * frequency_; }
    PatternCounts warmup() const { return schedule_.warmup(); }
    PatternCounts measured() const { return schedule_.measured(); }
    unsigned submitted() const { return warmup().drawn + measured().drawn; }
    unsigned received() const { return received_; }
    unsigned pending() const { return submitted() - received_; }
    unsigned peak_pending() const { return peak_pending_; }
    unsigned peak_credits() const { return peak_credits_; }
    unsigned drain_outputs() const { return drain_outputs_; }
    unsigned overdue_idrs() const { return overdue_idrs_; }
    unsigned output_slot() const { return received_ % slots; }
    std::uint32_t expected_id() const { return ids_[output_slot()]; }
    const Cadence& inputs() const { return inputs_; }
    const Cadence& outputs() const { return outputs_; }
    std::uint64_t measured_payload_bytes() const { return measured_payload_bytes_; }
    std::uint64_t measured_payload_bps() const {
        return measured_payload_bytes_ * 8 / measured_seconds;
    }

private:
    bool record(Cadence& cadence, std::uint32_t tick, std::uint64_t now) const {
        if (tick >= warmup_seconds * pattern_rate && now >= warmup_seconds * frequency_ &&
            now < schedule_.duration()) {
            cadence.add(now - warmup_seconds * frequency_, frequency_);
            return true;
        }
        return false;
    }

    const std::uint64_t frequency_;
    PatternSchedule schedule_;
    std::array<std::uint32_t, slots> ids_{};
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
