#pragma once

#include "../../windows-dxgi-capture/host_routing.hpp"
#include "live_stream.hpp"

#include <algorithm>

namespace windows_video::display {

// Both display executables require the same exact selection for this boot.
struct Selection {
    std::uint32_t adapter{};
    std::uint32_t output{};
    host_routing::Expected expected{};
    std::string_view display;
};

inline bool canonical_index(std::string_view token, std::uint32_t& result) {
    return parse_adapter_index(token, result) && (token.size() == 1 || token.front() != '0');
}

inline std::optional<Selection> parse_selection(int argc, const char* const* argv,
                                                std::string_view command) {
    Selection s{};
    if (argc != 7 || std::string_view(argv[1]) != command ||
        !canonical_index(argv[2], s.adapter) || !canonical_index(argv[3], s.output) ||
        !host_routing::parse_expected(argv[4], argv[5], s.expected) ||
        !s.expected.device || !(s.expected.luid.high || s.expected.luid.low) ||
        !host_routing::valid_display(argv[6])) {
        return std::nullopt;
    }
    s.display = argv[6];
    return s;
}

inline std::optional<Selection> parse(int argc, const char* const* argv) {
    return parse_selection(argc, argv, "--local-display-once");
}

enum class Purpose { local, share };

struct FrameSize {
    std::uint32_t width;
    std::uint32_t height;
};

inline constexpr FrameSize encoded_size{pattern_width, pattern_height};

// Every authorized source is 16:9. Use the largest exact 16:9 picture
// whose centered edges all fall on NV12 chroma boundaries. Each output
// dimension is divisible by four, so the scale in units of 16x9 must be too.
inline constexpr auto picture_scale =
    std::min(encoded_size.width / 16, encoded_size.height / 9) / 4 * 4;
inline constexpr FrameSize picture_size{16 * picture_scale, 9 * picture_scale};
inline constexpr auto picture_left = (encoded_size.width - picture_size.width) / 2;
inline constexpr auto picture_top = (encoded_size.height - picture_size.height) / 2;
static_assert(picture_left % 2 == 0 && picture_top % 2 == 0);

// Never infer the physical source mode from a scaled stream resolution.
inline std::optional<FrameSize> source_size(const host_routing::OutputIdentity& output,
                                            Purpose purpose) {
    const auto width = std::int64_t(output.right) - output.left;
    const auto height = std::int64_t(output.bottom) - output.top;
    if (purpose == Purpose::share && width == 2560 && height == 1440) return FrameSize{2560, 1440};
#ifndef STREAM_IO_DESKTOP_1440
    if (width == encoded_size.width && height == encoded_size.height) return encoded_size;
#endif
    return std::nullopt;
}

inline const char* reject_output(const Selection& selection, bool attached, bool current,
                                 bool upright_sdr, std::wstring_view device_name,
                                 const host_routing::OutputIdentity& actual,
                                 const host_routing::OutputIdentity& original,
                                 Purpose purpose = Purpose::local) {
    if (const auto* reason = host_routing::strict_output_rejection(
            attached, current, device_name, selection.display, actual, original)) {
        return reason;
    }
    if (!upright_sdr || !source_size(actual, purpose)) {
        return "display-mode";
    }
    return nullptr;
}

// Run only in this process, under one fresh local decision. Check the same
// retained route on both sides of the modal prompt, before any DXGI lease.
template <typename Verify, typename Prompt, typename Run>
void approved_run(Verify verify, Prompt prompt, Run run) {
    verify();
    if (!prompt()) throw std::runtime_error("display consent declined or expired");
    verify();
    run();
}

// One per successful AcquireNextFrame, including mouse-only updates. The
// native ReleaseFrame method is nonthrowing. Error unwinding is terminal.
template <typename Duplication>
class Lease {
public:
    explicit Lease(Duplication& duplication) : duplication_(duplication) {}
    Lease(const Lease&) = delete;
    Lease& operator=(const Lease&) = delete;
    ~Lease() {
        if (held_) (void)duplication_.ReleaseFrame();
    }

