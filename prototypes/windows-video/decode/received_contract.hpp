#pragma once

#include "pre_eos_contract.hpp"
#include "../encode/share_duration.hpp"

#include <chrono>
#include <cstring>

namespace windows_video::decode_fixture {

// A reader returns at most the requested number of bytes, or zero only for
// EOF. Transport errors and deadlines must propagate, even after SIOEND01.
struct ReceivedMismatch {
    const char* stage;
};

template<class Read>
void received_exact(Read& read, std::uint8_t* output, std::size_t size) {
    while (size) {
        const auto count = read(output, size);
        if (!count || count > size) {
            throw ReceivedMismatch{"received-truncated"};
        }
        output += count;
        size -= count;
    }
}

template<class Read>
void received_marker(Read& read, const char (&expected)[9]) {
    std::array<std::uint8_t, 8> bytes;
    received_exact(read, bytes.data(), bytes.size());
    if (std::memcmp(bytes.data(), expected, bytes.size()) != 0) {
        throw ReceivedMismatch{"received-marker"};
    }
}

inline std::uint64_t received_be(const std::uint8_t* bytes, std::size_t size) {
    std::uint64_t result = 0;
    for (std::size_t i = 0; i < size; ++i) {
        result = (result << 8) | bytes[i];
    }
    return result;
}

using ReceivedUnit = std::array<std::uint8_t, 4096>;

// The caller supplies the pinned range for this slot. Never allocate or
// choose an offset based on the untrusted header. Only return received bytes.
template<class Read>
void receive_unit(Read& read, std::size_t index, const std::uint8_t* pinned,
                  std::size_t length, ReceivedUnit& unit) {
    std::array<std::uint8_t, 20> header;
    received_exact(read, header.data(), header.size());
    if (index >= continuous_frames || std::memcmp(header.data(), "AU01", 4) != 0 ||
        received_be(header.data() + 4, 4) != index + 1 ||
        received_be(header.data() + 8, 8) != synthetic_pts(index) ||
        !length || length > unit.size() || received_be(header.data() + 16, 4) != length) {
        throw ReceivedMismatch{"received-header"};
    }
    received_exact(read, unit.data(), length);
    if (std::memcmp(unit.data(), pinned, length) != 0) {
        throw ReceivedMismatch{"received-payload"};
    }
}

template<class Read>
void received_end(Read& read) {
    received_marker(read, "SIOEND01");
    std::uint8_t extra;
    if (read(&extra, 1)) {
        throw ReceivedMismatch{"received-trailing-bytes"};
    }
}

class ReceivedDeadlines {
public:
    using Clock = std::chrono::steady_clock;

    explicit ReceivedDeadlines(Clock::time_point now, ShareDuration duration = ShareDuration::trial)
        : absolute_(now + std::chrono::seconds(60)), idle_(absolute_),
          budget_(duration == ShareDuration::session ? session_budget_seconds : 30u) {}

    void progress(Clock::time_point now) {
        if (!started_) {
            absolute_ = now + budget_;
            started_ = true;
        }
        idle_ = now + std::chrono::seconds(5);
    }

    bool expired(Clock::time_point now) const { return now >= absolute_ || now >= idle_; }
    Clock::time_point absolute() const { return absolute_; }

private:
    Clock::time_point absolute_;
    Clock::time_point idle_;
    const std::chrono::seconds budget_;
    bool started_ = false;
};

} // namespace windows_video::decode_fixture
