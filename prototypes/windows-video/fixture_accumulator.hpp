#pragma once

#include "fixture_index.hpp"

#include <array>
#include <optional>
#include <string_view>

namespace windows_video {

enum class CaptureKind { timeout, pointer_only, desktop_image };
enum class CaptureDisposition { no_image, queued, dropped_capacity };

struct CaptureStamp {
    std::uint64_t id;
    std::uint64_t pts_100ns;
};

struct CaptureReceipt {
    CaptureDisposition disposition;
    // The encoder uses this exact PTS rather than recalculating it.
    std::optional<CaptureStamp> frame;
};

struct FixtureHandoff {
    Fixture fixture;
    std::string index;
};

// State for one serial capture stream and one no-reordering encoder. Callers own
// native acquisition, outcome classification, submission, and media publication.
class FixtureAccumulator {
public:
    FixtureAccumulator(std::string run_id, std::uint64_t stream_epoch,
                       std::uint64_t qpc_frequency, std::uint64_t pattern_start_qpc);
    FixtureAccumulator(const FixtureAccumulator&) = delete;
    FixtureAccumulator& operator=(const FixtureAccumulator&) = delete;

    // Non-image events require update == 0 and never consume an ID. Eligible
    // desktop images consume an ID even when the four pending slots are full.
    CaptureReceipt observe(CaptureKind kind, std::uint64_t start,
                           std::uint64_t finish, std::uint64_t update);

    // Retire the oldest pending ID exactly once, in order. A storage overflow,
    // empty access unit, or wrong ID fails before any row/byte/queue mutation.
    void drop(std::uint64_t id);
    void append_annex_b(std::uint64_t id, std::string_view access_unit);

    // Requires all pending IDs retired; validates media envelopes and returns
    // the file pair in memory. Treat the accumulator as consumed on success.
    FixtureHandoff finish() &&;

private:
    const Frame& oldest(std::uint64_t id) const;
    void remove_oldest();

    Fixture fixture_;
    std::array<Frame, 4> pending_{};
    std::size_t pending_size_ = 0;
    std::uint64_t last_return_ = 0;
    std::uint64_t last_update_ = 0;
    std::uint64_t last_pts_ = 0;
    std::uint64_t last_id_ = 0;
};

}  // namespace windows_video