    auto release() {
        if (!held_) throw std::logic_error("display lease already released");
        held_ = false;
        return duplication_.ReleaseFrame();
    }

private:
    Duplication& duplication_;
    bool held_ = true;
};

// An unusable poll leaves the credit intact. Recompute the
// latest due tick after the API calls and never submit past the deadline.
template <typename Acquire, typename Clock>
std::optional<std::uint64_t> poll_due(const sustained::Progress& progress,
                                      std::uint64_t now, std::uint64_t epoch,
                                      Acquire acquire, Clock clock) {
    if (progress.draining()) return std::nullopt;
    const auto duration = progress.duration();
    if (now >= duration) return now;
    if (!progress.can_submit(live::due(progress, now))) return std::nullopt;
    const bool ready = acquire(epoch + duration);
    const auto next = clock();
    if (next < epoch || next - epoch < now) throw std::runtime_error("display clock regressed");
    if (next - epoch >= duration) return next - epoch;
    if (!ready) return std::nullopt;
    return live::due(progress, next - epoch);
}

// Identify new desktop images eligible for GPU copy. A protected frame or
// invalid clock terminates the trial, including during pointer updates.
struct Updates {
    std::uint64_t last = 0;
    unsigned skipped = 0;
    unsigned pointer_only = 0;

    bool accept(std::int64_t presented, bool masked, std::uint64_t now,
                std::uint64_t epoch, std::uint64_t frequency) {
        if (masked) throw std::runtime_error("protected display content");
        const auto timestamp = static_cast<std::uint64_t>(presented);
        if (presented < 0 || timestamp > now || now < epoch ||
            (timestamp && timestamp < last)) {
            throw std::runtime_error("invalid display clock");
        }
        if (!timestamp) {
            ++pointer_only;
            return false;
        }
        const bool duplicate = last == timestamp;
        last = timestamp;
        if (duplicate || last < epoch || now - last > frequency / 10) {
            ++skipped;
            return false;
        }
        return true;
    }
};

// One private BGRA texture per capture. Only an approved share can convert
// it again, and only once per new DXGI poll. A missing presentation time
// here means WAIT_TIMEOUT, zero means a successful pointer-only lease.
template <Purpose purpose>
class CaptureUpdates {
public:
    template <class Copy>
    bool observe(std::optional<std::int64_t> presented, bool masked, std::uint64_t started,
                 std::uint64_t now, std::uint64_t epoch, std::uint64_t frequency, Copy copy) {
        ready_ = false;
        if (started < epoch || started < observed_ || now < started) {
            throw std::runtime_error("invalid display poll clock");
        }
        observed_ = now;
        freshness_ = started;
        if (presented) {
            // Even a rejected desktop update supersedes the previous texture.
            if (*presented) acquisition_.reset();
            if (updates.accept(*presented, masked, now, epoch, frequency)) {
                copy();
                acquisition_ = started;
                freshness_ = purpose == Purpose::share ? std::min(started, updates.last)
                                                        : updates.last;
            }
        }
        ready_ = acquisition_ && (purpose == Purpose::share || (presented && *presented));
        return ready_;
    }

    std::uint64_t source_qpc() const {
        return purpose == Purpose::share ? acquisition_.value() : updates.last;
    }

    bool before_submit(std::uint64_t now, std::uint64_t deadline, std::uint64_t frequency) {
        if constexpr (purpose == Purpose::share) {
            if (now >= deadline) {
                stop();
                throw sustained::ShareDeadline{};
            }
        }
        return take(now, deadline, frequency);
    }

    bool take(std::uint64_t now, std::uint64_t deadline, std::uint64_t frequency) {
        if (!ready_) return false;
        ready_ = false;
        return now >= observed_ && now < deadline && now - freshness_ <= frequency / 10;
    }

    void stop() {
        ready_ = false;
        acquisition_.reset();
    }

    Updates updates;

private:
    std::optional<std::uint64_t> acquisition_;
    std::uint64_t observed_ = 0;
    std::uint64_t freshness_ = 0;
    bool ready_ = false;
};

} // namespace windows_video::display
