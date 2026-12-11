#pragma once

#include "../present/nv12_reference.hpp"
#include "pre_eos_contract.hpp"

#include <utility>

namespace windows_video::decode_fixture {

// Synchronous correctness sink for the pinned synthetic-60 replay only.
// Owns at most one BGRA frame; no producer pointers survive accept().
class PresentationBridge {
public:
    explicit PresentationBridge(bool continuous = false)
        : limit_(continuous ? continuous_frames : pre_eos_frame_count) {}

    bool accept(std::size_t frame_id, std::uint64_t pts, const std::uint8_t* bytes,
                std::size_t byte_count, std::size_t pitch, std::size_t coded_rows) {
        if (count_ == limit_ || frame_id != count_ + 1 || pts != synthetic_pts(count_) ||
            !present_reference::convert_rows(bytes, byte_count, pitch, coded_rows, frame_)) {
            return false;
        }
        ++count_;
        return true;
    }

    std::size_t count() const { return count_; }
    const std::vector<std::uint8_t>& frame() const { return frame_; }
    std::vector<std::uint8_t> take_frame() && { return std::move(frame_); }

private:
    const std::size_t limit_;
    std::vector<std::uint8_t> frame_;
    std::size_t count_ = 0;
};

} // namespace windows_video::decode_fixture
