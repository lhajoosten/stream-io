#include "fixture_accumulator.hpp"

#include <algorithm>
#include <limits>
#include <stdexcept>
#include <utility>

namespace windows_video {
namespace {

constexpr auto max_qpc = static_cast<std::uint64_t>(std::numeric_limits<std::int64_t>::max());
constexpr std::uint64_t max_qpc_frequency = 1'000'000'000'000;
constexpr std::uint64_t ticks_per_second = 10'000'000;
constexpr std::size_t max_frames = 1200;
constexpr std::size_t max_bytes = 32 * 1024 * 1024;

}  // namespace

FixtureAccumulator::FixtureAccumulator(std::string run_id, std::uint64_t stream_epoch,
                                       std::uint64_t qpc_frequency,
                                       std::uint64_t pattern_start_qpc)
    : fixture_{std::move(run_id), stream_epoch, qpc_frequency, pattern_start_qpc, {}, {}} {
    constexpr std::string_view id_chars =
        "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789_-";
    if (fixture_.run_id.empty() || fixture_.run_id.size() > 64 ||
        fixture_.run_id.find_first_not_of(id_chars) != std::string::npos) {
        throw std::invalid_argument("invalid fixture run_id");
    }
    if (qpc_frequency == 0 || qpc_frequency > max_qpc_frequency || pattern_start_qpc > max_qpc) {
        throw std::invalid_argument("invalid QPC frequency or pattern start");
    }
    // Reserve all bounded frame slots; a completed byte insert cannot be
    // followed by a row allocation failure.
    fixture_.frames.reserve(max_frames);
}

CaptureReceipt FixtureAccumulator::observe(CaptureKind kind, std::uint64_t start,
                                          std::uint64_t finish, std::uint64_t update) {
    if (start > finish || finish > max_qpc || start < last_return_) {
        throw std::invalid_argument("invalid or overlapping acquisition QPC");
    }
    switch (kind) {
        case CaptureKind::timeout:
        case CaptureKind::pointer_only:
            if (update != 0) {
                throw std::invalid_argument("non-image acquisition has a source update QPC");
            }
            last_return_ = finish;
            return {CaptureDisposition::no_image, std::nullopt};
        case CaptureKind::desktop_image:
            break;
        default:
            throw std::invalid_argument("unknown capture kind");
    }
    if (update == 0 || update < fixture_.pattern_start_qpc ||
        update > finish || update <= last_update_) {
        throw std::invalid_argument("invalid, duplicate or older desktop source update QPC");
    }
    const auto delta = update - fixture_.pattern_start_qpc;
    const auto frequency = fixture_.qpc_frequency;
    if (delta > 20 * frequency) {
        throw std::invalid_argument("desktop source update exceeds the 20-second fixture window");
    }
    // Quotient and remainder implement floor without overflowing valid QPCs.
    const auto pts = delta / frequency * ticks_per_second +
                     (delta % frequency) * ticks_per_second / frequency;
    if (last_id_ != 0 && pts <= last_pts_) {
        throw std::invalid_argument("desktop presentation timestamp did not increase");
    }
    if (last_id_ == std::numeric_limits<std::uint64_t>::max()) {
        throw std::overflow_error("frame ID exhausted");
    }

    const auto id = ++last_id_;
    last_return_ = finish;
    last_update_ = update;
    last_pts_ = pts;
    if (pending_size_ == pending_.size()) {
        return {CaptureDisposition::dropped_capacity, CaptureStamp{id, pts}};
    }
    pending_[pending_size_++] = {id, 0, 0, start, finish, update, pts};
    return {CaptureDisposition::queued, CaptureStamp{id, pts}};
}

const Frame& FixtureAccumulator::oldest(std::uint64_t id) const {
    if (pending_size_ == 0 || pending_[0].id != id) {
        throw std::invalid_argument("frame ID is not the oldest pending acquisition");
    }
    return pending_[0];
}

void FixtureAccumulator::remove_oldest() {
    for (std::size_t i = 1; i < pending_size_; ++i) {
        pending_[i - 1] = pending_[i];
    }
    --pending_size_;
}

void FixtureAccumulator::drop(std::uint64_t id) {
    (void)oldest(id);
    remove_oldest();
}

void FixtureAccumulator::append_annex_b(std::uint64_t id, std::string_view access_unit) {
    auto frame = oldest(id);
    if (access_unit.empty()) {
        throw std::invalid_argument("encoded access unit is empty");
    }
    if (fixture_.frames.size() == max_frames ||
        access_unit.size() > max_bytes - fixture_.annex_b.size()) {
        throw std::overflow_error("encoded fixture limits exceeded");
    }
    frame.offset = fixture_.annex_b.size();
    frame.length = access_unit.size();
    const auto needed = frame.offset + frame.length;
    const auto capacity = fixture_.annex_b.capacity();
    if (needed > capacity) {
        fixture_.annex_b.reserve(std::max(needed, std::min(max_bytes, capacity * 2)));
    }
    // Both vectors now have space; inserting trivial elements does not allocate.
    fixture_.annex_b.insert(fixture_.annex_b.end(), access_unit.begin(), access_unit.end());
    fixture_.frames.push_back(frame);
    remove_oldest();
}

FixtureHandoff FixtureAccumulator::finish() && {
    if (pending_size_ != 0) {
        throw std::logic_error("cannot finish with pending acquisitions");
    }
    auto index = format_fixture_index(fixture_);
    return {std::move(fixture_), std::move(index)};
}

}  // namespace windows_video
